// SPDX-License-Identifier: AGPL-3.0-only
//! Real Minimap2 and samtools, synthetic reads only.
use genome_core::model::{Job, JobKind, JobState};
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::{files, references, App};
use md5::{Digest, Md5};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use std::{fs, path::Path};

async fn wait(app: &Arc<App>, job: Job) -> Job {
    for _ in 0..600 {
        let j = jobs::get(app, &job.id).await.unwrap();
        if j.state.is_terminal() {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("Realignment did not finish");
}

async fn reference(app: &Arc<App>, path: &Path, data: &str) -> String {
    fs::write(path, data).unwrap();
    let (r, j) = references::import(
        app,
        references::ImportSource {
            path: path.to_owned(),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let job = wait(app, j).await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.error_message);
    r.id
}
async fn run(app: &Arc<App>, req: &CreateJobRequest) -> Job {
    let job = wait(app, jobs::create(app, req.clone()).await.unwrap()).await;
    eprintln!("stage {:?}, code {:?}", job.stage, job.error_code);
    job
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn realign_local() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("public");
    let app = App::start(AppConfig {
        mode: Mode::Server,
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
    app.set_offline(true).await.unwrap();

    assert!(genome_service::chains::install(&app, "GRCh37_to_GRCh38").await.is_err());
    assert!(genome_service::chains::list(&app).iter().all(|v| v["ready"] == false));
    let sam = app.tools().await.unwrap().samtools;
    let mut state = 123u32;
    let seq: String = (0..2000)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            b"ACGT"[(state >> 30) as usize] as char
        })
        .collect();
    let src = dir.join("from.fa");
    let rid = reference(&app, &src, &format!(">old\n{seq}\n")).await;
    let target = reference(&app, &dir.join("to.fa"), &format!(">new\n{}{seq}\n", "A".repeat(70))).await;
    let digest = hex::encode(Md5::digest(&seq));
    let head = format!("@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:old\tLN:2000\tM5:{digest}\n@RG\tID:rg\tSM:demo\n");
    let q = "I".repeat(150);
    let pair=format!("p\t99\told\t101\t60\t150M\t=\t401\t450\t{}\t{q}\tRG:Z:rg\np\t147\told\t401\t60\t150M\t=\t101\t-450\t{}\t{q}\tRG:Z:rg\n",&seq[100..250],&seq[400..550]);
    let single = format!("s\t0\told\t101\t60\t150M\t*\t0\t0\t{}\t{q}\tRG:Z:rg\n", &seq[100..250]);
    let clipped = single.replace("150M", "1H150M");
    let missing = single.replace(&q, "*");
    for (name, body, success) in [
        ("paired.bam", pair.as_str(), true),
        ("single.cram", single.as_str(), true),
        ("orphan.bam", &pair[..pair.find('\n').unwrap() + 1], false),
        ("missing.bam", &missing, false),
        ("clipped.bam", &clipped, false),
    ] {
        let path = dir.join(name);
        let fixture = dir.join("example.sam");
        fs::write(&fixture, format!("{head}{body}")).unwrap();
        assert!(Command::new(&sam)
            .args(["view", "-T"])
            .arg(&src)
            .arg("-o")
            .arg(&path)
            .arg(&fixture)
            .status()
            .unwrap()
            .success());
        let raw = fs::read(&path).unwrap();
        let f = files::register(&app, &path.to_string_lossy(), false).await.unwrap();
        let req = CreateJobRequest {
            kind: JobKind::Realign,
            file_id: Some(f.id),
            reference_id: Some(rid.clone()),
            target_reference_id: Some(target.clone()),
            ..Default::default()
        };
        let mut wrong = req.clone();
        wrong.reference_id = Some(target.clone());
        assert!(jobs::create(&app, wrong).await.is_err());
        if name == "paired.bam" {
            let mut interrupted = req.clone();
            interrupted.output_name = Some("interrupted.bam".into());
            let pending = jobs::create(&app, interrupted).await.unwrap();
            jobs::cancel(&app, &pending.id).await.unwrap();
            assert_eq!(wait(&app, pending).await.state, JobState::Cancelled);
            assert!(!dir.join("interrupted.bam").exists() && !dir.join("interrupted.bam.csi").exists());
            let mut same = req.clone();
            same.target_reference_id = Some(rid.clone());
            assert!(jobs::create(&app, same).await.is_err());
        }
        let job = run(&app, &req).await;
        assert_eq!(raw, fs::read(&path).unwrap());
        let out = path.with_extension("realigned.bam");
        assert_eq!(
            job.state,
            if success { JobState::Completed } else { JobState::Failed },
            "{} {:?}",
            name,
            job.error_message
        );
        assert_eq!(out.exists(), success);
        assert_eq!(out.with_extension("bam.csi").exists(), success);
        if success {
            assert!(jobs::create(&app, req).await.is_err());
            let result = job.result.unwrap();
            assert_eq!(result["mapped_reads"], if name == "paired.bam" { 2 } else { 1 });
            let res = Command::new(&sam)
                .args(["view", "-h"])
                .arg(&out)
                .arg("new:171-180")
                .output()
                .unwrap();
            let view = String::from_utf8(res.stdout).unwrap();
            assert!(
                res.status.success()
                    && view.contains("\tnew\t171\t")
                    && view.contains("@SQ\tSN:new\tLN:2070\tM5:")
                    && view.contains("SM:demo")
                    && !view.contains("SN:old"),
                "{view}"
            );
        }
        assert!(!fs::read_dir(&dir).unwrap().any(|p| p
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".realign-part-")));
    }
}
