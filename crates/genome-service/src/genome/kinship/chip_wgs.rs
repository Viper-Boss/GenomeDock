// SPDX-License-Identifier: AGPL-3.0-only
//! Authorized, local WGS VCF × forward-strand array calls. Missing positions
//! in a variant-only VCF are never treated as homozygous reference.
use super::{chip::Report, chip_input::Chip, *};
use md5::{Digest, Md5};
use std::io::SeekFrom;
use tokio::{fs::File, io::AsyncSeekExt};

// Preserve the original FASTA names for .fai access. The VCF may use another
// spelling of the same primary autosome, but only after length and M5 checks.
fn vcf_dictionary(header: &[u8], chromosomes: &[&ContigDigest]) -> AppResult<Vec<ContigDigest>> {
    let mut names = BTreeMap::new();
    for line in std::str::from_utf8(header).map_err(|_| invalid())?.lines() {
        if let Some(fields) = line.strip_prefix("##contig=<") {
            // VcfHeader checks the first value of each key. Multiple
            // declarations in the same row must not hide conflicting M5s.
            let mut keys = HashSet::new();
            for field in fields.split(',') {
                if let Some((key, _)) = field.trim().split_once('=') {
                    let key = key.to_ascii_lowercase();
                    if matches!(key.as_str(), "id" | "length" | "m5" | "md5" | "assembly") && !keys.insert(key) {
                        return Err(mismatch());
                    }
                }
            }
            let id = crate::transform::field(fields, "ID").ok_or_else(mismatch)?;
            if let Some(n) = autosome(id) {
                if names.insert(n, id).is_some() {
                    return Err(mismatch());
                }
            }
        }
        // These signals explicitly indicate imputation. Their absence cannot
        // prove provenance, so the caller must also confirm direct sequencing.
        if line.starts_with("##") {
            let lower = line.to_ascii_lowercase();
            let imp_tag = ["##info=<", "##format=<"]
                .into_iter()
                .filter_map(|prefix| lower.strip_prefix(prefix))
                .any(|fields| crate::transform::field(fields, "ID") == Some("imp"));
            if lower.contains("imput") || imp_tag {
                return Err(AppError::invalid(
                    "检测到填充数据标记，请选用未经填充的实测 VCF。",
                    "Imputation metadata found. Use a directly measured, non-imputed VCF.",
                ));
            }
        }
    }
    let mut rows = Vec::with_capacity(chromosomes.len());
    for chr in chromosomes {
        let n = autosome(&chr.name).ok_or_else(mismatch)?;
        let name = names.remove(&n).ok_or_else(mismatch)?;
        rows.push(ContigDigest {
            name: name.to_owned(),
            ..(**chr).clone()
        });
    }
    if !names.is_empty() {
        return Err(mismatch());
    }
    sample(header, &rows.iter().collect::<Vec<_>>())?;
    Ok(rows)
}

// The import pipeline has already verified FAI layout. Treat offsets as
// hints only. No index can make us accept a sequence with a different M5.
pub(super) async fn offsets(fasta: &Path, rows: &[ContigDigest]) -> AppResult<BTreeMap<u8, u64>> {
    let index = File::open(format!("{}.fai", fasta.display()))
        .await
        .map_err(|_| mismatch())?;
    let mut reader = BufReader::new(index);
    let mut out = BTreeMap::new();
    let mut buf = String::new();
    for chr in rows {
        buf.clear();
        let n = (&mut reader)
            .take(1 << 17)
            .read_line(&mut buf)
            .await
            .map_err(|_| mismatch())?;
        if n == 0 || n >= 1 << 17 {
            return Err(mismatch());
        }
        let mut fields = buf.trim_end_matches(['\r', '\n']).split('\t');
        if fields.next() != Some(chr.name.as_str()) || fields.next().and_then(|v| v.parse().ok()) != Some(chr.length) {
            return Err(mismatch());
        }
        if let Some(number) = autosome(&chr.name) {
            let offset = fields.next().and_then(|v| v.parse().ok()).ok_or_else(mismatch)?;
            out.insert(number, offset);
        }
    }
    if !reader.fill_buf().await.map_err(|_| mismatch())?.is_empty() {
        return Err(mismatch());
    }
    Ok(out)
}

