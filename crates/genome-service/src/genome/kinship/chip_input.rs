// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded reader for forward-strand consumer genotype tables. A position
//! and an rsID say nothing about whether a call was measured or imputed.
use genome_core::{dictionary::primary_length, AppError, AppResult, ErrorCode};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::{BufRead, Read},
};
use tokio_util::sync::CancellationToken;

const MAX_ROWS: u64 = 1_500_000;
const MAX_LINE: u64 = 8192;
const MAX_HEADER: usize = 65536;

pub(super) struct Chip {
    pub(super) calls: HashMap<(u8, u64), [u8; 2]>,
    pub(super) summary: Summary,
}

#[derive(Default, Serialize)]
pub(super) struct Summary {
    pub(super) format: String,
    pub(super) assembly: String,
    pub(super) assembly_in_header: bool,
    pub(super) source: String,
    pub(super) records: u64,
    pub(super) eligible: u64,
    pub(super) missing: u64,
    pub(super) unsupported: u64,
    pub(super) imputed: u64,
    pub(super) unconfirmed: u64,
    pub(super) duplicates: u64,
}

fn invalid() -> AppError {
    AppError::invalid(
        "请核对芯片导出文件。需要 UTF-8 制表符文本、单个表头和有效坐标。",
        "Check the chip export. Use a UTF-8 tab-separated table with one header and valid positions.",
    )
}

fn size_limit() -> AppError {
    AppError::invalid(
        "文件超出芯片导入范围（最多 150 万行）。请选择原始芯片分型，不要拆分扩展数据。",
        "Chip import accepts up to 1.5 million records. Use the original chip calls. Do not split expanded data.",
    )
}

fn build_conflict() -> AppError {
    AppError::invalid(
        "坐标、文件头和所选参考版本不一致或无法识别，请确认原始导出版本。",
        "Coordinates or header conflict with the selected assembly. Verify the original export build.",
    )
}

#[derive(Clone, Copy)]
enum Labels {
    None,
    Source,
    IsImputed,
}

struct Layout {
    separate: bool,
    labels: Labels,
}

impl Layout {
    fn from_header(line: &str, format: &str) -> AppResult<Option<Self>> {
        let lower = line.to_ascii_lowercase();
        let fields: Vec<_> = lower.split_whitespace().take(7).collect();
        let ["rsid", "chromosome" | "chr" | "chrom", "position" | "pos", tail @ ..] = fields.as_slice() else {
            return Ok(None);
        };
        let separate = format == "ancestry";
        let extra = match tail {
            ["genotype", rest @ ..] if !separate => rest,
            ["allele1", "allele2", rest @ ..] if separate => rest,
            _ => return Err(invalid()),
        };
        let labels = match extra {
            [] => Labels::None,
            ["source"] => Labels::Source,
            ["is_imputed" | "imputed"] => Labels::IsImputed,
            _ => return Err(invalid()),
        };
        Ok(Some(Self { separate, labels }))
    }

