// SPDX-License-Identifier: AGPL-3.0-only
//! Re-walk from a pinned directory on each pass. Open regular files only
//! while their parent is held; never follow a link to fetch a child.
use super::*;
use genome_core::paths::validate_file_name;
use std::collections::HashSet;
use std::ffi::OsString;

#[cfg(unix)]
#[path = "unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

enum EntryKind {
    File,
    Directory,
    #[cfg(windows)]
    Hidden,
    LinkOrSpecial,
}

#[cfg(unix)]
pub(in crate::transform::reads) fn pin_directory(path: &Path) -> AppResult<File> {
    platform::root(path)
}

/// The caller checks the directory and exact child against PathPolicy.
/// Never resolve an arbitrary name supplied by a ZIP or manifest.
pub(in crate::transform::reads) fn open_fixed(root: &Path, name: &str) -> AppResult<File> {
    if !root.is_absolute() || !matches!(name, "R1.fastq" | "R1.fastq.gz" | "R2.fastq" | "R2.fastq.gz") {
        return Err(denied());
    }
    #[cfg(windows)]
    platform::local_path(root)?;
    let dir = platform::root(root)?;
    let before = platform::stamp(&dir, true)?.ok_or_else(denied)?;
    let path = root.join(name);
    if !matches!(platform::kind(&dir, &path, name)?, EntryKind::File) {
        return Err(denied());
    }
    let file = platform::child(&dir, &path, name, false)?;
    let child = platform::stamp(&file, false)?.ok_or_else(denied)?;
    if before.volume != child.volume || platform::stamp(&dir, true)? != Some(before) {
        return Err(denied());
    }
    Ok(file)
}

pub(super) fn format(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    ["bcl.gz", "bcl", "cbcl", "fast5", "pod5", "blow5", "slow5"]
        .into_iter()
        .find(|suffix| name.strip_suffix(suffix).is_some_and(|s| s.ends_with('.')))
}

fn portable(name: &str) -> AppResult<()> {
    // A conservative portable alphabet. In particular, don't silently change
    // decomposed names, alternate streams, bidi controls or compatibility glyphs.
    validate_file_name(name).map_err(|_| invalid())?;
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    if name.starts_with(['.', ' '])
        || name.contains('~')
        || !name
            .chars()
            .all(|c| matches!(c, ' '..='~' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'))
        || matches!(
            stem.to_ascii_uppercase().as_str(),
            "CONIN$" | "CONOUT$" | "CLOCK$" | "COM0" | "LPT0"
        )
        || validate_file_name(stem).is_err()
    {
        return Err(invalid());
    }
    Ok(())
}

#[test]
fn rejects_ambiguous_or_nonportable_names() {
    for name in [
        "CON.bcl",
        "con .bcl",
        "Nul.SLOW5",
        "AUX.1.bcl",
        "Lpt9.fast5",
        "CONIN$.pod5",
        "COM¹.pod5",
        "..",
        ".hidden.pod5",
        "../x.pod5",
        r"dir\name.pod5",
        "key:more.cbcl",
        "name~1.BCL",
        "x. ",
        " leading",
        "a\u{202e}.bcl",
        "a\u{301}.bcl",
        "ends.",
    ] {
        assert!(portable(name).is_err());
    }
    assert!(portable("测试 12_3#1.bcl.gz").is_ok());
}

struct Walk<'a, F> {
    policy: &'a PathPolicy,
    token: &'a CancellationToken,
    visitor: F,
    inventory: Inventory,
    fingerprint: Sha256,
    visited: usize,
    volume: u64,
    directories: HashSet<u64>,
}

impl<F: FnMut(&Item, &mut File) -> AppResult<()>> Walk<'_, F> {
    fn visit(&mut self, dir: &File, path: &Path, prefix: &str, depth: usize) -> AppResult<()> {
        check(self.token)?;
        if depth > MAX_DEPTH {
            return Err(invalid());
        }
        let before = platform::stamp(dir, true)?.ok_or_else(changed)?;
        if before.volume != self.volume || !self.directories.insert(before.id) {
            return Err(denied());
        }
        self.fingerprint.update(b"D");
        self.fingerprint.update(prefix.as_bytes());
        self.fingerprint.update([0]);
        before.update(&mut self.fingerprint);
        let mut children = Vec::<OsString>::new();
        platform::list(dir, path, |name| {
            check(self.token)?;
            self.visited += 1;
            if self.visited > MAX_VISITED {
                return Err(invalid());
            }
            children.push(name);
            Ok(())
        })?;
        children.sort_unstable();
        let mut keys = HashSet::new();
        for raw in children {
            check(self.token)?;
            let reasons = &mut self.inventory.summary.skip_reasons;
            if raw.as_encoded_bytes().starts_with(b".") {
                reasons.hidden += 1;
                continue;
            }
            let name = raw.to_str().ok_or_else(invalid)?;
            let child = path.join(&raw);
            let is_dir = match platform::kind(dir, &child, name)? {
                EntryKind::Directory => true,
                EntryKind::File => false,
                #[cfg(windows)]
                EntryKind::Hidden => {
                    reasons.hidden += 1;
                    continue;
                }
                EntryKind::LinkOrSpecial => {
                    reasons.links_or_special += 1;
                    continue;
                }
            };
            let ext = format(name);
            if !is_dir && ext.is_none() {
                reasons.unsupported += 1;
                continue;
            }
            portable(name)?;
            if !keys.insert(name.to_ascii_lowercase()) {
                return Err(invalid());
            }
            let relative = format!("{prefix}{name}");
            if relative.len() > MAX_PATH {
                return Err(invalid());
            }
            if self.policy.check_resolved(&child).is_err() {
                reasons.excluded += 1;
                continue;
            }
            #[cfg(windows)]
            if platform::excluded(self.policy, &child) {
                reasons.excluded += 1;
                continue;
            }
            let mut file = platform::child(dir, &child, name, is_dir)?;
            if is_dir {
                self.visit(&file, &child, &format!("{relative}/"), depth + 1)?;
                continue;
            }
            let Some(stamp) = platform::stamp(&file, false)? else {
                reasons.links_or_special += 1;
                continue;
            };
            if stamp.volume != self.volume {
                return Err(denied());
            }
            let summary = &mut self.inventory.summary;
            if self.inventory.items.len() >= MAX_FILES
                || stamp.bytes > MAX_FILE_BYTES
                || stamp.bytes > MAX_BYTES - summary.bytes
            {
                return Err(invalid());
            }
            let item = Item { relative, stamp };
            (self.visitor)(&item, &mut file)?;
            if platform::stamp(&file, false)? != Some(stamp) {
                return Err(changed());
            }
            self.fingerprint.update(b"F");
            self.fingerprint.update(item.relative.as_bytes());
            self.fingerprint.update([0]);
            stamp.update(&mut self.fingerprint);
            summary.files += 1;
            summary.bytes += stamp.bytes;
            *summary.formats.entry(ext.ok_or_else(invalid)?.to_string()).or_default() += 1;
            self.inventory.items.push(item);
        }
        if platform::stamp(dir, true)? != Some(before) {
            return Err(changed());
        }
        Ok(())
    }
}

