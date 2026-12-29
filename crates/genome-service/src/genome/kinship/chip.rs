// SPDX-License-Identifier: AGPL-3.0-only
//! Import in memory only. No database rows or permanent sample handles.
use super::{
    chip_input::{self, Chip},
    chip_wgs, *,
};
use flate2::read::MultiGzDecoder;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader as Input, Read, Seek, SeekFrom},
    sync::{Arc, OnceLock},
};
use tokio_util::sync::CancellationToken;
#[cfg(test)]
mod tests;
const LIMIT: u64 = 160 * 1024 * 1024;
static PARSE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
mod progress;
pub(crate) use progress::Registry;
pub(super) use progress::Run;
pub use progress::{control, Control};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InputFile {
    path: PathBuf,
    format: String,
    assembly: String,
    measured: bool,
    forward: bool,
    #[serde(default, skip_serializing)]
    token: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    chip: InputFile,
    consent: bool,
    minor: Minor,
    research_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    run_id: Option<String>,
    #[serde(default)]
    checkpoint: bool,
    #[serde(default)]
    allow_unfiltered: bool,
    left: InputFile,
    right: Option<InputFile>,
    vcf_id: Option<String>,
    alignment_id: Option<String>,
    reference_id: Option<String>,
    consent_left: bool,
    consent_right: bool,
    distinct: bool,
    minor: Minor,
    research_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Markers {
    chip: InputFile,
    consent: bool,
    minor: Minor,
    research_only: bool,
    show_genotypes: bool,
}
fn authorize(consent: bool, minor: Minor, research: bool) -> AppResult<()> {
    if !consent || !research || matches!(minor, Minor::Unauthorized) {
        return Err(AppError::new(ErrorCode::Forbidden));
    }
    Ok(())
}
fn changed() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "芯片文件或预检选项已变化，请重新预检。",
        "The file or options changed. Run the preview again.",
    )
}
fn bad_export() -> AppError {
    AppError::invalid("请选择单个原始 TXT 或 TSV 文件，可用 gzip 或仅含该文件的普通 ZIP，解压前后均不超过 160 MiB。",
        "Choose one raw TXT or TSV file, optionally gzipped or in a single-file ZIP. Limit 160 MiB before and after decompression.")
}
fn interrupted() -> AppError {
    AppError::new(ErrorCode::JobInterrupted)
}

fn check_file(app: &App, path: &Path) -> AppResult<FileStamp> {
    local_hts_path(path)?;
    #[cfg(windows)]
    if path.to_string_lossy().get(2..).is_some_and(|s| s.contains(':')) {
        return Err(AppError::new(ErrorCode::PathForbidden));
    }
    let stamp = FileStamp::read(app, path)?;
    if stamp.size > LIMIT {
        return Err(bad_export());
    }
    Ok(stamp)
}
fn open_chip(path: &Path) -> AppResult<File> {
    let mut opts = File::options();
    opts.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1).custom_flags(0x0020_0000);
    }
    let file = opts.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(bad_export());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
    }
    Ok(file)
}

struct Loaded {
    chip: Chip,
    stamp: FileStamp,
    token: String,
    digest: [u8; 32],
}
impl Loaded {
    fn recheck(&self, app: &App) -> AppResult<()> {
        if check_file(app, &self.stamp.path)? != self.stamp {
            return Err(changed());
        }
        Ok(())
    }
}
struct Meter<R> {
    reader: R,
    hash: Sha256,
    count: u64,
}
impl<R: Read> Read for Meter<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let max = buf.len().min((LIMIT + 1 - self.count) as usize);
        let n = self.reader.read(&mut buf[..max])?;
        self.count += n as u64;
        if self.count > LIMIT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