    fn metadata(&self, header: &str, measured: bool, summary: &mut Summary) -> AppResult<()> {
        // Metadata can wrap onto the next comment line. Never echo comments,
        // paths or sample names in validation errors or summaries.
        let lower = header.to_ascii_lowercase();
        let words = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty());
        let mut previous = "";
        for word in words {
            if matches!(previous, "assembly" | "build" | "reference")
                && matches!(
                    word,
                    "unknown" | "mixed" | "unspecified" | "unavailable" | "undetermined"
                )
            {
                return Err(build_conflict());
            }
            let build = word
                .strip_prefix("grch")
                .or_else(|| word.strip_prefix("hg"))
                .or_else(|| word.strip_prefix("build"))
                .filter(|s| s.starts_with(|c: char| c.is_ascii_digit()))
                .or_else(|| {
                    (matches!(previous, "grch" | "hg" | "build" | "ncbi" | "assembly")
                        && word.starts_with(|c: char| c.is_ascii_digit()))
                    .then_some(word)
                });
            if let Some(build) = build {
                let found = match build {
                    "19" if word == "hg19" || previous == "hg" => "GRCh37",
                    "37" if word != "hg37" && previous != "hg" => "GRCh37",
                    "38" => "GRCh38",
                    _ => return Err(build_conflict()),
                };
                if found != summary.assembly {
                    return Err(build_conflict());
                }
                summary.assembly_in_header = true;
            }
            previous = word;
        }
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        // An absent annotation needs the caller's forward-strand confirmation.
        // Do not let that confirmation override a conflicting/opaque annotation.
        let ambiguous = compact.match_indices("strand").any(|(i, word)| {
            let before = &compact[..i];
            let after = &compact[i + word.len()..];
            let forward = ["plus", "forward", "positive", "+", "(+)"];
            if let Some(flag) = after.strip_prefix([':', '=', '：']) {
                return !forward.iter().any(|token| flag.starts_with(token));
            }
            !forward
                .iter()
                .any(|token| before.ends_with(token) || after.starts_with(token))
        });
        if ambiguous
            || [
                "negative",
                "reverse",
                "minus",
                "(-)",
                "notplus",
                "notforward",
                "top/bot",
                "负链",
                "反链",
                "反向",
                "链方向未知",
                "非正链",
            ]
            .iter()
            .any(|s| compact.contains(s))
        {
            return Err(AppError::invalid(
                "文件头提示非正链或链方向不明确。请使用已确认的参考正链文件。",
                "The header indicates a non-forward or uncertain strand. Use confirmed reference-forward calls.",
            ));
        }
        if [
            "t2t",
            "chm13",
            "0-based",
            "zerobased",
            "zero-based",
            "0based",
            "版本未知",
            "版本不明",
        ]
        .iter()
        .any(|s| compact.contains(s))
        {
            return Err(build_conflict());
        }
        let mixed = [
            "imput",
            "inferre",
            "mixed",
            "extended",
            "expanded",
            "predicted",
            "推断",
            "推算",
            "估算",
            "扩展",
            "填充",
            "插补",
            "混合",
        ]
        .iter()
        .any(|s| compact.contains(s));
        summary.source = match self.labels {
            Labels::Source | Labels::IsImputed => "labeled",
            Labels::None if mixed => "mixed",
            Labels::None if measured => "declared",
            Labels::None => "unknown",
        }
        .into();
        Ok(())
    }
}

// Mark excluded sites with values outside ASCII A/C/G/T. Keep them in the
// same bounded map until EOF so a duplicate invalidates even an earlier call
// with different provenance or a no-call. No auxiliary per-site ID table.
const MISSING: [u8; 2] = [0, 1];
const UNSUPPORTED: [u8; 2] = [0, 2];
const IMPUTED: [u8; 2] = [0, 3];
const UNCONFIRMED: [u8; 2] = [0, 4];
const DUPLICATE: [u8; 2] = [0, 5];

fn call(a: &str, b: Option<&str>, labels: Labels, label: &str, declared: bool) -> [u8; 2] {
    let missing = |field: &str| {
        matches!(
            field,
            "" | "-" | "--" | "0" | "00" | "." | ".." | "./." | ".|." | "?" | "??"
        ) || ["N", "NN", "NC", "NA", "nocall", "no call"]
            .iter()
            .any(|s| field.eq_ignore_ascii_case(s))
    };
    if missing(a) || b.is_some_and(missing) {
        return MISSING;
    }
    let (x, y) = match (a.as_bytes(), b.map(str::as_bytes)) {
        ([x, y], None) | ([x], Some([y])) => (x.to_ascii_uppercase(), y.to_ascii_uppercase()),
        _ => return UNSUPPORTED,
    };
    if !b"ACGT".contains(&x) || !b"ACGT".contains(&y) {
        return UNSUPPORTED;
    }
    match labels {
        Labels::None if !declared => return UNCONFIRMED,
        Labels::None => {}
        Labels::Source => match label.to_ascii_lowercase().as_str() {
            "direct" | "measured" | "genotyped" | "typed" | "observed" | "assayed" | "实测" => {}
            "imputed" | "inferred" | "推算" | "推断" | "填充" | "插补" => return IMPUTED,
            _ => return UNCONFIRMED,
        },
        Labels::IsImputed => match label.to_ascii_lowercase().as_str() {
            "0" | "false" | "no" => {}
            "1" | "true" | "yes" => return IMPUTED,
            _ => return UNCONFIRMED,
        },
    }
    [x.min(y), x.max(y)]
}