// One sequential read per participating chromosome. At most one bounded
// read is in flight on cancellation. Do not launch a subprocess per site
// or write a temporary file containing personal coordinates.
pub(super) async fn verify_ref(
    file: &mut File,
    offset: u64,
    chr: &ContigDigest,
    mut sites: &[(u64, u8)],
) -> AppResult<()> {
    file.seek(SeekFrom::Start(offset)).await.map_err(|_| mismatch())?;
    let mut block = vec![0_u8; 256 * 1024];
    let mut digest = Md5::new();
    let mut seen = 0;
    while seen < chr.length {
        let count = file.read(&mut block).await.map_err(|_| mismatch())?;
        if count == 0 {
            return Err(mismatch());
        }
        let mut len = 0;
        for i in 0..count {
            let c = block[i];
            if c == b'>' {
                return Err(mismatch());
            }
            if c.is_ascii_graphic() {
                block[len] = c.to_ascii_uppercase();
                len += 1;
                if seen + len as u64 == chr.length {
                    break;
                }
            }
        }
        digest.update(&block[..len]);
        while let Some(&(pos, base)) = sites.first() {
            if pos > seen + len as u64 {
                break;
            }
            if pos <= seen || block[(pos - seen - 1) as usize] != base {
                return Err(mismatch());
            }
            sites = &sites[1..];
        }
        seen += len as u64;
    }
    if !sites.is_empty() || !hex::encode(digest.finalize()).eq_ignore_ascii_case(&chr.md5) {
        return Err(mismatch());
    }
    Ok(())
}

fn compare_call(
    report: &mut Report,
    chr: u8,
    pair: [u8; 2],
    candidate: Candidate,
    allow_unfiltered: bool,
    dots: &mut FilterCounts,
) {
    // Never reverse-complement a failing observation to rescue a match.
    let compatible = pair.iter().all(|b| candidate.call.bases.contains(b));
    dots.pair += u64::from(compatible && candidate.unfiltered);
    let Some(call) = candidate.accepted(allow_unfiltered) else {
        return;
    };
    if !compatible {
        report.incompatible += 1;
        return;
    }
    let [r, a] = call.bases;
    let alleles = match call.dose {
        0 => [r, r],
        1 => [r, a],
        2 => [a, a],
        _ => unreachable!("genotype() accepts only diploid biallelic calls"),
    };
    report.record(chr, pair, alleles);
}

