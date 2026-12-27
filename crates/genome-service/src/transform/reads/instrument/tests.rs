// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use serde_json::json;
use std::{io::Read, path::PathBuf};
use zip::{CompressionMethod, ZipArchive};

struct Fixture {
    _tmp: tempfile::TempDir,
    policy: PathPolicy,
    root: PathBuf,
    dest: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = genome_core::paths::canonical(tmp.path()).unwrap();
        let root = dir.join("私人 run");
        fs::create_dir(&root).unwrap();
        Self {
            _tmp: tmp,
            root,
            dest: dir.join("archive.zip"),
            policy: PathPolicy::new(vec![dir], false),
        }
    }
    fn preview(&self) -> Preview {
        preview(&self.policy, &self.root, &CancellationToken::new()).unwrap()
    }
    fn archive(&self, prev: &Preview) -> AppResult<Preview> {
        let meter = Meter::default();
        let (saved, _) = write_archive(
            &self.policy,
            &self.root,
            &self.dest,
            &prev.fingerprint,
            &Value::Null,
            &meter,
            0,
        )?;
        assert_eq!(meter.counts(), (prev.bytes, prev.bytes));
        Ok(saved)
    }
    fn receipt(&self) -> Value {
        let (plan, sha) = write_archive(
            &self.policy,
            &self.root,
            &self.dest,
            &self.preview().fingerprint,
            &Value::Null,
            &Meter::default(),
            0,
        )
        .unwrap();
        json!({
            "file_count":plan.files, "input_bytes":plan.bytes, "formats":plan.formats,
            "inventory_sha256":sha, "skipped":plan.skipped,
        })
    }
}

#[test]
fn extracted_read_handles_are_limited_to_regular_fixed_entries() {
    let f = Fixture::new();
    for name in ["R1.fastq", "R2.fastq.gz"] {
        fs::write(f.root.join(name), b"test").unwrap();
        let mut bytes = Vec::new();
        open_fixed(&f.root, name).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"test");
    }
    fs::create_dir(f.root.join("R1.fastq.gz")).unwrap();
    for name in [
        "r1.fastq",
        "R1.fastq.gz",
        "other.fastq",
        "nested/R1.fastq",
        "../R1.fastq",
    ] {
        assert_eq!(open_fixed(&f.root, name).unwrap_err().code, ErrorCode::PathForbidden);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("R1.fastq", f.root.join("R2.fastq")).unwrap();
        assert!(open_fixed(&f.root, "R2.fastq").is_err());
    }
}

#[test]
fn recovery_v1_hash_is_portable_and_does_not_change_the_manifest() {
    let f = Fixture::new();
    let seed = |root: &Path| {
        fs::create_dir_all(root.join("甲")).unwrap();
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("甲/试样.pod5"), b"abcd").unwrap();
        fs::write(root.join("a/data.bcl"), []).unwrap();
        fs::write(root.join("a.bcl"), b"x").unwrap();
    };
    seed(&f.root);
    let expected = f.receipt();
    // Independent Python hashlib vector. The walker visits a/ before a.bcl,
    // but the canonical UTF-8 sort must place a.bcl before a/data.bcl.
    assert_eq!(
        expected["inventory_sha256"],
        "29c19e06c3be228e1b4842a70150dd4b4971aadadfd76d142b216b0525564078"
    );
    let mut archive = ZipArchive::new(File::open(&f.dest).unwrap()).unwrap();
    assert_eq!(archive.len(), 4);
    let manifest: Value = serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest.as_object().unwrap().len(), 4);
    assert!(manifest.get("inventory_sha256").is_none());
    assert!(!manifest
        .to_string()
        .contains(expected["inventory_sha256"].as_str().unwrap()));
    let restored = f.root.parent().unwrap().join("different root");
    seed(&restored);
    fs::create_dir(restored.join(".hidden")).unwrap();
    fs::write(restored.join(".hidden/skipped.fast5"), b"x").unwrap();
    fs::write(restored.join("notes.txt"), b"ignored").unwrap();
    let meter = Meter::default();
    let result = verify_recovered(&f.policy, &restored, &expected, &meter).unwrap();
    assert_eq!(result, json!({"files":3,"bytes":5,"skipped":2}));
    assert_eq!(meter.counts(), (5, 0));
    assert_eq!(fs::read(restored.join("甲/试样.pod5")).unwrap(), b"abcd");
    assert_eq!(fs::read(restored.join("notes.txt")).unwrap(), b"ignored");
}