impl Chip {
    fn record(&mut self, layout: &Layout, lengths: &[u64; 22], line: &str) -> AppResult<()> {
        let summary = &mut self.summary;
        summary.records += 1;
        if summary.records > MAX_ROWS {
            return Err(size_limit());
        }
        let mut fields = line.split('\t').map(str::trim);
        let mut next = || fields.next().ok_or_else(invalid);
        let id = next()?;
        let chr = next()?;
        let pos = next()?;
        let a = next()?;
        let b = if layout.separate { Some(next()?) } else { None };
        let label = if matches!(layout.labels, Labels::None) {
            ""
        } else {
            next()?
        };
        if fields.next().is_some() || id.is_empty() || chr.is_empty() {
            return Err(invalid());
        }
        let name = if chr.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("chr")) {
            &chr[3..]
        } else {
            chr
        };
        let Some(number) = name
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=22).contains(n) && !name.starts_with(['0', '+']))
        else {
            if !matches!(
                name.to_ascii_uppercase().as_str(),
                "X" | "Y" | "M" | "MT" | "XY" | "PAR" | "23" | "24" | "25" | "26" | "0"
            ) {
                return Err(invalid());
            }
            summary.unsupported += 1;
            return Ok(());
        };
        if !pos.bytes().all(|c| c.is_ascii_digit()) {
            return Err(invalid());
        }
        let pos = pos.parse::<u64>().map_err(|_| invalid())?;
        if !(1..=lengths[number as usize - 1]).contains(&pos) {
            return Err(build_conflict());
        }
        let key = (number, pos);
        let value = call(a, b, layout.labels, label, summary.source == "declared");
        self.calls
            .entry(key)
            .and_modify(|previous| {
                summary.duplicates += if *previous == DUPLICATE { 1 } else { 2 };
                *previous = DUPLICATE;
            })
            .or_insert(value);
        Ok(())
    }

    fn finish(&mut self) {
        let s = &mut self.summary;
        self.calls.retain(|_, v| {
            match *v {
                DUPLICATE => {}
                MISSING => s.missing += 1,
                UNSUPPORTED => s.unsupported += 1,
                IMPUTED => s.imputed += 1,
                UNCONFIRMED => s.unconfirmed += 1,
                _ => return true,
            }
            false
        });
        s.eligible = self.calls.len() as u64;
    }
}