fn decode(file: File, stamp: &FileStamp, req: &InputFile, cancel: &CancellationToken) -> AppResult<(Chip, [u8; 32])> {
    fn text(name: &str) -> bool {
        name.ends_with(".txt") || name.ends_with(".tsv")
    }
    let parse = |reader: &mut dyn Read, expected: Option<u64>| {
        let mut meter = Meter {
            reader,
            hash: Sha256::new(),
            count: 0,
        };
        let mut input = Input::with_capacity(64 * 1024, &mut meter);
        let chip = chip_input::parse(&mut input, &req.format, &req.assembly, req.measured, cancel)?;
        // Force end-of-stream, including gzip trailers and ZIP CRC verification.
        if input.read(&mut [0]).map_err(|_| bad_export())? != 0
            || expected.is_some_and(|n| n != meter.count)
            || meter.count == 0
        {
            return Err(bad_export());
        }
        Ok((chip, <[u8; 32]>::from(meter.hash.finalize())))
    };
    let name = stamp
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(bad_export)?
        .to_ascii_lowercase();
    let mut reader = Input::new(file);
    if text(&name) {
        return parse(&mut reader, Some(stamp.size));
    }
    if name.strip_suffix(".gz").is_some_and(text) {
        return parse(&mut MultiGzDecoder::new(reader), None);
    }
    if !name.ends_with(".zip") || stamp.size < 22 {
        return Err(bad_export());
    }
    // Bound the central directory before the ZIP library allocates its entry table.
    // Only classic single-volume ZIPs without archive comments are supported.
    reader.seek(SeekFrom::End(-22))?;
    let mut end = [0u8; 22];
    reader.read_exact(&mut end)?;
    let cd_size = u32::from_le_bytes(end[12..16].try_into().unwrap()) as u64;
    let cd_at = u32::from_le_bytes(end[16..20].try_into().unwrap()) as u64;
    if &end[..12] != b"PK\x05\x06\0\0\0\0\x01\0\x01\0"
        || end[20..] != [0, 0]
        || !(46..=65536).contains(&cd_size)
        || cd_at + cd_size + 22 != stamp.size
    {
        return Err(bad_export());
    }
    reader.rewind()?;
    let mut archive = zip::ZipArchive::new(reader).map_err(|_| bad_export())?;
    if archive.len() != 1 || archive.offset() != 0 {
        return Err(bad_export());
    }
    archive.validate_header_consistency().map_err(|_| bad_export())?;
    let mut member = archive.by_index(0).map_err(|_| bad_export())?;
    let size = member.size();
    let member_name = member.name().map_err(|_| bad_export())?;
    if !member.is_file()
        || member.is_symlink()
        || member.encrypted()
        || size > LIMIT
        || !text(&member_name.to_ascii_lowercase())
        || member.enclosed_name().is_none()
        || member_name.contains(['\\', ':', '/', '\0'])
        || member_name.chars().any(char::is_control)
        || !matches!(
            member.compression(),
            zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
        )
    {
        return Err(bad_export());
    }
    parse(&mut member, Some(size))
}

async fn load(app: &Arc<App>, req: InputFile, preview: bool) -> AppResult<Loaded> {
    if !req.forward
        || !matches!(req.format.as_str(), "wegene" | "23andme" | "ancestry")
        || !(matches!(req.assembly.as_str(), "GRCh37" | "GRCh38") || cfg!(test) && req.assembly == "sandbox")
    {
        return Err(AppError::invalid(
            "请确认文件格式、参考版本和正链方向。",
            "Confirm the file format, assembly and forward strand.",
        ));
    }
    if !preview && req.token.as_ref().is_none_or(|s| s.len() != 64) {
        return Err(changed());
    }
    let permit = PARSE.acquire().await.map_err(|_| interrupted())?;
    let cancel = app.shutdown.child_token();
    let _guard = cancel.clone().drop_guard();
    let owner = app.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let stamp = check_file(&owner, &req.path)?;
        let file = open_chip(&stamp.path)?;
        if stamp != check_file(&owner, &req.path)? {
            return Err(changed());
        }
        let (chip, digest) = decode(file, &stamp, &req, &cancel)?;
        // Bind preview acknowledgement to the exact file bytes and options.
        // No portable genotype fingerprint or saved import is returned.
        static NONCE: OnceLock<uuid::Uuid> = OnceLock::new();
        let mut hash = Sha256::new();
        hash.update(NONCE.get_or_init(uuid::Uuid::new_v4).as_bytes());
        hash.update(serde_json::to_vec(&req)?);
        hash.update(digest);
        let token = hex::encode(hash.finalize());
        if !preview {
            if req.token.as_ref() != Some(&token) {
                return Err(changed());
            }
            if !matches!(chip.summary.source.as_str(), "declared" | "labeled") || chip.calls.is_empty() {
                return Err(AppError::invalid(
                    "无可确认的实测分型。请核实来源，不要使用推算或混合数据。",
                    "No confirmed direct calls. Check provenance and exclude imputed or inseparable mixed data.",
                ));
            }
        }
        let result = Loaded {
            chip,
            stamp,
            token,
            digest,
        };
        result.recheck(&owner)?;
        Ok(result)
    })
    .await
    .map_err(|_| interrupted())?
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Row {
    chrom: u8,
    comparable: u64,
    ibs0: u64,
    ibs1: u64,
    ibs2: u64,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Report {
    pub(super) comparable: u64,
    ibs0: u64,
    ibs1: u64,
    ibs2: u64,
    pub(super) incompatible: u64,
    pub(super) wgs: Option<Stats>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub(super) filter: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) alignment: Option<chip_alignment::Summary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) coverage: Vec<chip_alignment::Coverage>,
    #[serde(skip)]
    pub(super) resumed: usize,
    #[serde(skip)]
    pub(super) by_chr: BTreeMap<u8, Row>,
}
impl Report {
    pub(super) fn record(&mut self, chr: u8, mut a: [u8; 2], mut b: [u8; 2]) {
        a.sort_unstable();
        b.sort_unstable();
        let row = self.by_chr.entry(chr).or_insert_with(|| Row {
            chrom: chr,
            ..Default::default()
        });
        row.comparable += 1;
        self.comparable += 1;
        if a == b {
            self.ibs2 += 1;
            row.ibs2 += 1;
        } else if a.iter().any(|x| b.contains(x)) {
            self.ibs1 += 1;
            row.ibs1 += 1;
        } else {
            self.ibs0 += 1;
            row.ibs0 += 1;
        }
    }
    fn output(&self, left: &Chip, right: Option<&Chip>) -> Value {
        let mut result = json!(self);
        if self.alignment.is_some() {
            result["resumed"] = json!(self.resumed);
        } else if let Some(wgs) = &self.wgs {
            result["wgs_calls"] = wgs.calls();
        }
        result["left"] = json!(left.summary);
        result["right"] = json!(right.map(|c| &c.summary));
        result["assembly"] = json!(left.summary.assembly);
        result["represented"] = json!(self.by_chr.len());
        result["per_chromosome"] = json!(self.by_chr.values().collect::<Vec<_>>());
        result
    }
}