#[test]
fn restored_bytes_and_names_both_matter_and_preflight_avoids_unneeded_reads() {
    let f = Fixture::new();
    let restored = f.root.parent().unwrap().join("data");
    for root in [&f.root, &restored] {
        for (part, data) in [("one", "abc"), ("two", "def")] {
            fs::create_dir_all(root.join(part)).unwrap();
            fs::write(root.join(part).join("same.bcl"), data).unwrap();
        }
    }
    let expected = f.receipt();
    let verify = |meter: &Meter| verify_recovered(&f.policy, &restored, &expected, meter);
    assert_eq!(verify(&Meter::default()).unwrap()["files"], 2);
    let first = restored.join("one/same.bcl");
    let second = restored.join("two/same.bcl");
    let check_failure = |read| {
        let meter = Meter::default();
        let e = verify(&meter).unwrap_err();
        assert_eq!(e.code, ErrorCode::ChecksumFailed);
        assert!(e.detail.is_none());
        assert_eq!(meter.counts(), (read, 0));
    };
    fs::write(&first, b"abd").unwrap();
    check_failure(6); // one changed byte, identical length and names
    fs::write(&first, b"def").unwrap();
    fs::write(&second, b"abc").unwrap();
    check_failure(6); // identical basenames and byte totals; swapped contents
    fs::write(&first, b"abc").unwrap();
    fs::write(&second, b"def").unwrap();
    let other = restored.join("one/renamed.bcl");
    fs::rename(&first, &other).unwrap();
    check_failure(6);
    fs::rename(&other, restored.join("one/other.pod5")).unwrap();
    check_failure(0); // same count and bytes; different formats
    fs::write(&first, b"extra").unwrap();
    check_failure(0);
    assert_eq!(fs::read(&first).unwrap(), b"extra");
}

#[test]
fn recovery_supports_zero_byte_payloads_but_rejects_old_tasks_and_denied_or_cancelled_reads() {
    let f = Fixture::new();
    fs::write(f.root.join("a.bcl"), []).unwrap();
    let mut expected = f.receipt();
    let restored = f.root.parent().unwrap().join("data");
    fs::create_dir(&restored).unwrap();
    assert_eq!(
        verify_recovered(&f.policy, &restored, &expected, &Meter::default())
            .unwrap_err()
            .code,
        ErrorCode::ChecksumFailed
    );
    fs::write(restored.join("a.bcl"), []).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&f.root, restored.join("alias")).unwrap();
    assert_eq!(
        verify_recovered(&f.policy, &restored, &expected, &Meter::default()).unwrap(),
        json!({"files":1,"bytes":0,"skipped":u64::from(cfg!(unix))})
    );
    let denied = verify_recovered(&PathPolicy::default(), &restored, &expected, &Meter::default()).unwrap_err();
    assert_eq!(denied.code, ErrorCode::PathForbidden);
    assert!(denied.detail.is_none());
    let meter = Meter::default();
    meter.cancel.cancel();
    assert_eq!(
        verify_recovered(&f.policy, &restored, &expected, &meter)
            .unwrap_err()
            .code,
        ErrorCode::JobInterrupted
    );
    expected.as_object_mut().unwrap().remove("inventory_sha256");
    assert!(verify_recovered(&f.policy, &restored, &expected, &Meter::default()).is_err());
}

