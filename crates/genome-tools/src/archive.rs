// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Safe extraction for downloaded tool archives (zip-slip protection, entry
//! count and uncompressed byte limits, symlink skipping for tarballs).

use flate2::read::GzDecoder;
use genome_core::paths::safe_relative;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

const MAX_ENTRIES: usize = 10_000;
const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB

pub fn extract_archive(archive_path: &Path, format: &str, dest_dir: &Path, binary_name: &str) -> Result<(), String> {
    fs::create_dir(dest_dir).map_err(|e| format!("create extract dir: {e}"))?;
    match format {
        "zip" => extract_zip(archive_path, dest_dir, binary_name),
        "tar_gz" => extract_tar_gz(archive_path, dest_dir, binary_name),
        "raw" => {
            let file_name = if cfg!(windows) && !binary_name.ends_with(".exe") && !binary_name.ends_with(".jar") {
                format!("{binary_name}.exe")
            } else {
                binary_name.to_string()
            };
            let target = dest_dir.join(file_name);
            genome_core::paths::validate_file_name(binary_name).map_err(|_| "invalid binary name")?;
            let mut remaining = MAX_TOTAL_BYTES;
            copy_bounded(
                File::open(archive_path).map_err(|e| e.to_string())?,
                File::create_new(&target).map_err(|e| e.to_string())?,
                &mut remaining,
            )?;
            if !binary_name.ends_with(".jar") {
                mark_executable(&target);
            }
            Ok(())
        }
        other => Err(format!("unsupported archive format: {other}")),
    }
}

fn should_be_exec(rel: &Path, binary_name: &str) -> bool {
    let fname = rel
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let bin = binary_name.to_ascii_lowercase();
    if fname == bin || fname == format!("{bin}.exe") {
        return true;
    }
    rel.components().any(|c| c.as_os_str() == "bin")
}

#[cfg(unix)]
fn mark_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn mark_executable(_path: &Path) {}

fn copy_bounded(mut src: impl Read, mut dst: impl io::Write, remaining: &mut u64) -> Result<(), String> {
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = src.read(&mut buf).map_err(|e| format!("read archive entry: {e}"))?;
        if n == 0 {
            break;
        }
        if n as u64 > *remaining {
            return Err("archive exceeds uncompressed size limit".into());
        }
        *remaining -= n as u64;
        dst.write_all(&buf[..n]).map_err(|e| format!("write file: {e}"))?;
    }
    Ok(())
}

fn extract_zip(archive_path: &Path, dest_dir: &Path, binary_name: &str) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|e| format!("open zip: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("read zip: {e}"))?;
    if zip.len() > MAX_ENTRIES {
        return Err("zip archive contains too many entries".into());
    }
    let mut remaining = MAX_TOTAL_BYTES;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| format!("zip entry {i}: {e}"))?;
        if entry.is_symlink() || entry.name().map_err(|_| "invalid zip name")?.contains(['\\', ':']) {
            return Err("unsafe zip entry".into());
        }
        let Some(name_path) = entry.enclosed_name() else {
            return Err("unsafe path in zip archive".into());
        };
        let Some(rel) = safe_relative(&name_path) else {
            return Err("unsafe path in zip archive".into());
        };
        let out_path = dest_dir.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("mkdir: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
            }
            let out = File::create_new(&out_path).map_err(|e| format!("create file: {e}"))?;
            copy_bounded(entry, out, &mut remaining)?;
            if should_be_exec(&rel, binary_name) {
                mark_executable(&out_path);
            }
        }
    }
    Ok(())
}

fn extract_tar_gz(archive_path: &Path, dest_dir: &Path, binary_name: &str) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|e| format!("open tar.gz: {e}"))?;
    let mut ar = tar::Archive::new(GzDecoder::new(file));
    let mut remaining = MAX_TOTAL_BYTES;
    let mut count = 0usize;
    for item in ar.entries().map_err(|e| format!("read tar entries: {e}"))? {
        count += 1;
        if count > MAX_ENTRIES {
            return Err("tar archive contains too many entries".into());
        }
        let entry = item.map_err(|e| format!("tar entry: {e}"))?;
        let etype = entry.header().entry_type();
        if !(etype.is_dir() || etype.is_file()) || entry.path_bytes().iter().any(|b| matches!(b, b':' | b'\\')) {
            return Err("unsafe tar entry".into());
        }
        let path = entry.path().map_err(|e| format!("tar path: {e}"))?.into_owned();
        let Some(rel) = safe_relative(&path) else {
            return Err(format!("unsafe path in tar archive: {}", path.display()));
        };
        let out_path = dest_dir.join(&rel);
        if etype.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("mkdir: {e}"))?;
        } else if etype.is_file() {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
            }
            let out = File::create_new(&out_path).map_err(|e| format!("create file: {e}"))?;
            copy_bounded(entry, out, &mut remaining)?;
            if should_be_exec(&rel, binary_name) {
                mark_executable(&out_path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn extracts_zip_and_rejects_traversal() {
        let d = tempfile::tempdir().unwrap();
        let zpath = d.path().join("ok.zip");
        {
            let mut zw = zip::ZipWriter::new(File::create(&zpath).unwrap());
            zw.start_file("sub/tool", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"binary").unwrap();
            zw.finish().unwrap();
        }
        let out = d.path().join("out");
        extract_archive(&zpath, "zip", &out, "tool").unwrap();
        assert_eq!(fs::read(out.join("sub/tool")).unwrap(), b"binary");

        assert!(extract_archive(&zpath, "zip", &out, "tool").is_err());
        let bad = d.path().join("bad.zip");
        {
            let mut zw = zip::ZipWriter::new(File::create(&bad).unwrap());
            zw.start_file("../evil", zip::write::SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        assert!(extract_archive(&bad, "zip", &d.path().join("out2"), "tool").is_err());
    }

    #[test]
    fn extracts_tar_gz_and_raw() {
        let d = tempfile::tempdir().unwrap();
        let tpath = d.path().join("ok.tar.gz");
        {
            let f = File::create(&tpath).unwrap();
            let enc = GzEncoder::new(f, Compression::fast());
            let mut tw = tar::Builder::new(enc);
            let data = b"seqkit-bin";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tw.append_data(&mut header, "bin/seqkit", &data[..]).unwrap();
            tw.finish().unwrap();
        }
        let out = d.path().join("tar_out");
        extract_archive(&tpath, "tar_gz", &out, "seqkit").unwrap();
        assert_eq!(fs::read(out.join("bin/seqkit")).unwrap(), b"seqkit-bin");

        let raw = d.path().join("mosdepth-dl");
        fs::write(&raw, b"mosdepth-bin").unwrap();
        let raw_out = d.path().join("raw_out");
        extract_archive(&raw, "raw", &raw_out, "mosdepth").unwrap();
        let expected = if cfg!(windows) { "mosdepth.exe" } else { "mosdepth" };
        assert_eq!(fs::read(raw_out.join(expected)).unwrap(), b"mosdepth-bin");
    }
}