async fn compare_chips(a: &Chip, b: &Chip) -> AppResult<Report> {
    let mut report = Report::default();
    for (i, (&(chr, pos), &left)) in a.calls.iter().enumerate() {
        if i % 8192 == 0 {
            tokio::task::yield_now().await;
        }
        if let Some(&right) = b.calls.get(&(chr, pos)) {
            let mut alleles = [left[0], left[1], right[0], right[1]];
            alleles.sort_unstable();
            if alleles.windows(2).filter(|w| w[0] != w[1]).count() > 1 {
                report.incompatible += 1;
                continue;
            }
            report.record(chr, left, right);
        }
    }
    Ok(report)
}

async fn bounded(
    app: &App,
    seconds: u64,
    work: impl std::future::Future<Output = AppResult<Value>>,
) -> AppResult<Value> {
    let _slot = tokio::time::timeout(Duration::from_secs(10), app.chip_runs.slot.acquire())
        .await
        .map_err(|_| AppError::new(ErrorCode::Conflict))?
        .map_err(|_| interrupted())?;
    tokio::select! {
        _=app.shutdown.cancelled()=>Err(interrupted()),
        result=tokio::time::timeout(Duration::from_secs(seconds),work)=>result.map_err(|_|interrupted())?,
    }
}

pub async fn preview(app: &Arc<App>, req: Preview) -> AppResult<Value> {
    authorize(req.consent, req.minor, req.research_only)?;
    bounded(app, 600, async {
        let data = load(app, req.chip, true).await?;
        let mut summary = json!(data.chip.summary);
        summary["token"] = json!(data.token);
        Ok(summary)
    })
    .await
}

pub async fn compare(app: &Arc<App>, req: Pair) -> AppResult<Value> {
    authorize(
        req.consent_left && req.consent_right && req.distinct,
        req.minor,
        req.research_only,
    )?;
    if (req.alignment_id.is_none() && (req.run_id.is_some() || req.checkpoint))
        || (req.allow_unfiltered && req.vcf_id.is_none())
    {
        return Err(invalid());
    }
    if let Some(id) = req.alignment_id {
        let reference = req.reference_id.filter(|s| !s.is_empty()).ok_or_else(invalid)?;
        if req.right.is_some() || req.vcf_id.is_some() || id.is_empty() {
            return Err(invalid());
        }
        return bounded(app, 7200, async {
            let run = Run::new(&app.chip_runs, req.run_id, req.checkpoint)?;
            run.execute(async {
                let config = serde_json::to_vec(&req.left)?;
                let left = load(app, req.left, false).await?;
                let report =
                    chip_alignment::scan(app, &id, &reference, &left.chip, &run, (&config, &left.digest)).await?;
                left.recheck(app)?;
                run.finish()?;
                Ok(report.output(&left.chip, None))
            })
            .await
        })
        .await;
    }
    let timeout = 600;
    bounded(app, timeout, async {
        let (left, right, report) = match (req.right, req.vcf_id, req.reference_id) {
            (Some(other), None, None) => {
                if req.left.assembly != other.assembly {
                    return Err(mismatch());
                }
                let left = load(app, req.left, false).await?;
                let right = load(app, other, false).await?;
                if left.digest == right.digest || same_file::is_same_file(&left.stamp.path, &right.stamp.path)? {
                    return Err(duplicate());
                }
                let report = compare_chips(&left.chip, &right.chip).await?;
                (left, Some(right), report)
            }
            (None, Some(id), Some(reference)) if !id.is_empty() && !reference.is_empty() => {
                let left = load(app, req.left, false).await?;
                let report = chip_wgs::scan_wgs(app, &id, &reference, &left.chip, req.allow_unfiltered).await?;
                (left, None, report)
            }
            _ => {
                return Err(AppError::invalid(
                    "请选择一份芯片与一份 WGS 文件，或两份芯片。",
                    "Select a chip plus a WGS file, or two chips.",
                ))
            }
        };
        left.recheck(app)?;
        if let Some(data) = right.as_ref() {
            data.recheck(app)?;
        }
        Ok(report.output(&left.chip, right.as_ref().map(|d| &d.chip)))
    })
    .await
}

pub async fn markers(app: &Arc<App>, req: Markers) -> AppResult<Value> {
    authorize(req.consent && req.show_genotypes, req.minor, req.research_only)?;
    bounded(app, 600, async {
        let data = load(app, req.chip, false).await?;
        Ok(crate::genome::traits::chip_markers(
            &data.chip.summary.assembly,
            &data.chip.calls,
        ))
    })
    .await
}