#[test]
fn archives_only_allowed_opaque_files_and_relative_paths() {
    let mut f = Fixture::new();
    let sub = f.root.join("Data 1").join("L001");
    fs::create_dir_all(&sub).unwrap();
    let bytes = vec![0xa5; 300_000];
    for ext in ["bcl", "BCL.GZ", "cbcl", "fast5", "pod5", "blow5", "slow5"] {
        fs::write(sub.join(format!("测试.{ext}")), &bytes).unwrap();
    }
    for name in [".hidden.bcl", "README.md", "identifiers.csv", "a.bcl.gz.tmp", "run.exe"] {
        fs::write(sub.join(name), b"not included").unwrap();
    }
    for name in [".hidden", "excluded"] {
        let dir = sub.join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("secret.bcl"), b"not included").unwrap();
        if name == "excluded" {
            f.policy.excluded.push(dir);
        }
    }
    let plan = f.preview();
    assert_eq!((plan.files, plan.bytes, plan.skipped), (7, 7 * bytes.len() as u64, 7));
    assert_eq!(
        json!(plan.skip_reasons),
        json!({"hidden":2,"links_or_special":0,"unsupported":4,"excluded":1})
    );
    assert_eq!(plan.formats.get("bcl.gz"), Some(&1));
    let safe = serde_json::to_string(&plan).unwrap();
    assert!(!safe.contains("私人") && !safe.contains("测试") && !safe.contains("L001"));
    for marker in ["hidden.bcl", "README", "identifiers", "secret.bcl", "run.exe"] {
        assert!(!safe.contains(marker));
    }
    let saved = f.archive(&plan).unwrap();
    assert_eq!(plan.fingerprint, saved.fingerprint);
    let mut archive = ZipArchive::new(File::open(&f.dest).unwrap()).unwrap();
    assert_eq!(archive.len(), 8);
    let manifest: Value = serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    assert!(manifest.get("skip_reasons").is_none());
    assert!(!manifest.to_string().contains("测试"));
    let sha = hex::encode(Sha256::digest(&bytes));
    for i in 0..7 {
        let mut entry = archive.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        assert!(name.starts_with("data/Data 1/L001/测试."));
        assert_eq!(entry.unix_mode().unwrap() & 0o777, 0o600);
        let expected = if name.ends_with(".bcl") || name.ends_with(".slow5") || name.ends_with(".fast5") {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        assert_eq!(entry.compression(), expected);
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        assert_eq!(data, bytes);
        assert_eq!(
            manifest["files"][i],
            json!({"index":i,"bytes":bytes.len(),"sha256":sha})
        );
    }
    assert_eq!(fs::read(sub.join("测试.bcl")).unwrap(), bytes);
}

#[test]
fn empty_and_changed_plans_are_not_published() {
    let f = Fixture::new();
    let empty = f.preview();
    assert_eq!(empty.files, 0);
    assert!(f.archive(&empty).is_err());
    let input = f.root.join("personal.bcl");
    fs::write(&input, b"first").unwrap();
    let plan = f.preview();
    fs::write(&input, b"second").unwrap();
    let error = f.archive(&plan).unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(!format!("{error:?}").contains("personal"));
    let plan = f.preview();
    fs::rename(&input, f.root.join("renamed.bcl")).unwrap();
    assert_eq!(f.archive(&plan).unwrap_err().code, ErrorCode::Conflict);
    assert!(!f.dest.exists());
}

#[test]
fn no_clobber_no_arbitrary_reference_fields_and_no_cancelled_output() {
    let f = Fixture::new();
    fs::write(f.root.join("x.bcl"), b"sample").unwrap();
    let plan = f.preview();
    let cancel = CancellationToken::new();
    let save = |reference: &Value| {
        write_archive(
            &f.policy,
            &f.root,
            &f.dest,
            &plan.fingerprint,
            reference,
            &Meter::new(cancel.clone()),
            0,
        )
    };
    assert!(save(&json!({"path":"sensitive"})).is_err());
    cancel.cancel();
    assert_eq!(save(&Value::Null).unwrap_err().code, ErrorCode::JobInterrupted);
    assert!(!f.dest.exists());
    fs::write(&f.dest, b"keep").unwrap();
    assert_eq!(f.archive(&plan).unwrap_err().code, ErrorCode::OutputExists);
    assert_eq!(fs::read(&f.dest).unwrap(), b"keep");
}