pub(super) fn checked_root(policy: &PathPolicy, root: &Path) -> AppResult<PathBuf> {
    if !root.is_absolute()
        || root.parent().is_none()
        || root.file_name().is_none_or(|s| s.as_encoded_bytes().starts_with(b"."))
    {
        return Err(denied());
    }
    checked_directory(policy, root).map_err(|_| denied())
}

// Only recursive scanning forbids a hidden starting directory or a drive
// root. An explicitly selected output or backup may live in either.
pub(super) fn checked_directory(policy: &PathPolicy, root: &Path) -> AppResult<PathBuf> {
    #[cfg(windows)]
    platform::local_path(root)?;
    let canonical = policy.check_existing(root).map_err(|e| AppError::new(e.code))?;
    if !canonical.is_dir() {
        return Err(denied());
    }
    #[cfg(unix)]
    if canonical != root {
        return Err(denied());
    }
    #[cfg(windows)]
    if platform::excluded(policy, &canonical)
        || canonical.components().count() != root.components().count()
        || !canonical
            .components()
            .zip(root.components())
            .all(|(actual, supplied)| actual.as_os_str().eq_ignore_ascii_case(supplied.as_os_str()))
    {
        return Err(denied());
    }
    Ok(canonical)
}

pub(super) fn scan(
    policy: &PathPolicy,
    root: &Path,
    token: &CancellationToken,
    visitor: impl FnMut(&Item, &mut File) -> AppResult<()>,
) -> AppResult<Inventory> {
    check(token)?;
    let canonical = checked_root(policy, root)?;
    let root = canonical.as_path();
    let root_file = platform::root(root)?;
    let stamp = platform::stamp(&root_file, true)?.ok_or_else(denied)?;
    let mut walk = Walk {
        policy,
        token,
        visitor,
        visited: 0,
        volume: stamp.volume,
        directories: HashSet::new(),
        inventory: Inventory {
            summary: Preview {
                files: 0,
                bytes: 0,
                skipped: 0,
                skip_reasons: SkipReasons::default(),
                formats: BTreeMap::new(),
                fingerprint: String::new(),
                estimated_output_bytes: 0,
            },
            items: Vec::new(),
        },
        fingerprint: Sha256::new(),
    };
    walk.visit(&root_file, root, "", 0)?;
    check(token)?;
    let summary = &mut walk.inventory.summary;
    // Preserve existing fingerprints: only the total is part of the snapshot.
    let counts = &summary.skip_reasons;
    summary.skipped = counts.hidden + counts.links_or_special + counts.unsupported + counts.excluded;
    walk.fingerprint.update(summary.skipped.to_le_bytes());
    summary.fingerprint = hex::encode(walk.fingerprint.finalize());
    summary.estimated_output_bytes =
        summary.bytes + summary.bytes.div_ceil(50) + summary.files * 1024 + MAX_MANIFEST as u64;
    Ok(walk.inventory)
}

#[test]
fn skipped_entries_still_use_only_the_total_in_the_original_fingerprint() {
    let tmp = tempfile::tempdir().unwrap();
    let root = genome_core::paths::canonical(tmp.path()).unwrap().join("run");
    fs::create_dir_all(root.join(".omitted")).unwrap();
    fs::write(root.join(".omitted/private.bcl"), b"ignored").unwrap();
    fs::write(root.join("notes.txt"), b"ignored").unwrap();
    let policy = PathPolicy::new(vec![root.clone()], false);
    let plan = preview(&policy, &root, &CancellationToken::new()).unwrap();
    assert_eq!((plan.files, plan.skipped), (0, 2));
    assert_eq!((plan.skip_reasons.hidden, plan.skip_reasons.unsupported), (1, 1));
    let dir = platform::root(&root).unwrap();
    let mut old = Sha256::new();
    old.update(b"D\0");
    platform::stamp(&dir, true).unwrap().unwrap().update(&mut old);
    old.update(2u64.to_le_bytes());
    assert_eq!(plan.fingerprint, hex::encode(old.finalize()));
}
