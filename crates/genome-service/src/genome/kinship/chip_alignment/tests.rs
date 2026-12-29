// SPDX-License-Identifier: AGPL-3.0-only
//! Exercise the desktop's consent → preview → compare flow with synthetic reads only.
use crate::{
    config::{AppConfig, Mode},
    files,
    genome::kinship::chip,
    jobs, references, App,
};
use genome_core::{model::JobState, AppResult, ErrorCode};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use sha2::Sha256;
use std::{
    fmt::Write as _,
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::process::Command;

#[test]
fn reference_support_cannot_be_inferred_from_depth_or_qual() {
    let mut report = super::Report::default();
    let mut stats = super::Stats::default();
    for (alt, sample) in [
        ("<*>", "0/0:30:0,20,70:."),
        ("C", "0/1:30:60,0,20:20"),
        ("C", "1/1:30:90,25,0:24"),
        ("C", "0/0:30:.:."),
        ("C", "0/0:30:0,19,40:."),
        ("C", "0/0:30:20,0,40:."),
        ("C", "0/1:30:60,0,20:19"),
        ("C", "1/1:30:90,25,0:."),
        ("C", "0/0:251:0,90,220:."),
        ("<*>", "./.:0:.:."),
        ("G,C", "0/0:30:0,60,90:."),
        ("<*>", "1/1:30:90,25,0:24"),
    ] {
        let fields = ["1", "5", ".", "A", alt, "999", "PASS", ".", "GT:DP:PL:GQ", sample];
        super::record(&fields, *b"AA", 1, &mut stats, &mut report).unwrap();
    }
    assert_eq!(
        (report.comparable, stats.low_quality, stats.missing, stats.unsupported),
        (3, 6, 1, 2)
    );
}

// Disjoint, non-repetitive 100 bp read windows with A at every interrogated base.
fn sequence() -> String {
    let mut seed = 314u32;
    (0..1350)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if i % 150 == 50 {
                'A'
            } else {
                char::from(b"ACGT"[(seed >> 30) as usize])
            }
        })
        .collect()
}

fn write_sam(seq: &str, sam: &Path) {
    let mut reads = format!(
        "@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:chr1\tLN:{}\tM5:{}\n@RG\tID:r1\tSM:synthetic_private_sample\n",
        seq.len(),
        hex::encode(Md5::digest(seq))
    );
    for site in 0..9 {
        let start = site * 150;
        let depth = match site {
            3 => 0, // no reads
            4 => 5, // below the minimum usable depth
            _ => 30,
        };
        for read in 0..depth {
            let mut bases = seq[start..start + 100].to_owned();
            // First three measured loci are AA, AC and CC. The final CC is
            // callable in the alignment but imputed on the chip.
            if (site == 1 && read >= 15) || matches!(site, 2 | 8) {
                bases.replace_range(50..51, "C");
            }
            let flag = (read % 2) * 16 + if site == 5 { 1024 } else { 0 };
            let mapq = if site == 6 { 0 } else { 60 };
            let qual = if site == 7 { "!" } else { "I" }.repeat(100);
            writeln!(
                reads,
                "synthetic_private_read_{site}_{read}\t{flag}\tchr1\t{}\t{mapq}\t100M\t*\t0\t0\t{bases}\t{qual}\tRG:Z:r1",
                start + 1
            )
            .unwrap();
        }
    }
    fs::write(sam, reads).unwrap();
}