pub(super) async fn scan_wgs(
    app: &App,
    id: &str,
    reference_id: &str,
    chip: &Chip,
    allow_unfiltered: bool,
) -> AppResult<Report> {
    let reference = references::get(app, reference_id).await?;
    if reference.validation_status != ValidationStatus::Verified {
        return Err(mismatch());
    }
    let fasta = fasta_index(app, &reference.fasta_path)?;
    let rows = references::contigs(app, reference_id).await?;
    let (assembly, chromosomes) = dictionary(&rows)?;
    if assembly != chip.summary.assembly || (!cfg!(test) && assembly == "sandbox") {
        return Err(mismatch());
    }
    let registration = files::get(app, id).await?;
    if registration.gvcf || registration.format != FileFormat::VcfGz || !registration.bgzf {
        return Err(invalid());
    }
    let snapshot = HtsSnapshot::vcf(app, Path::new(&registration.path), &fasta)?;
    let (engine, path, header) = vcf_source(app, id).await?;
    if path != Path::new(&registration.path) {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    let names = vcf_dictionary(&header, &chromosomes)?;
    let index = offsets(&fasta, &rows).await?;
    let mut reference_file = File::open(&fasta).await.map_err(|_| mismatch())?;
    let mut stats = Stats::default();
    let mut report = Report::default();
    let mut dots = FilterCounts::default();
    for chr in &names {
        let n = autosome(&chr.name).ok_or_else(mismatch)?;
        let mut stream = Stream::start(&engine, &path, chr, &chr.name)?;
        let mut shared = Vec::new();
        while let Some(candidate) = stream.next(&mut stats, allow_unfiltered).await? {
            let call = candidate.call;
            if let Some(&pair) = chip.calls.get(&(n, call.pos)) {
                shared.push((call.pos, call.bases[0]));
                compare_call(&mut report, n, pair, candidate, allow_unfiltered, &mut dots);
            }
        }
        if !stream.child.wait().await.map_err(|_| invalid())?.success()
            || stream
                .diagnostics
                .await
                .map_err(|_| invalid())?
                .map_err(|_| invalid())?
                != 0
        {
            return Err(invalid());
        }
        if !shared.is_empty() {
            verify_ref(&mut reference_file, *index.get(&n).ok_or_else(mismatch)?, chr, &shared).await?;
        }
    }
    let current = references::get(app, reference_id).await?;
    let (current_engine, current_path, current_header) = vcf_source(app, id).await?;
    if current.validation_status != ValidationStatus::Verified
        || current.fasta_path != reference.fasta_path
        || references::contigs(app, reference_id).await? != rows
        || current_path != path
        || current_engine != engine
        || current_header != header
        || files::get(app, id).await?.gvcf
        || HtsSnapshot::vcf(app, &current_path, &fasta)? != snapshot
    {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    stats.unpaired = stats.eligible - report.comparable;
    report.wgs = Some(stats);
    report.filter = Some(dots.summary(allow_unfiltered));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, Mode};
    use sha2::Sha256;
    use std::fs;
    use tokio_util::sync::CancellationToken;

    fn header(md5: &str) -> String {
        format!(
            concat!(
                "##fileformat=VCFv4.2\n",
                "##contig=<ID=1,length=100,md5={}>\n",
                "##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n",
                "##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Genotype quality\">\n",
                "##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n",
                "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic_private_id\n"
            ),
            md5
        )
    }

    #[test]
    fn only_verified_aliases_and_direct_calls() {
        let row = ContigDigest {
            name: "chr1".into(),
            length: 100,
            md5: "a".repeat(32),
        };
        let text = header(&row.md5);
        let mapped = vcf_dictionary(text.as_bytes(), &[&row]).unwrap();
        assert_eq!(mapped[0].name, "1");
        for bad in [
            header(&"c".repeat(32)),
            text.replace("length=100", "length=101"),
            text.replace("length=100", "length=100,length=101"),
            text.replace("##contig", "##contig=<ID=chr2,length=100>\n##contig"),
            text.replace(row.md5.as_str(), &format!("{},MD5=bad", row.md5)),
            text.replace("##contig", "##contig=<ID=chr1,length=100>\n##contig"),
            text.replace(
                "##contig",
                "##INFO=<ID=IMP,Number=0,Type=Flag,Description=\"marker\">\n##contig",
            ),
            text.replace("##contig", "##source=imputed\n##contig"),
            text.replace("##contig", "##FORMAT=<Number=1,ID=IMP,Type=Integer>\n##contig"),
            text.replace("synthetic_private_id", "a\tb"),
            text.replace("ID=DP", "ID=AD"),
        ] {
            assert!(vcf_dictionary(bad.as_bytes(), &[&row]).is_err());
        }
    }

    #[tokio::test]
    async fn fasta_ref_and_whole_sequence_are_both_checked() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("demo.fa");
        let seq = "acgt".repeat(66_000);
        fs::write(&path, format!(">1\r\n{seq}\r\n")).unwrap();
        let mut file = File::open(path).await.unwrap();
        let mut chr = ContigDigest {
            name: "1".into(),
            length: seq.len() as u64,
            md5: hex::encode(Md5::digest(seq.to_ascii_uppercase())),
        };
        let sites = [(1, b'A'), (262_144, b'T'), (262_145, b'A'), (264_000, b'T')];
        verify_ref(&mut file, 4, &chr, &sites).await.unwrap();
        assert!(verify_ref(&mut file, 4, &chr, &[(2, b'A')]).await.is_err());
        assert!(verify_ref(&mut file, 4, &chr, &[(264_001, b'A')]).await.is_err());
        chr.md5 = "0".repeat(32);
        assert!(verify_ref(&mut file, 4, &chr, &sites).await.is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn offline_chip_and_indexed_wgs_use_explicit_quality_calls_only() {
        let Some((bcf, _)) = genome_tools::engine::locate("bcftools", &[]) else {
            assert!(std::env::var_os("CI").is_none(), "CI must install BCFtools");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("public");
        let app = App::start_offline_by_default(AppConfig {
            mode: Mode::Desktop,
            data_dir: tmp.path().join("db"),
            public_dir: dir.clone(),
            engine_dirs: vec![],
            allowed_roots: vec![],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        })
        .await
        .unwrap();
        let fasta = dir.join("reference.fa");
        fs::write(&fasta, format!(">chr1\n{}\n{}\n", "a".repeat(50), "A".repeat(50))).unwrap();
        let (reference, job) = references::import(
            &app,
            references::ImportSource {
                path: fasta.clone(),
                check_policy: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(45), async {
            while !jobs::get(&app, &job.id).await.unwrap().state.is_terminal() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        let mut body = header(&hex::encode(Md5::digest("A".repeat(100))));
        for (pos, gt) in [
            (1, "1/1:30:20"),
            (2, "0/0:20:10"),
            (3, "1|0:40:25"),
            (4, "1/1:40:25"),
            (5, "0/0:40:25"),
            (5, "1/1:40:25"),
            (6, "0/0:40:9"),
            (7, "0/1:19:25"),
            (8, "./.:40:25"),
            (9, "0/1:30:10"),
        ] {
            body.push_str(&format!("1\t{pos}\t.\tA\tC\t60\tPASS\t.\tGT:GQ:DP\t{gt}\n"));
        }
        // One shared dot, one VCF-only dot, one incompatible call, one
        // low-quality call and a duplicate position with two dot records.
        for (pos, gt) in [
            (11, "0/0:40:25"),
            (12, "1/1:40:25"),
            (13, "0/1:40:25"),
            (14, "0/1:19:25"),
            (15, "0/0:40:25"),
            (15, "1/1:40:25"),
        ] {
            body.push_str(&format!("1\t{pos}\t.\tA\tC\t60\t.\t.\tGT:GQ:DP\t{gt}\n"));
        }
        let input = dir.join("demo.vcf");
        let out = dir.join("demo.vcf.gz");
        fs::write(&input, body).unwrap();
        assert!(Command::new(&bcf)
            .args(["view", "-Oz", "-o"])
            .arg(&out)
            .arg(&input)
            .status()
            .await
            .unwrap()
            .success());
        assert!(Command::new(&bcf)
            .arg("index")
            .arg(&out)
            .status()
            .await
            .unwrap()
            .success());
        let id = files::register(&app, &out.to_string_lossy(), false).await.unwrap().id;
        let original = Sha256::digest(fs::read(&out).unwrap());
        let mut text = String::from("# rsid\tchromosome\tposition\tgenotype\n");
        // Chip position 10 is absent in the VCF. Positions 9 and 12 are VCF-only.
        for (pos, gt) in [
            (1, "AA"),
            (2, "AC"),
            (3, "CA"),
            (4, "GG"),
            (5, "CC"),
            (6, "AA"),
            (7, "AC"),
            (8, "AA"),
            (10, "AA"),
            (11, "AA"),
            (13, "AG"),
            (14, "AA"),
            (15, "AC"),
        ] {
            text.push_str(&format!("rs{pos}\t1\t{pos}\t{gt}\n"));
        }
        let mut chip =
            chip_input::parse(text.as_bytes(), "wegene", "sandbox", true, &CancellationToken::new()).unwrap();
        let result = scan_wgs(&app, &id, &reference.id, &chip, false).await.unwrap();
        let value = serde_json::to_value(result).unwrap();
        assert_eq!(value["comparable"], 3);
        for k in ["ibs0", "ibs1", "ibs2", "incompatible"] {
            assert_eq!(value[k], 1);
        }
        assert_eq!(
            value["wgs"],
            json!({
                "records":16,"eligible":5,"unsupported":4,"missing":1,"low_quality":3,"filtered":3,"unpaired":2
            })
        );
        assert!(!value.to_string().contains("synthetic_private_id"));
        // Exercise the same consent + preview token flow as the client with
        // a build-free text header and a synthetic, test-only dictionary.
        let path = dir.join("synthetic_private_chip.txt");
        fs::write(&path, &text).unwrap();
        let mut left = json!({
            "path":path, "format":"wegene", "assembly":"sandbox", "measured":true, "forward":true
        });
        let preview = chip::preview(
            &app,
            serde_json::from_value(json!({
                "chip":left, "consent":true, "minor":"none", "research_only":true
            }))
            .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(preview["assembly"], "sandbox");
        left["token"] = preview["token"].clone();
        let mut request = json!({
            "left":left, "vcf_id":id, "reference_id":reference.id, "consent_left":true,
            "consent_right":true, "minor":"none", "distinct":true, "research_only":true
        });
        let result = chip::compare(&app, serde_json::from_value(request.clone()).unwrap())
            .await
            .unwrap();
        for (key, expected) in value.as_object().unwrap() {
            assert_eq!(&result[key], expected);
        }
        assert_eq!(result["represented"], 1);
        assert_eq!(
            result["wgs_calls"],
            json!({"reference": 1, "unfiltered": 0, "unfiltered_candidates":3})
        );
        assert_eq!(
            result["filter"],
            json!({
                "mode":"strict","pair_candidates":1,"pair_used":0,"trio_candidates":0,"trio_used":0
            })
        );
        request["allow_unfiltered"] = json!(true);
        let compat = chip::compare(&app, serde_json::from_value(request).unwrap())
            .await
            .unwrap();
        assert_eq!(
            compat["filter"],
            json!({
                "mode":"compatibility","pair_candidates":1,"pair_used":1,"trio_candidates":0,"trio_used":0
            })
        );
        assert_eq!(
            compat["wgs_calls"],
            json!({"reference":2,"unfiltered":3,"unfiltered_candidates":3})
        );
        assert_eq!(compat["comparable"], 4);
        assert_eq!(compat["incompatible"], 2);
        assert_eq!(compat["wgs"]["eligible"], 8);
        assert_eq!(compat["wgs"]["unpaired"], 4);
        assert_eq!(
            result["per_chromosome"],
            json!([
                {"chrom":1, "comparable":3, "ibs0":1, "ibs1":1, "ibs2":1}
            ])
        );
        assert!(result["right"].is_null());
        assert!(!result.to_string().contains("synthetic_private"));
        assert!(!result.to_string().contains(preview["token"].as_str().unwrap()));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(original, Sha256::digest(fs::read(&out).unwrap()));
        chip.summary.assembly = "GRCh38".into();
        assert!(
            matches!(scan_wgs(&app,&id,&reference.id,&chip,false).await, Err(e) if e.code==ErrorCode::ReferenceMismatch)
        );
        assert!(app.offline());
        app.stop().await;
    }
}
