// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Integration tests against a real Samtools build. Skipped (with a notice)
//! when samtools is not available; CI installs the pinned engines.

use genome_core::fasta::digest_fasta;
use genome_core::header::SamHeader;
use genome_tools::engine::{locate, SAMTOOLS};
use genome_tools::samtools::{FastqOutputs, Tools};
use genome_tools::testdata::{fasta, paired_sam, random_seq, Rng};
use genome_tools::{run, CancellationToken, ToolCommand};
use std::path::{Path, PathBuf};

fn tools(dir: &Path) -> Option<Tools> {
    let dirs = vec![PathBuf::from("/opt/samtools/bin")];
    let Some((samtools, _)) = locate(SAMTOOLS, &dirs) else {
        eprintln!("samtools not found — skipping integration test");
        return None;
    };
    Some(Tools {
        samtools,
        bgzip: locate("bgzip", &dirs).map(|x| x.0),
        tabix: locate("tabix", &dirs).map(|x| x.0),
        ref_cache: dir.join("refcache"),
    })
}

async fn ok(cmds: Vec<ToolCommand>) -> genome_tools::RunOutput {
    let out = run(cmds, CancellationToken::new(), vec![], |_| {}).await.expect("run");
    assert!(out.success(), "command failed: {:?}", out.stderr_tail);
    out
}