#[test]
fn excludes_hard_links_and_rejects_unapproved_roots() {
    let f = Fixture::new();
    let other = f.root.parent().unwrap().join("other");
    fs::write(&other, b"other").unwrap();
    match fs::hard_link(&other, f.root.join("alias.pod5")) {
        Ok(()) => {
            let plan = f.preview();
            assert_eq!(
                (plan.files, plan.skipped, plan.skip_reasons.links_or_special),
                (0, 1, 1)
            );
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
            ) => {}
        Err(e) => panic!("hardlink fixture: {:?}", e.kind()),
    }
    let error = preview(&PathPolicy::default(), &f.root, &CancellationToken::new()).unwrap_err();
    assert_eq!(error.code, ErrorCode::PathForbidden);
    assert!(error.detail.is_none());
}

#[test]
fn replacement_and_cancellation_during_staging_leave_no_output() {
    let f = Fixture::new();
    let path = f.root.join("run.pod5");
    fs::write(&path, b"data").unwrap();
    let token = CancellationToken::new();
    let inventory = walk::scan(&f.policy, &f.root, &token, |_, _| Ok(())).unwrap();
    let original = f.root.parent().unwrap().join("moved");
    fs::rename(&path, &original).unwrap();
    fs::write(&path, b"copy").unwrap();
    let run = || {
        zip_io::store(
            &f.policy,
            &f.root,
            &f.dest,
            &inventory,
            &Value::Null,
            &Meter::new(token.clone()),
            0,
        )
    };
    assert_eq!(run().unwrap_err().code, ErrorCode::Conflict);
    assert!(!f.dest.exists());
    token.cancel();
    assert_eq!(run().unwrap_err().code, ErrorCode::JobInterrupted);
    assert!(!f.dest.exists());
    assert_eq!(fs::read(path).unwrap(), b"copy");
    assert_eq!(fs::read(original).unwrap(), b"data");
}

#[test]
fn accepts_empty_opaque_files_and_metadata_only_reference() {
    let f = Fixture::new();
    fs::write(f.root.join("empty.fast5"), b"").unwrap();
    let plan = f.preview();
    assert_eq!((plan.files, plan.bytes), (1, 0));
    let reference = json!({"sha256":"a".repeat(64),"assembly":null,"sequence_count":1,"bases":32});
    let meter = Meter::default();
    write_archive(&f.policy, &f.root, &f.dest, &plan.fingerprint, &reference, &meter, 0).unwrap();
    assert_eq!(meter.counts(), (0, 0));
    let mut zip = ZipArchive::new(File::open(&f.dest).unwrap()).unwrap();
    assert_eq!(zip.by_index(0).unwrap().size(), 0);
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["reference"], reference);
    assert_eq!(manifest["files"][0]["sha256"], hex::encode(Sha256::digest(b"")));
}

#[test]
fn refuses_too_deep_trees() {
    let f = Fixture::new();
    let mut dir = f.root.clone();
    for _ in 0..=MAX_DEPTH {
        dir.push("a");
    }
    fs::create_dir_all(&dir).unwrap();
    assert!(preview(&f.policy, &f.root, &CancellationToken::new()).is_err());
}

#[cfg(unix)]
#[test]
fn symlinks_and_special_files_are_ignored_and_case_collisions_rejected() {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let f = Fixture::new();
    let outside = f.root.parent().unwrap();
    symlink(outside, f.root.join("other")).unwrap();
    symlink(outside.join("missing"), f.root.join("secret.bcl")).unwrap();
    let _socket = UnixListener::bind(f.root.join("test.bcl")).unwrap();
    let plan = f.preview();
    assert_eq!((plan.skipped, plan.skip_reasons.links_or_special), (3, 3));
    fs::write(f.root.join("X.bcl"), b"x").unwrap();
    fs::write(f.root.join("x.bcl"), b"y").unwrap();
    if fs::read_dir(&f.root).unwrap().count() == 5 {
        assert!(preview(&f.policy, &f.root, &CancellationToken::new()).is_err());
    }
}

