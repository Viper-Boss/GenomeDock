// SPDX-License-Identifier: AGPL-3.0-only
//! Offline, deterministic synthetic FASTQ. No substitute for a missing engine.
use flate2::{write::GzEncoder, Compression};
use genome_core::model::{Job, JobKind, JobState, ValidationStatus};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::{files, references, App};
use genome_tools::testdata::{random_seq, Rng};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use sha2::Sha256;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

async fn wait(app: &App, job: Job, expected: JobState) -> Job {
    for _ in 0..1200 {
        let j = jobs::get(app, &job.id).await.unwrap();
        if j.state.is_terminal() {
            assert_eq!(
                j.state, expected,
                "{:?} {:?} {:?}",
                j.stage, j.error_code, j.error_message
            );
            return j;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("read packing job timed out");
}

fn sha(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(data).unwrap();
    gz.finish().unwrap()
}

fn reverse_complement(s: &str) -> String {
    s.bytes()
        .rev()
        .map(|base| match base {
            b'A' => 'T',
            b'C' => 'G',
            b'G' => 'C',
            b'T' => 'A',
            _ => panic!("unexpected fixture base"),
        })
        .collect()
}

struct Fixture {
    app: Arc<App>,
    input: PathBuf,
    output: PathBuf,
    rid: String,
    reference: Value,
    sequence: String,
}

impl Fixture {
    async fn new(root: &Path) -> Self {
        let dir = root.join("data");
        let input = dir.join("原始 读段");
        let output = dir.join("输出 归档");
        fs::create_dir_all(&input).unwrap();
        fs::create_dir_all(&output).unwrap();
        let cfg = AppConfig {
            mode: Mode::Server,
            data_dir: root.join("db"),
            public_dir: root.join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![dir.clone()],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        };
        cfg.ensure_dirs().unwrap();
        genome_storage::Db::open(&cfg.db_path())
            .unwrap()
            .with(|c| genome_storage::settings::set(c, "offline", &true))
            .unwrap();
        let app = App::start(cfg).await.unwrap();
        assert!(app.offline());
        assert_eq!(app.engines.read().await.minimap2.version.as_deref(), Some("2.31-r1302"));
        let sequence = String::from_utf8(random_seq(&mut Rng::new(9281), 4000)).unwrap();
        let fasta = format!(">chrSynthetic\n{sequence}\n");
        let path = dir.join("private-ref.fa");
        fs::write(&path, &fasta).unwrap();
        let (r, job) = references::import(
            &app,
            references::ImportSource {
                path,
                check_policy: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        wait(&app, job, JobState::Completed).await;
        assert_eq!(
            references::get(&app, &r.id).await.unwrap().validation_status,
            ValidationStatus::Verified
        );
        let reference =
            json!({"sha256":sha(fasta.as_bytes()),"sequence_count":1,"bases":sequence.len(),"assembly":null});
        Self {
            app,
            input,
            output,
            rid: r.id,
            reference,
            sequence,
        }
    }

    async fn register(&self, name: &str, data: &[u8]) -> String {
        let file = self.input.join(name);
        fs::write(&file, data).unwrap();
        files::register(&self.app, file.to_str().unwrap(), true)
            .await
            .unwrap()
            .id
    }

    fn request(&self, kind: JobKind, first: &str, second: Option<&str>) -> CreateJobRequest {
        CreateJobRequest {
            kind,
            file_id: Some(first.into()),
            second_file_id: second.map(String::from),
            reference_id: Some(self.rid.clone()),
            output_dir: Some(self.output.to_str().unwrap().into()),
            threads: Some(2),
            ..Default::default()
        }
    }

    fn verify_reference(&self) {
        assert_eq!(
            sha(&fs::read(self.input.parent().unwrap().join("private-ref.fa")).unwrap()),
            self.reference["sha256"]
        );
    }

    fn assert_clean(&self) {
        for dir in [&self.output, &self.app.cfg.private_dir()] {
            assert_eq!(
                fs::read_dir(dir).unwrap().count(),
                0,
                "unexpected staging or partial output"
            );
        }
    }
}

fn check_zip(path: &Path, originals: &[(&str, &[u8])], reference: &Value) {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    assert_eq!(archive.len(), originals.len() + 1);
    let mut entries = Vec::new();
    for &(name, original) in originals {
        let mut data = Vec::new();
        archive.by_name(name).unwrap().read_to_end(&mut data).unwrap();
        assert_eq!(data, original);
        entries.push(json!({"entry":name,"sha256":sha(original),"bytes":original.len(),"reads":1,"bases":150}));
    }
    let manifest: Value = serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    // Exact schema also excludes sample/read names, paths and local IDs.
    let layout = if originals.len() == 2 { "paired" } else { "single" };
    assert_eq!(
        manifest,
        json!({"schema":1,"layout":layout,"files":entries,"reference":reference})
    );
}

fn check_cram(sam: &Path, fixture: &Fixture, name: &str, paired: bool) {
    let read = |args: &[&str]| {
        let result = Command::new(sam)
            .current_dir(&fixture.output)
            .env("REF_PATH", ".")
            .env("REF_CACHE", "./cache/%s")
            .args(["view", "--no-PG", "-T", "../private-ref.fa", "-F", "0x900"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        String::from_utf8(result.stdout).unwrap()
    };
    let text = read(&["-h", name]);
    let header = text
        .lines()
        .take_while(|s| s.starts_with('@'))
        .collect::<Vec<_>>()
        .join("\n");
    let digest = hex::encode(Md5::digest(fixture.sequence.as_bytes()));
    assert!(header
        .lines()
        .any(|s| s.starts_with("@SQ\t") && s.contains("SN:chrSynthetic\t") && s.contains(&format!("\tM5:{digest}"))));
    for token in [
        "\tUR:",
        "\tSM:",
        "\tCL:",
        "private-",
        "原始",
        "输出",
        "sample-secret",
        "\\",
        "/",
    ] {
        assert!(!header.contains(token), "unexpected metadata: {token}");
    }
    let rows = text
        .lines()
        .filter(|s| !s.starts_with('@'))
        .map(|s| s.split('\t').collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let n = if paired { 2 } else { 1 };
    assert_eq!(rows.len(), n);
    for (i, fields) in rows.iter().enumerate() {
        let flag = fields[1].parse::<u16>().unwrap();
        assert_eq!(flag & 1 != 0, paired);
        assert_eq!(flag & 4, 0);
        assert_eq!(
            flag & 0xc0,
            if !paired {
                0
            } else if i == 0 {
                0x40
            } else {
                0x80
            }
        );
        assert_eq!(flag & 0x10 != 0, i == 1);
        assert_eq!(fields[2], "chrSynthetic");
        let start = if i == 0 { 100 } else { 400 };
        assert_eq!(fields[3].parse::<usize>().unwrap(), start + 1);
        // SAM reports bases and qualities in alignment orientation.
        assert_eq!(fields[9], &fixture.sequence[start..start + 150]);
        assert_eq!(fields[10], if i == 0 { "IHG".repeat(50) } else { "ABC".repeat(50) });
    }
    assert!(fixture.output.join(format!("{name}.crai")).is_file());
    assert_eq!(read(&["-c", name, "chrSynthetic:101-550"]).trim(), n.to_string());
}

#[cfg(windows)]
#[tokio::test]
async fn windows_cram_uses_a_multibyte_directory_and_rejects_excess_before_dispatch() {
    use std::os::windows::ffi::OsStrExt;
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path()).await;
    let folder = genome_core::paths::canonical(&f.output).unwrap();
    let units = folder.as_os_str().encode_wide().count();
    let raw = format!("@synthetic\n{}\n+\n{}\n", &f.sequence[100..250], "I".repeat(150));
    let id = f.register("合成.fastq", raw.as_bytes()).await;
    let pack = |kind, dir: &Path, name: &str| CreateJobRequest {
        output_dir: Some(dir.to_str().unwrap().into()),
        output_name: Some(name.to_owned()),
        ..f.request(kind, &id, None)
    };
    let dir = folder.join("长".repeat(213 - units - 1));
    fs::create_dir(&dir).unwrap();
    let name = format!("{}测试.cram", "x".repeat(30));
    let req = pack(JobKind::ReadsCram, &dir, &name);
    let job = jobs::create(&f.app, req).await.unwrap();
    let done = wait(&f.app, job, JobState::Completed).await;
    let result = done.result.unwrap();
    assert_eq!(result["reference"], f.reference);
    assert_eq!(result["reference_bound"], true);
    assert_eq!(result["sha256"], sha(&fs::read(dir.join(&name)).unwrap()));
    assert_eq!(
        result["index_sha256"],
        sha(&fs::read(dir.join(format!("{name}.crai"))).unwrap())
    );
    let zip_dir = folder.join("压".repeat(229 - units - 1));
    fs::create_dir(&zip_dir).unwrap();
    let zip_name = format!("{}测试.zip", "x".repeat(20));
    assert_eq!(zip_dir.join(&zip_name).as_os_str().encode_wide().count(), 256);
    assert_eq!(dir.join(&name).as_os_str().encode_wide().count(), 251);
    let req = pack(JobKind::ReadsZip, &zip_dir, &zip_name);
    let job = jobs::create(&f.app, req).await.unwrap();
    let zip = wait(&f.app, job, JobState::Completed).await;
    assert_eq!(
        zip.result.unwrap()["sha256"],
        sha(&fs::read(zip_dir.join(&zip_name)).unwrap())
    );
    let verify = |source_job_id| CreateJobRequest {
        kind: JobKind::PackVerify,
        verification: Some(jobs::PackVerification {
            source_job_id,
            copy_path: None,
        }),
        ..Default::default()
    };
    for source in [done.id, zip.id] {
        let job = jobs::create(&f.app, verify(source)).await.unwrap();
        wait(&f.app, job, JobState::Completed).await;
    }
    let before = jobs::list(&f.app, "all", 1, 10).await.unwrap().1;
    for (kind, len, name) in [
        (JobKind::ReadsCram, 214, "private.cram".to_owned()),
        (JobKind::ReadsZip, 230, "private.zip".to_owned()),
        (JobKind::ReadsCram, 213, format!("{}.cram", "x".repeat(33))),
        (JobKind::ReadsZip, 213, format!("{}.zip", "x".repeat(39))),
        (JobKind::ReadsCram, 213, format!("{}AB.cram", "甲".repeat(63))),
    ] {
        let out = folder.join("x".repeat(len - units - 1));
        fs::create_dir_all(&out).unwrap();
        let err = jobs::create(&f.app, pack(kind, &out, &name)).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::PathTooLong);
        assert!(err.detail.is_none());
        assert!(!json!(err).to_string().contains(&name));
        assert_eq!(fs::read_dir(out).unwrap().count(), 0);
    }
    assert_eq!(jobs::list(&f.app, "all", 1, 10).await.unwrap().1, before);
    assert_eq!(fs::read(f.input.join("合成.fastq")).unwrap(), raw.as_bytes());
    f.verify_reference();
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    assert_eq!(fs::read_dir(zip_dir).unwrap().count(), 1);
    assert_eq!(fs::read_dir(f.app.cfg.private_dir()).unwrap().count(), 0);
    f.app.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_archive_and_cram_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path()).await;
    let sam = f.app.tools().await.unwrap().samtools;
    let r1 = format!("@sample-secret\n{}\n+\n{}\n", &f.sequence[100..250], "IHG".repeat(50));
    let r2 = format!(
        "@sample-secret\n{}\n+\n{}\n",
        reverse_complement(&f.sequence[400..550]),
        "CBA".repeat(50)
    );
    let zipped = [gzip(r1.as_bytes()), gzip(r2.as_bytes())];
    for paired in [false, true] {
        let (stem, orig, second) = if paired {
            (
                "private-pair",
                vec![
                    ("R1.fastq.gz", zipped[0].as_slice()),
                    ("R2.fastq.gz", zipped[1].as_slice()),
                ],
                Some(f.register("private-mate.fq.gz", &zipped[1]).await),
            )
        } else {
            ("private-single", vec![("R1.fastq", r1.as_bytes())], None)
        };
        let filename = format!("{stem}.{}", if paired { "fastq.gz" } else { "fastq" });
        let first = f.register(&filename, orig[0].1).await;
        for (kind, ext) in [(JobKind::ReadsZip, "zip"), (JobKind::ReadsCram, "cram")] {
            let mut req = f.request(kind, &first, second.as_deref());
            let name = format!("{stem}.reads.{ext}");
            let path = f.output.join(&name);
            if !paired && kind == JobKind::ReadsZip {
                req.reference_id = None;
            }
            let reference = if req.reference_id.is_some() {
                f.reference.clone()
            } else {
                Value::Null
            };
            let job = jobs::create(&f.app, req.clone()).await.unwrap();
            let completed = wait(&f.app, job, JobState::Completed).await;
            let result = completed.result.unwrap();
            let hash = sha(&fs::read(&path).unwrap());
            assert_eq!(result["sha256"], hash);
            assert_eq!(result["paired"], paired);
            assert_eq!(result["reads"], orig.len());
            assert_eq!(result["bases"], orig.len() * 150);
            assert_eq!(result.get("reference"), Some(&reference));
            if kind == JobKind::ReadsZip {
                check_zip(&path, &orig, &reference);
            } else {
                let registered = files::get(&f.app, result["output_file_id"].as_str().unwrap())
                    .await
                    .unwrap();
                assert_eq!(
                    fs::canonicalize(registered.path).unwrap(),
                    fs::canonicalize(&path).unwrap()
                );
                assert_eq!(registered.reference_id.as_deref(), Some(f.rid.as_str()));
                assert_eq!(result["reference_bound"], true);
                assert_eq!(
                    result["index_sha256"],
                    sha(&fs::read(path.with_extension("cram.crai")).unwrap())
                );
                check_cram(&sam, &f, &name, paired);
                let copy = f.output.join(format!("copy-{name}"));
                fs::copy(&path, &copy).unwrap();
                let idx = copy.with_extension("cram.crai");
                fs::hard_link(path.with_extension("cram.crai"), &idx).unwrap();
                let verify = CreateJobRequest {
                    kind: JobKind::PackVerify,
                    verification: Some(jobs::PackVerification {
                        source_job_id: completed.id,
                        copy_path: Some(copy.to_string_lossy().into_owned()),
                    }),
                    ..Default::default()
                };
                assert_eq!(
                    jobs::create(&f.app, verify.clone()).await.unwrap_err().code,
                    ErrorCode::SameFile
                );
                fs::remove_file(&idx).unwrap();
                fs::copy(path.with_extension("cram.crai"), &idx).unwrap();
                let job = jobs::create(&f.app, verify).await.unwrap();
                wait(&f.app, job, JobState::Completed).await;
                let external = CreateJobRequest {
                    kind: JobKind::PackVerify,
                    reference_id: Some(f.rid.clone()),
                    portable: Some(jobs::PortableVerification {
                        path: copy.to_str().unwrap().into(),
                        sha256: hash.clone(),
                        index_sha256: Some(result["index_sha256"].as_str().unwrap().into()),
                        reference_sha256: Some(reference["sha256"].as_str().unwrap().into()),
                    }),
                    ..Default::default()
                };
                let job = jobs::create(&f.app, external).await.unwrap();
                let verified = wait(&f.app, job, JobState::Completed).await;
                assert_eq!(
                    verified.result,
                    Some(json!({
                        "verified":true, "portable":true, "reference_verified":true,
                        "bytes":result["bytes"], "index_bytes":result["index_bytes"]
                    }))
                );
                fs::remove_file(copy).unwrap();
                fs::remove_file(idx).unwrap();
            }
            assert_eq!(
                jobs::create(&f.app, req).await.unwrap_err().code,
                ErrorCode::OutputExists
            );
            assert_eq!(sha(&fs::read(&path).unwrap()), hash);
            assert_eq!(fs::read(f.input.join(&filename)).unwrap(), orig[0].1);
            if paired {
                assert_eq!(fs::read(f.input.join("private-mate.fq.gz")).unwrap(), zipped[1]);
            }
            f.verify_reference();
        }
    }
    f.app.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_pairs_missing_reference_and_cancel_publish_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path()).await;
    let raw = format!("@read-A\n{}\n+\n{}\n", &f.sequence[100..250], "I".repeat(150));
    let mate = raw.replace("@read-A", "@read-B");
    let first = f.register("first.fastq", raw.as_bytes()).await;
    let second = f.register("second.fastq", mate.as_bytes()).await;
    // Losing either executable must fail during planning, before a private
    // directory, job row, CRAM or companion index can be created.
    let before = jobs::list(&f.app, "all", 1, 10).await.unwrap().1;
    let original = f.app.engines.read().await.clone();
    for (aligner, relative) in [(true, false), (false, false), (true, true), (false, true)] {
        if relative && !cfg!(windows) {
            continue;
        }
        {
            let mut engines = f.app.engines.write().await;
            let tool = if aligner {
                &mut engines.minimap2
            } else {
                &mut engines.samtools
            };
            if relative {
                tool.path = PathBuf::from("tools").join(tool.path.file_name().unwrap());
            } else {
                tool.ok = false;
            }
        }
        let err = jobs::create(&f.app, f.request(JobKind::ReadsCram, &first, None))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::EngineNotFound);
        assert!(err.detail.is_none());
        f.assert_clean();
        *f.app.engines.write().await = original.clone();
    }
    assert_eq!(jobs::list(&f.app, "all", 1, 10).await.unwrap().1, before);
    // The admission check must use the actual output volume even when
    // the optional UI estimate has not been requested.
    {
        use genome_service::settings::{StorageSettings, KEY_STORAGE};
        let storage: StorageSettings = f.app.get_setting(KEY_STORAGE).await.unwrap();
        f.app
            .put_setting(
                KEY_STORAGE,
                StorageSettings {
                    low_water_bytes: 1 << 52,
                    ..storage.clone()
                },
            )
            .await
            .unwrap();
        for kind in [JobKind::ReadsZip, JobKind::ReadsCram] {
            let err = jobs::create(&f.app, f.request(kind, &first, None)).await.unwrap_err();
            assert_eq!(err.code, ErrorCode::DiskSpaceLow);
            assert!(err.detail.is_none());
            assert_eq!(jobs::list(&f.app, "all", 1, 10).await.unwrap().1, before);
            f.assert_clean();
        }
        f.app.put_setting(KEY_STORAGE, storage).await.unwrap();
    }
    let mut no_ref = f.request(JobKind::ReadsCram, &first, None);
    no_ref.reference_id = None;
    assert_eq!(
        jobs::create(&f.app, no_ref).await.unwrap_err().code,
        ErrorCode::ReferenceMissing
    );
    let mut unverified = f.request(JobKind::ReadsCram, &first, None);
    let pending_ref = f.input.join("unverified.fa");
    fs::write(&pending_ref, format!(">chrSynthetic\n{}\n", f.sequence)).unwrap();
    let record = f
        .app
        .db
        .with(|c| {
            genome_storage::references::insert(
                c,
                &genome_storage::references::NewReference {
                    name: "pending".into(),
                    fasta_path: pending_ref.to_string_lossy().into_owned(),
                    ..Default::default()
                },
            )
        })
        .unwrap();
    unverified.reference_id = Some(record.id);
    assert_eq!(
        jobs::create(&f.app, unverified).await.unwrap_err().code,
        ErrorCode::ReferenceMismatch
    );
    f.assert_clean();
    for kind in [JobKind::ReadsZip, JobKind::ReadsCram] {
        let req = f.request(kind, &first, Some(&second));
        let invalid = jobs::create(&f.app, req).await.unwrap();
        let failed = wait(&f.app, invalid, JobState::Failed).await;
        assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::InvalidInput.as_str()));
        f.assert_clean();
    }
    let linked = f.input.join("same-data.fastq");
    match fs::hard_link(f.input.join("first.fastq"), &linked) {
        Ok(()) => {
            let alias = files::register(&f.app, linked.to_str().unwrap(), true).await.unwrap();
            assert_ne!(alias.id, first);
            for kind in [JobKind::ReadsZip, JobKind::ReadsCram] {
                let req = f.request(kind, &first, Some(&alias.id));
                assert_eq!(jobs::create(&f.app, req).await.unwrap_err().code, ErrorCode::SameFile);
                f.assert_clean();
            }
            assert_eq!(fs::read(linked).unwrap(), raw.as_bytes());
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::Unsupported | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            eprintln!("Test volume lacks hard-link support or permission ({:?})", e.kind());
        }
        Err(e) => panic!("Cannot create hard-link fixture: {e}"),
    }
    let mut cancel = f.request(JobKind::ReadsCram, &first, None);
    cancel.output_name = Some("cancel.reads.cram".into());
    // Cancel an executing job, not just an item waiting in the queue.
    let mut events = f.app.subscribe();
    let pending = jobs::create(&f.app, cancel).await.unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let genome_service::events::Event::JobUpdated(job) = events.recv().await.unwrap() {
                if job.id == pending.id && job.state == JobState::Running {
                    break;
                }
            }
        }
    })
    .await
    .unwrap();
    jobs::cancel(&f.app, &pending.id).await.unwrap();
    wait(&f.app, pending, JobState::Cancelled).await;
    f.assert_clean();
    // A drive can return under the same path with different reference bytes.
    // The database still says verified, and the contig name and length match.
    let fasta = f.input.parent().unwrap().join("private-ref.fa");
    let pristine = fs::read(&fasta).unwrap();
    let mut swapped = pristine.clone();
    let i = swapped.len() - 2;
    swapped[i] = if swapped[i] == b'A' { b'C' } else { b'A' };
    fs::write(&fasta, &swapped).unwrap();
    for kind in [JobKind::ReadsZip, JobKind::ReadsCram] {
        let job = jobs::create(&f.app, f.request(kind, &first, None)).await.unwrap();
        let failed = wait(&f.app, job, JobState::Failed).await;
        assert_eq!(
            failed.error_code.as_deref(),
            Some(ErrorCode::ReferenceMismatch.as_str())
        );
        f.assert_clean();
        assert_eq!(fs::read(&fasta).unwrap(), swapped);
    }
    fs::write(&fasta, pristine).unwrap();
    let blocker = f.output.join("first.reads.cram.crai");
    fs::write(&blocker, b"keep").unwrap();
    let conflict = f.request(JobKind::ReadsCram, &first, None);
    assert_eq!(
        jobs::create(&f.app, conflict).await.unwrap_err().code,
        ErrorCode::OutputExists
    );
    assert_eq!(fs::read(blocker).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&f.output).unwrap().count(), 1);
    assert_eq!(fs::read(f.input.join("first.fastq")).unwrap(), raw.as_bytes());
    assert_eq!(fs::read(f.input.join("second.fastq")).unwrap(), mate.as_bytes());
    f.verify_reference();
    f.app.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn instrument_archive_requires_a_current_preview_excludes_other_files_and_never_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path()).await;
    let src = f.input.join("DoNotExposeSource");
    fs::create_dir_all(src.join("Lane 1")).unwrap();
    let name = src.to_str().unwrap().to_owned();
    let scan = || jobs::preview_instrument(&f.app, name.clone());
    let empty = scan().await.unwrap();
    assert_eq!(empty["files"], 0);
    fs::write(src.join("ignore.txt"), b"private").unwrap();
    fs::write(src.join(".hidden.cbcl"), b"secret").unwrap();
    let sample = src.join("Lane 1").join("cycle.bcl");
    let raw = vec![13; 384 << 10];
    fs::write(&sample, &raw).unwrap();
    let before = scan().await.unwrap();
    assert_eq!(before["files"], 1);
    assert_eq!(before["skipped"], 2);
    assert_eq!(before["bytes"], raw.len());
    assert_eq!(before["formats"], json!({"bcl":1}));
    assert!(!before.to_string().contains("DoNotExposeSource"));
    let mut req = CreateJobRequest {
        kind: JobKind::InstrumentZip,
        reference_id: Some(f.rid.clone()),
        output_dir: Some(f.output.to_str().unwrap().to_owned()),
        instrument: Some(jobs::InstrumentSelection {
            directory: name.clone(),
            fingerprint: before["fingerprint"].as_str().unwrap().into(),
            confirmed: false,
        }),
        ..Default::default()
    };
    assert_eq!(
        jobs::create(&f.app, req.clone()).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );
    req.instrument.as_mut().unwrap().confirmed = true;
    let mut unsafe_req = req.clone();
    unsafe_req.output_dir = Some(src.join("Lane 1").to_string_lossy().into_owned());
    assert_eq!(
        jobs::create(&f.app, unsafe_req).await.unwrap_err().code,
        ErrorCode::PathForbidden
    );
    let mut unsafe_req = req.clone();
    unsafe_req.output_name = Some("../escaped.zip".into());
    assert_eq!(
        jobs::create(&f.app, unsafe_req).await.unwrap_err().code,
        ErrorCode::InvalidInput
    );
    assert_eq!(
        jobs::preview_instrument(&f.app, tmp.path().to_string_lossy().into_owned())
            .await
            .unwrap_err()
            .code,
        ErrorCode::PathForbidden
    );
    let signal = src.join("instrument.pod5");
    fs::write(&signal, b"opaque").unwrap();
    assert_eq!(
        jobs::create(&f.app, req.clone()).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    f.assert_clean();
    req.instrument.as_mut().unwrap().fingerprint = scan().await.unwrap()["fingerprint"].as_str().unwrap().into();
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    assert!(job.input_redacted.is_none());
    assert!(!serde_json::to_string(&job).unwrap().contains("DoNotExposeSource"));
    let finished = wait(&f.app, job, JobState::Completed).await;
    let data = finished.result.unwrap();
    let zip = f.output.join("instrument.zip");
    let bytes = fs::read(&zip).unwrap();
    assert_eq!(data["sha256"], sha(&bytes));
    assert_eq!(data["file_count"], 2);
    assert_eq!(data["input_bytes"], raw.len() + 6);
    assert_eq!(data["reference"], f.reference);
    assert!(!data.to_string().contains("cycle.bcl"));
    assert!(!String::from_utf8_lossy(&bytes).contains("DoNotExposeSource"));
    assert!(bytes.len() < raw.len());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(z.len(), 3);
    let receipt: Value = serde_json::from_reader(z.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(receipt["layout"], "instrument");
    assert_eq!(receipt["reference"], f.reference);
    assert_eq!(receipt["files"].as_array().unwrap().len(), 2);
    assert!(!receipt.to_string().contains("cycle.bcl"));
    for i in 0..2 {
        let mut entry = z.by_index(i).unwrap();
        let mut body = Vec::new();
        entry.read_to_end(&mut body).unwrap();
        match entry.name().unwrap().as_ref() {
            "data/Lane 1/cycle.bcl" => assert_eq!(body, raw),
            "data/instrument.pod5" => assert_eq!(body, b"opaque"),
            other => panic!("unexpected ZIP entry {other}"),
        }
        assert_eq!(
            receipt["files"][i],
            json!({"bytes":body.len(),"sha256":sha(&body),"index":i})
        );
    }
    assert_eq!(
        jobs::create(&f.app, req).await.unwrap_err().code,
        ErrorCode::OutputExists
    );
    assert_eq!(sha(&fs::read(&zip).unwrap()), data["sha256"]);
    assert_eq!(fs::read(&sample).unwrap(), raw);
    assert_eq!(fs::read(&signal).unwrap(), b"opaque");
    assert_eq!(fs::read_dir(&f.output).unwrap().count(), 1);
    f.verify_reference();
    f.app.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelled_instrument_archive_can_be_retried_without_exposing_private_input() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path()).await;
    let raw = f.input.join("signal.fast5");
    fs::write(&raw, vec![4u8; 8 << 20]).unwrap();
    let directory = f.input.to_string_lossy().into_owned();
    let preview = jobs::preview_instrument(&f.app, directory.clone()).await.unwrap();
    let req = CreateJobRequest {
        kind: JobKind::InstrumentZip,
        output_dir: Some(f.output.to_string_lossy().into_owned()),
        instrument: Some(jobs::InstrumentSelection {
            directory,
            fingerprint: preview["fingerprint"].as_str().unwrap().into(),
            confirmed: true,
        }),
        ..Default::default()
    };
    let j = jobs::create(&f.app, req).await.unwrap();
    let id = j.id.clone();
    jobs::cancel(&f.app, &id).await.unwrap();
    wait(&f.app, j, JobState::Cancelled).await;
    f.assert_clean();
    let retry = jobs::retry(&f.app, &id).await.unwrap();
    assert!(retry.params["request"]["instrument"].get("directory").is_none());
    let done = wait(&f.app, retry, JobState::Completed).await;
    let result = done.result.unwrap();
    assert!(result["reference"].is_null());
    assert!(f.output.join("instrument.zip").is_file());
    assert_eq!(fs::metadata(&raw).unwrap().len(), 8 << 20);
    f.app.stop().await;
}