pub(super) fn parse(
    mut reader: impl BufRead,
    format: &str,
    assembly: &str,
    measured: bool,
    cancel: &CancellationToken,
) -> AppResult<Chip> {
    if !matches!(format, "wegene" | "23andme" | "ancestry") {
        return Err(invalid());
    }
    let mut lengths = [0; 22];
    for (i, length) in lengths.iter_mut().enumerate() {
        #[cfg(test)]
        if assembly == "sandbox" {
            *length = 1_000_000;
            continue;
        }
        *length = primary_length(assembly, &(i + 1).to_string()).ok_or_else(build_conflict)?;
    }
    let mut chip = Chip {
        calls: HashMap::new(),
        summary: Summary {
            format: format.into(),
            assembly: assembly.into(),
            ..Default::default()
        },
    };
    let mut comments = String::new();
    let mut layout = None;
    let mut line = String::new();
    let mut first = true;
    loop {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::JobInterrupted));
        }
        line.clear();
        let size = reader
            .by_ref()
            .take(MAX_LINE + 1)
            .read_line(&mut line)
            .map_err(|_| invalid())?;
        if size == 0 {
            break;
        }
        if size as u64 > MAX_LINE || line.contains('\0') {
            return Err(invalid());
        }
        let text = line.trim_end_matches(['\r', '\n']);
        let text = if first {
            text.trim_start_matches('\u{feff}')
        } else {
            text
        };
        first = false;
        if text.is_empty() {
            continue;
        }
        if let Some(table) = &layout {
            // Reject multiple tables and late metadata instead of discarding a
            // conflicting assembly, strand or source declaration.
            if text.trim_start().starts_with('#') {
                return Err(invalid());
            }
            chip.record(table, &lengths, text)?;
            continue;
        }
        let comment = text.trim_start().strip_prefix('#');
        let header = comment.unwrap_or(text).trim();
        if let Some(table) = Layout::from_header(header, format)? {
            table.metadata(&comments, measured, &mut chip.summary)?;
            layout = Some(table);
        } else if comment.is_some() && comments.len() + size <= MAX_HEADER {
            comments.push_str(header);
            comments.push(' ');
        } else {
            return Err(invalid());
        }
    }
    if chip.summary.records == 0 {
        return Err(invalid());
    }
    chip.finish();
    Ok(chip)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "# rsid\tchromosome\tposition\tgenotype";

    fn read(text: &str, format: &str, assembly: &str, measured: bool) -> AppResult<Chip> {
        let input = std::io::BufReader::with_capacity(3, text.as_bytes());
        let chip = parse(input, format, assembly, measured, &CancellationToken::new())?;
        let s = &chip.summary;
        assert_eq!(
            s.records,
            s.missing + s.unsupported + s.duplicates + s.eligible + s.imputed + s.unconfirmed
        );
        assert_eq!(s.eligible, chip.calls.len() as u64);
        Ok(chip)
    }

    #[test]
    fn wegene_table_only_returns_canonical_autosomal_diploid_calls() {
        let text = concat!(
            "\u{feff}# WeGene synthetic internal quality control\r\n",
            "# human assembly build 37, GRCh37; plus\r\n# strand\r\n",
            "# RSID\tchromosome\tposition\tgenotype\r\n",
            "ws-private\tchr1\t12\tca\r\n",
            "rs2\t22\t3\tTT\r\n",
            "rs3\t1\t17\t--\r\n",
            "rs4\t1\t18\tID\r\n",
            "rs5\t1\t19\tA\r\n",
            "rs6\tMT\t20\tTT\r\n",
            "rs7\tX\t20\tAA\r\n",
            "rs8\tY\t20\tA\r\n",
            "rs9\t2\t20\t0"
        );
        let chip = read(text, "wegene", "GRCh37", true).unwrap();
        assert_eq!(chip.calls, HashMap::from([((1, 12), *b"AC"), ((22, 3), *b"TT")]));
        let s = chip.summary;
        assert!(s.assembly_in_header);
        assert_eq!(s.source, "declared");
        assert_eq!((s.records, s.missing, s.unsupported), (9, 2, 5));
        assert!(!serde_json::to_string(&s).unwrap().contains("private"));
    }

    #[test]
    fn an_explicit_declaration_cannot_override_mixed_data_or_unknown_row_provenance() {
        let plain = format!("{HEADER}\nrs1\t1\t1\tAC");
        let unconfirmed = read(&plain, "wegene", "GRCh38", false).unwrap();
        assert_eq!(unconfirmed.summary.source, "unknown");
        assert!(!unconfirmed.summary.assembly_in_header);
        assert_eq!(unconfirmed.summary.unconfirmed, 1);
        assert!(unconfirmed.calls.is_empty());
        for label in ["WeGene 扩展数据", "mixed", "imputed calls", "imputation", "按群体填充"] {
            let mixed = read(&format!("# {label}\n{plain}"), "wegene", "GRCh38", true).unwrap();
            assert_eq!(mixed.summary.source, "mixed");
            assert_eq!(mixed.summary.unconfirmed, 1);
            assert!(mixed.calls.is_empty());
        }
        let text = format!("# WeGene mixed\n{HEADER}\tsource\na\t1\t1\tTT\timputed\nb\t1\t2\tGG\ttyped\nc\t1\t3\tAG\tunsure\nd\t1\t4\tAA\t实测\ne\t1\t5\tCG\t");
        for confirmed in [false, true] {
            let chip = read(&text, "wegene", "GRCh38", confirmed).unwrap();
            assert_eq!(chip.summary.source, "labeled");
            assert_eq!((chip.summary.imputed, chip.summary.unconfirmed), (1, 2));
            assert_eq!(chip.calls, HashMap::from([((1, 2), *b"GG"), ((1, 4), *b"AA")]));
        }
    }

    #[test]
    fn support_forward_23andme_and_separate_ancestry_columns() {
        let txt = format!("# 23andMe forward (+) strand; build 37\n{HEADER}\ni1\tchr12\t2\tTG");
        let chip = read(&txt, "23andme", "GRCh37", true).unwrap();
        assert_eq!(chip.calls[&(12, 2)], *b"GT");
        assert!(read(&txt, "ancestry", "GRCh37", true).is_err());
        let txt = "# AncestryDNA build 37.1\nrsid\tchromosome\tposition\tallele1\tallele2\na\t1\t2\tA\tG\nb\t2\t3\t0\t0\nc\t23\t4\tT\tT";
        let chip = read(txt, "ancestry", "GRCh37", true).unwrap();
        assert!(chip.summary.assembly_in_header);
        assert_eq!(chip.calls[&(1, 2)], *b"AG");
        assert_eq!((chip.summary.missing, chip.summary.unsupported), (1, 1));
        assert!(read(txt, "wegene", "GRCh37", true).is_err());
    }

    #[test]
    fn duplicate_coordinates_exclude_all_rows_before_filtering() {
        let txt = format!("{HEADER}\tis_imputed\na\t1\t3\tAC\t0\nb\t2\t3\tCC\t1\nc\tchr1\t3\tAA\t1\nd\t1\t3\t--\t0\ne\t3\t4\tGA\tfalse\nf\t3\t5\tAG\t2");
        let chip = read(&txt, "wegene", "GRCh37", true).unwrap();
        assert_eq!(chip.calls, HashMap::from([((3, 4), *b"AG")]));
        assert_eq!(
            (chip.summary.duplicates, chip.summary.imputed, chip.summary.unconfirmed),
            (3, 1, 1)
        );
    }

    #[test]
    fn rejects_conflicting_coordinates_strands_and_noncanonical_dimensions() {
        for meta in [
            "hg38",
            "build 36",
            "build unknown",
            "GRCh37 GRCh38",
            "human assembly build 38",
            "CHM13",
            "reverse strand",
            "strand: -",
            "negative strand",
            "strand unknown",
            "strand TOP",
            "strand: +\n# strand: BOT",
            "strand: +\n# strand: −",
            "负链",
            "0-based",
        ] {
            let txt = format!("# {meta}\n{HEADER}\na\t1\t1\tAA");
            assert!(read(&txt, "wegene", "GRCh37", true).is_err(), "{meta}");
        }
        for bad in [
            "a\t1\t0\tAA",
            "a\t1\t249250622\tAA",
            "a\t1\t55\tTT\textra",
            "a\t1\t55",
            "a\t1\t3\tGA\n# assembly hg38",
            "#rsid\tchr\tpos\tgenotype",
            "a\t1\t55\tA\0G",
        ] {
            let txt = format!("{HEADER}\n{bad}");
            assert!(read(&txt, "wegene", "GRCh37", true).is_err());
        }
        for bad in [
            "",
            HEADER,
            "a\t1\t1\tAG",
            "# rsid chromosome position genotype quality\na\t1\t1\tAG\t0.9",
        ] {
            assert!(read(bad, "wegene", "GRCh37", true).is_err());
        }
        let txt = format!("# hg19\n{HEADER}\na\t1\t1\tAG");
        assert!(read(&txt, "wegene", "GRCh37", true).unwrap().summary.assembly_in_header);
        assert!(read(&txt, "other", "GRCh37", true).is_err());
        assert!(read(&txt, "wegene", "unknown", true).is_err());
    }

    #[test]
    fn interrupted_input_never_publishes_partial_results_or_private_messages() {
        struct Truncated;
        impl Read for Truncated {
            fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("sensitive filename"))
            }
        }
        let prefix = format!("# strand=+\n{HEADER}\nrs1\t1\t1\tAT\n");
        let broken = std::io::BufReader::new(prefix.as_bytes().chain(Truncated));
        let err = parse(broken, "wegene", "GRCh37", true, &CancellationToken::new())
            .err()
            .unwrap();
        assert!(!format!("{err:?}").contains("sensitive"));
    }

    #[test]
    fn bounded_reads_cancel_and_never_echo_file_content() {
        let txt = format!("# secret\n{HEADER}\n{}", "secret".repeat(2000));
        let err = read(&txt, "wegene", "GRCh38", true).err().unwrap();
        assert!(!format!("{err:?}").contains("secret"));
        assert!(parse(&b"\xff\xff"[..], "wegene", "GRCh38", true, &CancellationToken::new()).is_err());
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert_eq!(
            parse(&b""[..], "wegene", "GRCh38", true, &cancel).err().unwrap().code,
            ErrorCode::JobInterrupted
        );
        let mut chip = Chip {
            calls: HashMap::new(),
            summary: Summary {
                records: MAX_ROWS,
                ..Default::default()
            },
        };
        let layout = Layout::from_header("rsid chr pos genotype", "wegene").unwrap().unwrap();
        assert!(chip.record(&layout, &[100; 22], "rs1\t1\t1\tCT").is_err());
        assert!(chip.calls.is_empty());
    }
}
