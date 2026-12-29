// SPDX-License-Identifier: AGPL-3.0-only
//! Local BAM/CRAM preflight. The caller keeps app.tool_lock for the whole
//! comparison and compares two snapshots before returning aggregate results.
use super::super::{autosome, dictionary};
use crate::{
    files,
    genome::{coverage::Alignment, current, local_hts_path, mismatch, window::capture, HtsSnapshot},
    App,
};
use genome_core::{
    fasta::ContigDigest,
    format::{detect_path, FileFormat},
    header::SamHeader,
    AppError, AppResult, ErrorCode,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(PartialEq, Eq)]
pub(super) struct Source {
    pub(super) path: PathBuf,
    pub(super) index: PathBuf,
    pub(super) fasta: PathBuf,
    pub(super) bcf: PathBuf,
    pub(super) cache: PathBuf,
    pub(super) format: &'static str,
    pub(super) chromosomes: Vec<ContigDigest>,
    pub(super) rows: Vec<ContigDigest>,
    pub(super) rgs: Vec<String>,
    snapshot: HtsSnapshot,
    header: SamHeader,
    tools: [ToolStamp; 2],
}

// Executables are probed by the app, not user-selected genomic inputs.
// Their installation directory can legitimately be outside NAS read roots.
#[derive(PartialEq, Eq)]
struct ToolStamp {
    path: PathBuf,
    resolved: PathBuf,
    size: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created: u64,
}