#[tokio::test]
async fn cram_roundtrip_and_reference_mismatch() {
    let dir = tempfile::tempdir().unwrap();
    let Some(t) = tools(dir.path()) else { return };
    let d = dir.path();

    let mut rng = Rng::new(42);
    let contigs = vec![
        ("chr1".to_string(), random_seq(&mut rng, 20_000)),
        ("chr2".to_string(), random_seq(&mut rng, 12_000)),
    ];
    let fa = d.join("ref.fa");
    std::fs::write(&fa, fasta(&contigs)).unwrap();
    let digests = digest_fasta(std::io::BufReader::new(std::fs::File::open(&fa).unwrap()), |_| true).unwrap();
    let md5s: Vec<String> = digests.iter().map(|x| x.md5.clone()).collect();
    let sam = d.join("s.sam");
    std::fs::write(&sam, paired_sam(&contigs, &md5s, 200, &mut rng)).unwrap();

    // faidx + our MD5s must agree with samtools' own dict output
    ok(vec![t.faidx(&fa)]).await;
    let dict = ok(vec![ToolCommand::new(&t.samtools).arg("dict").arg(&fa)])
        .await
        .stdout_text();
    let dict_h = SamHeader::parse(&dict);
    for (a, b) in dict_h.sequences.iter().zip(&digests) {
        assert_eq!(a.md5.as_deref(), Some(b.md5.as_str()), "MD5 must match samtools dict");
    }

    // SAM -> CRAM
    let cram = d.join("s.cram");
    let clean = d.join("header.sam");
    let source = ok(vec![t.view_header(&sam)]).await.stdout_text();
    let md5 = |name: &str| digests.iter().find(|c| c.name == name).map(|c| c.md5.as_str());
    std::fs::write(&clean, genome_tools::samtools::cram_header(&source, md5).unwrap()).unwrap();
    ok(t.to_cram(&sam, &fa, &clean, &cram, 2)).await;
    ok(vec![t.quickcheck(&cram)]).await;
    let text = ok(vec![t.view_header(&cram)]).await.stdout_text();
    assert!(
        !text.contains("UR:") && !text.contains("@PG"),
        "no local path or command line: {text}"
    );
    let hdr = SamHeader::parse(&text);
    assert_eq!(hdr.sequences.len(), 2);
    assert!(hdr.has_md5());

    // CRAM -> BAM with the matching reference
    let bam = d.join("s.bam");
    ok(vec![t.cram_to_bam(&cram, &fa, &bam, 2)]).await;
    ok(vec![t.quickcheck(&bam)]).await;
    ok(vec![t.index(&bam, &d.join("s.bam.bai"), false, 1)]).await;
    assert!(d.join("s.bam.bai").exists());
    assert!(!ok(vec![t.view_header(&bam)]).await.stdout_text().contains("@PG"));
    let fs: serde_json::Value = serde_json::from_str(&ok(t.flagstat(&bam, None, 1)).await.stdout_text()).unwrap();
    assert_eq!(fs["QC-passed reads"]["total"], 800);

    // coverage parser on real output
    let cov = ok(vec![t.coverage(&bam, None)]).await.stdout_text();
    let summary = genome_tools::samtools::parse_coverage(&cov).unwrap();
    assert!(summary.mean_depth > 0.0);

    // Mark some reads as duplicates. The depth distribution must describe the
    // same bases as the mean depth, not the larger set including duplicates.
    let marked: String = std::fs::read_to_string(&sam)
        .unwrap()
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let mut f: Vec<String> = l.split('\t').map(String::from).collect();
            if !l.starts_with('@') && i % 3 == 0 {
                f[1] = (f[1].parse::<u32>().unwrap() | 0x400).to_string();
            }
            f.join("\t") + "\n"
        })
        .collect();
    let (dup_sam, dup) = (d.join("dup.sam"), d.join("dup.bam"));
    std::fs::write(&dup_sam, marked).unwrap();
    ok(vec![t.sam_to_bam(&dup_sam, &dup, 1)]).await;
    let cov = genome_tools::samtools::parse_coverage(&ok(vec![t.coverage(&dup, None)]).await.stdout_text()).unwrap();
    let stats = ok(vec![t.stats(&dup, None, 1)]).await.stdout_text();
    let positions: u64 = genome_tools::samtools::depth_bins(&stats).unwrap().iter().sum();
    assert_eq!(positions, cov.rows.iter().map(|r| r.cov_bases).sum::<u64>());
    let bases: f64 = stats
        .lines()
        .filter_map(|l| l.strip_prefix("COV\t"))
        .map(|l| {
            l.split('\t')
                .skip(1)
                .map(|n| n.parse::<f64>().unwrap())
                .product::<f64>()
        })
        .sum();
    let mean: f64 = cov.rows.iter().map(|r| r.mean_depth * r.end as f64).sum();
    assert!((bases - mean).abs() / mean < 1e-3, "{bases} {mean}");

    // BAM -> FASTQ via collate pipeline
    let fq = FastqOutputs {
        r1: d.join("R1.fastq.gz"),
        r2: d.join("R2.fastq.gz"),
        other: d.join("other.fastq.gz"),
        singleton: d.join("single.fastq.gz"),
    };
    ok(t.to_fastq(&cram, Some(&fa), &fq, &d.join("collate_tmp"), 2)).await;
    for p in fq.all() {
        assert!(p.exists(), "{p:?}");
    }
    let count = |p: &Path| -> usize {
        use std::io::Read;
        let mut s = String::new();
        flate2::read::MultiGzDecoder::new(std::fs::File::open(p).unwrap())
            .read_to_string(&mut s)
            .unwrap();
        s.lines().count() / 4
    };
    assert_eq!(count(&fq.r1), 400);
    assert_eq!(count(&fq.r2), 400);
    assert_eq!(count(&fq.singleton), 0);

    // A reference with identical names/lengths but different content must fail.
    let mut bad = contigs.clone();
    bad[0].1[100] = if bad[0].1[100] == b'A' { b'C' } else { b'A' };
    let bad_fa = d.join("bad.fa");
    std::fs::write(&bad_fa, fasta(&bad)).unwrap();
    let bad_digests = digest_fasta(std::io::BufReader::new(std::fs::File::open(&bad_fa).unwrap()), |_| true).unwrap();
    let report = genome_core::reference::match_contigs(&hdr.sequences, &bad_digests);
    assert_eq!(report.status, genome_core::reference::MatchStatus::Mismatch);
    assert!(!report.allows_cram_decode());
    let good = genome_core::reference::match_contigs(&hdr.sequences, &digests);
    assert!(good.allows_cram_decode());

    // VCF -> BGZF + tabix
    if t.bgzip.is_some() && t.tabix.is_some() {
        let vcf = d.join("v.vcf");
        std::fs::write(&vcf, "##fileformat=VCFv4.2\n##contig=<ID=chr1,length=20000>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchr1\t100\t.\tA\tC\t50\tPASS\t.\n").unwrap();
        let out = d.join("v.vcf.gz");
        ok(t.vcf_to_bgzf(&vcf, false, &out, 1).unwrap()).await;
        ok(vec![t.tabix_vcf(&out).unwrap()]).await;
        assert!(d.join("v.vcf.gz.tbi").exists());
        let det = genome_core::format::detect_path(&out).unwrap();
        assert!(det.bgzf);
        assert_eq!(det.format, genome_core::format::FileFormat::VcfGz);
    }
}