async fn preview_chip(app: &Arc<App>, path: &Path, first_three: [&str; 3]) -> Value {
    let mut calls = String::from("# rsid\tchromosome\tposition\tgenotype\tsource\n");
    for site in 0..9 {
        let source = if site == 8 { "imputed" } else { "measured" };
        let gt = first_three.get(site).copied().unwrap_or("AA");
        writeln!(calls, "rs9000{site}\t1\t{}\t{gt}\t{source}", site * 150 + 51).unwrap();
    }
    fs::write(path, calls).unwrap();
    let mut left = json!({"path":path, "format":"wegene", "assembly":"sandbox", "measured":false, "forward":true});
    let preview = chip::preview(
        app,
        serde_json::from_value(json!({
            "chip":left, "consent":true, "minor":"none", "research_only":true
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(preview["source"], "labeled");
    assert_eq!(preview["eligible"], 8);
    assert_eq!(preview["imputed"], 1);
    left["token"] = preview["token"].clone();
    left
}

async fn reference(app: &Arc<App>, path: &Path, seq: &str) -> String {
    fs::write(path, format!(">chr1\n{seq}\n")).unwrap();
    let (reference, job) = references::import(
        app,
        references::ImportSource {
            path: path.to_owned(),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let state = jobs::get(app, &job.id).await.unwrap().state;
            if state.is_terminal() {
                assert_eq!(state, JobState::Completed);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    reference.id
}

fn digest(path: &Path) -> [u8; 32] {
    Sha256::digest(fs::read(path).unwrap()).into()
}

async fn compare(app: &Arc<App>, req: Value) -> AppResult<Value> {
    chip::compare(app, serde_json::from_value(req).unwrap()).await
}

async fn check_guards(app: &Arc<App>, request: &Value, wrong_reference: &str) {
    for field in ["consent_left", "consent_right", "distinct", "research_only", "minor"] {
        let mut rejected = request.clone();
        rejected[field] = if field == "minor" {
            json!("unauthorized")
        } else {
            json!(false)
        };
        assert_eq!(compare(app, rejected).await.unwrap_err().code, ErrorCode::Forbidden);
    }
    let mut stale = request.clone();
    stale["left"]["measured"] = json!(true);
    assert_eq!(compare(app, stale).await.unwrap_err().code, ErrorCode::Conflict);
    for field in ["vcf_id", "reference_id"] {
        let mut invalid = request.clone();
        invalid[field] = if field == "vcf_id" {
            json!("another-source")
        } else {
            Value::Null
        };
        assert!(compare(app, invalid).await.is_err());
    }
    let mut mismatch = request.clone();
    mismatch["reference_id"] = json!(wrong_reference);
    let err = compare(app, mismatch).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::ReferenceMismatch);
    assert!(!format!("{err:?}").contains("synthetic_private"));
}

fn check_report(report: &Value, format: &str, request: &Value) {
    assert_eq!(report["alignment"]["format"], format);
    let wgs = &report["wgs"];
    assert_eq!(wgs["records"], 8);
    assert_eq!(wgs["eligible"], 3);
    assert_eq!(wgs["unpaired"], 0);
    let missing = wgs["missing"].as_u64().unwrap();
    let low_quality = wgs["low_quality"].as_u64().unwrap();
    let uncovered = report["alignment"]["uncovered"].as_u64().unwrap();
    assert!(uncovered >= 1 && missing >= uncovered && low_quality >= 1);
    assert_eq!(missing + low_quality, 5);
    assert_eq!(report["represented"], 1);
    assert_eq!(report["comparable"], 3);
    for metric in ["ibs0", "ibs1", "ibs2"] {
        assert_eq!(report[metric], 1);
    }
    assert_eq!(
        report["per_chromosome"],
        json!([{"chrom":1, "comparable":3, "ibs0":1, "ibs1":1, "ibs2":1}])
    );
    assert!(report["right"].is_null());
    let output = report.to_string();
    for private in [
        "synthetic_private",
        "rs9000",
        request["left"]["token"].as_str().unwrap(),
        request["reference_id"].as_str().unwrap(),
        request["alignment_id"].as_str().unwrap(),
    ] {
        assert!(!output.contains(private));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_wegene_against_indexed_bam_and_cram() {
    let (Some((samtools, _)), Some(_)) = (
        genome_tools::engine::locate("samtools", &[]),
        genome_tools::engine::locate("bcftools", &[]),
    ) else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI must install SAMtools and BCFtools"
        );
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
    let fasta = dir.join("synthetic_private_ref.fa");
    let seq = sequence();
    let reference_id = reference(&app, &fasta, &seq).await;
    // Same name and length, differing at only one base outside the queried loci.
    let mut other = seq.clone();
    other.replace_range(0..1, if seq.starts_with('A') { "C" } else { "A" });
    let wrong_reference = reference(&app, &dir.join("other.fa"), &other).await;
    let sam = dir.join("synthetic_private_reads.sam");
    let path = dir.join("synthetic_private_chip.txt");
    let control = dir.join("synthetic_private_control.txt");
    write_sam(&seq, &sam);
    let left = preview_chip(&app, &path, ["AA", "AA", "AA"]).await;
    let matched = preview_chip(&app, &control, ["AA", "CA", "CC"]).await;
    let originals = [digest(&fasta), digest(&sam), digest(&path), digest(&control)];

    for (format, suffix) in [("bam", "bai"), ("cram", "crai")] {
        let alignment = dir.join(format!("synthetic_private_reads.{format}"));
        let index = dir.join(format!("synthetic_private_reads.{format}.{suffix}"));
        assert!(Command::new(&samtools)
            .args(["view", "-T"])
            .arg(&fasta)
            .arg("-o")
            .arg(&alignment)
            .arg(&sam)
            .status()
            .await
            .unwrap()
            .success());
        assert!(Command::new(&samtools)
            .arg("index")
            .arg(&alignment)
            .status()
            .await
            .unwrap()
            .success());
        let original = [digest(&alignment), digest(&index)];
        let id = files::register(&app, &alignment.to_string_lossy(), true)
            .await
            .unwrap()
            .id;
        let request = json!({
            "left":left, "alignment_id":id, "reference_id":reference_id, "consent_left":true,
            "consent_right":true, "minor":"none", "distinct":true, "research_only":true
        });
        check_guards(&app, &request, &wrong_reference).await;
        let report = compare(&app, request.clone()).await.unwrap();
        check_report(&report, format, &request);
        assert_eq!(fs::read_dir(app.cfg.private_dir()).unwrap().count(), 0);
        // The all-AA chip alone cannot detect swapping the REF and ALT
        // calls. A second, independently previewed chip must match all three.
        let mut same_calls = request.clone();
        same_calls["left"] = matched.clone();
        let control_report = compare(&app, same_calls).await.unwrap();
        assert_eq!(control_report["comparable"], 3);
        assert_eq!(control_report["ibs2"], 3);
        fs::File::options()
            .write(true)
            .open(&index)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000))
            .unwrap();
        assert_eq!(compare(&app, request).await.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(original, [digest(&alignment), digest(&index)]);
    }
    assert_eq!(
        originals,
        [digest(&fasta), digest(&sam), digest(&path), digest(&control)]
    );
    assert!(app.offline());
    app.stop().await;
}