#[cfg(windows)]
#[test]
fn mixed_case_parent_resolves_without_widening_the_policy() {
    let f = Fixture::new();
    let real = f.root.join("Acquisition");
    fs::create_dir(&real).unwrap();
    fs::write(real.join("one.bcl"), b"valid").unwrap();
    let omitted = real.join("DoNotInclude");
    fs::create_dir(&omitted).unwrap();
    fs::write(omitted.join("private.pod5"), b"private").unwrap();
    let mut policy = PathPolicy::new(vec![f.root.clone()], false);
    policy.excluded.push(real.join("donotinclude"));
    let alias = f.root.with_file_name("私人 RUN").join("acquisition");
    let token = CancellationToken::new();
    // A Windows directory can have explicit case sensitivity enabled.
    // Never authorize an alias if the OS did not resolve it.
    if !alias.exists() {
        assert!(checked_root(&policy, &alias).is_err());
        return;
    }
    assert_eq!(checked_root(&policy, &alias).unwrap(), real);
    let plan = preview(&policy, &alias, &token).unwrap();
    assert_eq!(plan.fingerprint, preview(&policy, &real, &token).unwrap().fingerprint);
    assert_eq!((plan.files, plan.skipped), (1, 1));
    assert_eq!(plan.skip_reasons.excluded, 1);
    assert!(checked_root(&policy, &alias.join("DONOTINCLUDE")).is_err());
    assert!(checked_root(&policy, f.root.parent().unwrap()).is_err());
    policy.roots.push(f.root.parent().unwrap().to_owned());
    let (saved, _) = write_archive(
        &policy,
        &alias,
        &f.dest,
        &plan.fingerprint,
        &Value::Null,
        &Meter::new(token.clone()),
        0,
    )
    .unwrap();
    assert_eq!((saved.files, saved.skipped), (1, 1));
    let mut archive = ZipArchive::new(File::open(&f.dest).unwrap()).unwrap();
    assert_eq!(archive.len(), 2);
    assert!(archive.by_name("data/one.bcl").is_ok());
}

#[cfg(windows)]
#[test]
fn rejects_network_device_and_parent_prefixes_before_access() {
    let policy = PathPolicy::new(vec![], true);
    for text in [
        r"\\invalid.invalid\share\run",
        r"\\?\UNC\invalid.invalid\share\run",
        r"\\.\C:\input",
        r"\\?\C:\input",
        r"C:relative",
        r"C:\root\..\input",
        r"C:\folder:stream",
    ] {
        let err = checked_root(&policy, Path::new(text)).unwrap_err();
        assert_eq!(err.code, ErrorCode::PathForbidden);
        assert!(err.detail.is_none());
    }
}

#[cfg(windows)]
#[test]
fn windows_hidden_attribute_and_reparse_points_are_excluded() {
    use std::os::windows::fs::{symlink_dir, OpenOptionsExt};
    let f = Fixture::new();
    let hidden = f.root.join("secret.bcl");
    File::options()
        .write(true)
        .create_new(true)
        .attributes(0x2)
        .open(hidden)
        .unwrap();
    let plan = f.preview();
    assert_eq!((plan.skipped, plan.skip_reasons.hidden), (1, 1));
    assert_eq!(f.preview().files, 0);
    let sibling = f.root.parent().unwrap().join("other");
    fs::create_dir(&sibling).unwrap();
    fs::write(sibling.join("outside.bcl"), b"private").unwrap();
    match symlink_dir(&sibling, f.root.join("link")) {
        Ok(()) => {
            let plan = f.preview();
            assert_eq!((plan.skipped, plan.files), (2, 0));
            assert_eq!((plan.skip_reasons.hidden, plan.skip_reasons.links_or_special), (1, 1));
            assert!(checked_root(&f.policy, &f.root.join("link")).is_err());
        }
        Err(e)
            if e.raw_os_error() == Some(1314)
                || matches!(
                    e.kind(),
                    std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Unsupported
                ) => {}
        Err(e) => panic!("link fixture: {:?}", e.kind()),
    }
}

#[test]
fn dest_must_be_outside_input_and_inside_policy() {
    let f = Fixture::new();
    fs::write(f.root.join("run.pod5"), b"private").unwrap();
    let plan = f.preview();
    let outside = tempfile::tempdir().unwrap();
    for dest in [outside.path().join("result.zip"), f.root.join("result.zip")] {
        let error = write_archive(
            &f.policy,
            &f.root,
            &dest,
            &plan.fingerprint,
            &Value::Null,
            &Meter::default(),
            0,
        )
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::PathForbidden);
        assert!(!dest.exists());
    }
}