impl ToolStamp {
    fn read(path: &Path) -> AppResult<Self> {
        local_hts_path(path)?;
        let resolved = genome_core::paths::canonical(path)?;
        local_hts_path(&resolved)?;
        let m = resolved.symlink_metadata()?;
        if !m.is_file() || m.len() == 0 {
            return Err(AppError::new(ErrorCode::EngineNotFound));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        Ok(Self {
            path: path.to_owned(),
            resolved,
            size: m.len(),
            modified: m.modified()?,
            #[cfg(unix)]
            identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
            #[cfg(windows)]
            created: m.creation_time(),
        })
    }
}

impl Source {
    pub(super) fn check_snapshot(&self, app: &App) -> AppResult<()> {
        if HtsSnapshot::alignment(app, &self.path, &self.index, &self.fasta)? != self.snapshot
            || self
                .tools
                .iter()
                .any(|t| ToolStamp::read(&t.path).as_ref().ok() != Some(t))
        {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        Ok(())
    }
    pub(super) fn verified_inputs(&self) -> [&Path; 6] {
        [
            &self.path,
            &self.index,
            &self.fasta,
            &self.snapshot.fai.path,
            &self.tools[0].resolved,
            &self.tools[1].resolved,
        ]
    }
}

fn invalid() -> AppError {
    AppError::invalid(
        "请选择按坐标排序的单样本 BAM 或 CRAM，每个读组都需要唯一 ID 和相同的有效样本名。",
        "Choose a coordinate-sorted BAM or CRAM with unique read group IDs and one consistent sample name.",
    )
}

// Never resolve a path supplied by the alignment header. Explicitly pinning
// the FASTA must not allow a fallback to a different file via @SQ UR.
fn check_header(raw: &str, header: &SamHeader, cram: bool, fasta: &Path) -> AppResult<Vec<String>> {
    if header.sort_order.as_deref() != Some("coordinate") || header.read_groups.is_empty() {
        return Err(invalid());
    }
    let mut hd = false;
    let mut sq = HashSet::new();
    for line in raw.lines() {
        let mut fields = line.split('\t');
        let Some(kind @ ("@HD" | "@SQ" | "@RG")) = fields.next() else {
            continue;
        };
        let mut seen = HashSet::new();
        for tag in fields {
            let (key, value) = tag.split_once(':').ok_or_else(invalid)?;
            if key.len() != 2 || !seen.insert(key) || value.chars().any(char::is_control) {
                return Err(invalid());
            }
            if kind == "@SQ" && key == "SN" && (value.is_empty() || !sq.insert(value)) {
                return Err(mismatch());
            }
            if cram
                && kind == "@SQ"
                && key == "UR"
                && (local_hts_path(Path::new(value)).is_err() || Path::new(value) != fasta)
            {
                return Err(AppError::new(ErrorCode::PathForbidden).with_messages(
                    "CRAM 文件头中的参考地址必须指向所选本地参考文件。",
                    "CRAM reference paths must match the selected local FASTA.",
                ));
            }
        }
        match kind {
            "@HD" if hd => return Err(invalid()),
            "@HD" => hd = true,
            "@SQ" if !["SN", "LN", "M5"].iter().all(|key| seen.contains(key)) => return Err(mismatch()),
            _ => {}
        }
    }
    if !hd || sq.is_empty() || sq.len() != header.sequences.len() {
        return Err(mismatch());
    }
    let sample = header.read_groups[0].sample.as_deref().ok_or_else(invalid)?;
    if sample.is_empty() || sample == "." || sample.trim() != sample {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    for rg in &header.read_groups {
        // IDs go into the private bcftools read-group list. Special values
        // such as "*" or "?" must never select unassigned reads.
        if rg.sample.as_deref() != Some(sample)
            || rg.id.is_empty()
            || rg.id.len() > 255
            || !rg
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.:-+".contains(&c))
            || rg.id == "."
            || !ids.insert(&rg.id)
        {
            return Err(invalid());
        }
    }
    Ok(header.read_groups.iter().map(|rg| rg.id.clone()).collect())
}

// HTSlib may prefer a CSI over a BAI and also recognizes shortened
// extensions. Do not let an alternate sibling bypass the checked index.
fn unambiguous_index(path: &Path, selected: &Path, format: FileFormat) -> AppResult<()> {
    let extensions: &[&str] = match format {
        FileFormat::Bam => &["bai", "csi"],
        FileFormat::Cram => &["crai"],
        _ => return Err(invalid()),
    };
    for suffix in extensions {
        for other in [
            PathBuf::from(format!("{}.{suffix}", path.display())),
            path.with_extension(suffix),
        ] {
            if other != selected && other != path && (other.is_symlink() || other.try_exists()?) {
                return Err(AppError::new(ErrorCode::Conflict).with_messages(
                    "发现多份可能冲突的索引，请检查 BAM 或 CRAM 索引。",
                    "Multiple index candidates found. Check the BAM or CRAM index.",
                ));
            }
        }
    }
    Ok(())
}

pub(super) async fn inspect(app: &App, id: &str, reference_id: &str, assembly: &str) -> AppResult<Source> {
    let file = files::get(app, id).await?;
    let input = current(app, &file)?;
    let header = file.header.as_ref().ok_or_else(invalid)?;
    let first = header
        .sequences
        .iter()
        .find(|s| autosome(&s.name).is_some())
        .ok_or_else(mismatch)?;
    let tools = app.tools().await?;
    let bcf = crate::vcf::engine(app).await?;
    let stamps = [ToolStamp::read(&tools.samtools)?, ToolStamp::read(&bcf)?];
    let source = Alignment::open(app, id, reference_id, &first.name, 1).await?;
    let snapshot = HtsSnapshot::alignment(app, &source.input, &source.index, &source.fasta)?;
    if input != source.input || header != &source.header || detect_path(&input)?.format != file.format {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    if detect_path(&source.fasta)?.format != FileFormat::Fasta {
        return Err(mismatch());
    }
    unambiguous_index(&input, &source.index, file.format)?;
    let (build, autosomes) = dictionary(&source.dict)?;
    if build != assembly || !(matches!(build, "GRCh37" | "GRCh38") || cfg!(test) && build == "sandbox") {
        return Err(mismatch());
    }
    let raw = capture(app, tools.view_header(&input)).await?;
    let raw = std::str::from_utf8(&raw).map_err(|_| invalid())?;
    if SamHeader::parse(raw) != source.header {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    let rgs = check_header(raw, &source.header, file.format == FileFormat::Cram, &source.fasta)?;
    // Alignment::open checks each @SQ against the local dictionary. Also
    // require the reverse direction for every primary autosome.
    let mut chromosomes = Vec::with_capacity(autosomes.len());
    for chr in autosomes {
        if !header
            .sequences
            .iter()
            .any(|s| s.name == chr.name && s.length == chr.length && s.md5.as_deref() == Some(chr.md5.as_str()))
        {
            return Err(mismatch());
        }
        chromosomes.push(chr.clone());
    }
    // Inspect actual index readability even when no chip positions overlap.
    // Only issue a read query after CRAM reference and UR checks have passed.
    let query = tools
        .sam()
        .args(["view", "-c", "-T"])
        .arg(&source.fasta)
        .arg("-X")
        .arg(&input)
        .arg(&source.index)
        .arg(format!("{}:1-1", first.name));
    let count = capture(app, query).await?;
    if std::str::from_utf8(&count)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .is_none()
    {
        return Err(AppError::new(ErrorCode::IndexRequired));
    }
    source.recheck(app, id, reference_id).await?;
    if stamps != [ToolStamp::read(&tools.samtools)?, ToolStamp::read(&bcf)?] {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    Ok(Source {
        path: input,
        index: source.index,
        fasta: source.fasta,
        bcf,
        cache: app.cfg.ref_cache_dir(),
        format: file.format.as_str(),
        chromosomes,
        rows: source.dict,
        rgs,
        header: source.header,
        snapshot,
        tools: stamps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_groups_must_be_unambiguous_and_single_sample() {
        let raw = concat!(
            "@HD\tVN:1.6\tSO:coordinate\n",
            "@SQ\tSN:chr1\tLN:200\tM5:0123456789abcdef0123456789abcdef\n",
            "@RG\tID:lane:1\tSM:sample\n",
            "@RG\tID:lane:2\tSM:sample\n"
        );
        let check = |s: &str| check_header(s, &SamHeader::parse(s), false, Path::new("unused"));
        assert_eq!(check(raw).unwrap(), ["lane:1", "lane:2"]);
        for bad in [
            raw.replace("coordinate", "unsorted"),
            raw.replace("coordinate", "coordinate\tSO:queryname"),
            raw.replace("SM:sample", "SM:sample\tSM:other"),
            raw.replace("lane:2\tSM:sample", "lane:2\tSM:other"),
            raw.replace("lane:2\tSM:sample", "lane:2"),
            raw.replace("SM:sample", "SM:."),
            raw.replace("lane:2", "lane:1"),
            raw.replace("lane:2", "lane:2 other"),
            raw.replace("lane:2", "?"),
            raw.replace("lane:2", "*"),
            raw.replace("M5:", "XX:"),
            raw.replace("M5:", "M5:invalid\tM5:"),
            raw.lines().take(2).collect::<Vec<_>>().join("\n"),
        ] {
            assert!(check(&bad).is_err());
        }
    }

    #[test]
    fn cram_uris_can_only_repeat_the_selected_reference() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("chosen.fa");
        let check = |uri: &str| {
            let raw = format!(
                "@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:1\tLN:200\tM5:0123456789abcdef0123456789abcdef\tUR:{uri}\n@RG\tID:rg\tSM:s"
            );
            check_header(&raw, &SamHeader::parse(&raw), true, &selected)
        };
        assert!(check(selected.to_str().unwrap()).is_ok());
        for uri in [
            "file:///other.fa",
            "https://example.invalid/ref.fa",
            "//host/share/ref.fa",
            "chosen.fa",
            "chosen.fa##idx##other",
            root.path().join("other.fa").to_str().unwrap(),
        ] {
            assert_eq!(check(uri).unwrap_err().code, ErrorCode::PathForbidden);
        }
    }

    #[test]
    fn stale_sibling_cannot_silently_redirect_the_index_query() {
        let root = tempfile::tempdir().unwrap();
        let bam = root.path().join("demo.bam");
        let selected = root.path().join("demo.bam.bai");
        std::fs::write(&selected, b"synthetic").unwrap();
        assert!(unambiguous_index(&bam, &selected, FileFormat::Bam).is_ok());
        std::fs::write(root.path().join("demo.csi"), b"synthetic").unwrap();
        assert!(unambiguous_index(&bam, &selected, FileFormat::Bam).is_err());
    }
}
