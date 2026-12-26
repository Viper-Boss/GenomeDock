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
    let config = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("db"),
        public_dir: dir.clone(),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    let mut app = App::start(config.clone()).await.unwrap();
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
    let batch = pair.clone() + &pair.replace("p\t", "r\t");
    let unmapped = single.replace("\t0\told\t101\t60\t150M", "\t4\t*\t0\t0\t*");
    let clipped = single.replace("150M", "1H150M");
    let missing = single.replace(&q, "*");
    for (name, body, success) in [
        ("paired.bam", pair.as_str(), true),
        ("single.cram", single.as_str(), true),
        ("resume.cram", batch.as_str(), true),
        ("unmapped.bam", &unmapped, true),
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
            resumable: name == "paired.bam" || name == "resume.cram",
            threads: Some(2),
            file_id: Some(f.id),
            reference_id: Some(rid.clone()),
            target_reference_id: Some(target.clone()),
            ..Default::default()
        };
        if matches!(name, "paired.bam" | "single.cram") {
            exercise(&app, &req, &seq, &digest, &dir, name == "paired.bam").await;
        }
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
        let job = if name == "resume.cram" {
            let mut interrupted = req.clone();
            interrupted.output_name = Some("interrupted-mid.bam".into());
            let mid = jobs::create(&app, interrupted).await.unwrap();
            let partial = app
                .cfg
                .private_dir()
                .join(mid.params["checkpoint_id"].as_str().unwrap());
            for _ in 0..5000 {
                if partial.join("0.sha256").is_file() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            assert!(partial.join("0.sha256").is_file());
            jobs::cancel(&app, &mid.id).await.unwrap();
            let cancelled = wait(&app, mid).await;
            assert_eq!(cancelled.state, JobState::Cancelled);
            assert!(partial.join("0.bam").is_file());
            assert!(!dir.join("interrupted-mid.bam").exists() && !dir.join("interrupted-mid.bam.csi").exists());
            jobs::discard(&app, &cancelled.id).await.unwrap();
            assert!(!partial.exists());

            let first = jobs::create(&app, req.clone()).await.unwrap();
            let root = app
                .cfg
                .private_dir()
                .join(first.params["checkpoint_id"].as_str().unwrap());
            // Introduce a conflicting index after preflight, before no-clobber publication.
            let blocker = dir.join("resume.realigned.bam.csi");
            for _ in 0..2000 {
                if root.join("source.json").exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(4)).await;
            }
            fs::write(&blocker, b"preserve").unwrap();
            let stopped = wait(&app, first).await;
            assert_eq!(
                stopped.state,
                JobState::Failed,
                "{:?} {:?}",
                stopped.stage,
                stopped.error_message
            );
            assert_eq!(fs::read(&blocker).unwrap(), b"preserve");
            assert!(!dir.join("resume.realigned.bam").exists());
            assert!(
                root.join("1.sha256").is_file(),
                "{:?} {:?}",
                stopped.stage,
                stopped.error_message
            );
            fs::remove_file(blocker).unwrap();
            app.stop().await;
            drop(app);
            app = App::start(config.clone()).await.unwrap();
            assert!(app.offline());
            let key = root.join("source.json");
            let original = fs::read(&key).unwrap();
            fs::write(&key, b"stale").unwrap();
            let retry = jobs::retry(&app, &stopped.id).await.unwrap();
            let conflict = wait(&app, retry).await;
            assert_eq!(conflict.error_code.as_deref(), Some("CONFLICT"));
            fs::write(&key, original).unwrap();
            fs::write(root.join("0.bam"), b"damaged").unwrap();
            let retry = jobs::retry(&app, &stopped.id).await.unwrap();
            let done = wait(&app, retry).await;
            assert_eq!(
                done.state,
                JobState::Completed,
                "{:?} {:?}",
                done.stage,
                done.error_message
            );
            let cp = &done.result.as_ref().unwrap()["checkpoint"];
            assert_eq!(cp["reused"], 1);
            assert_eq!(cp["total"], 2);
            assert_eq!(cp["cleaned"], true);
            assert!(!root.exists());
            done
        } else {
            run(&app, &req).await
        };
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
            let n = match name {
                "paired.bam" => 2,
                "resume.cram" => 4,
                _ => 1,
            };
            assert_eq!(result["mapped_reads"], n);
            assert_eq!(result["quality"]["before"]["primary"], n);
            assert_eq!(result["quality"]["after"]["mapped"], n);
            if name == "unmapped.bam" {
                assert_eq!(result["quality"]["before"]["mapped"], 0);
            }
            assert!((1..=2).contains(&result["resources"]["threads"].as_u64().unwrap()));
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

async fn exercise(app: &Arc<App>, req: &CreateJobRequest, seq: &str, digest: &str, dir: &Path, paired: bool) {
    use genome_core::model::WorkflowState;
    use genome_service::{genome, workflows};
    let id = req.file_id.clone().unwrap();
    let mut cfg = workflows::StartWorkflowRequest {
        file_id: id.clone(),
        template_id: genome::TEMPLATE.into(),
        reference_id: req.reference_id.clone(),
        ..Default::default()
    };
    let plan = genome::preview(app, &cfg).await.unwrap();
    assert_eq!(plan["steps"][1], "index");
    let window = || genome::Window {
        chrom: "old".into(),
        start: 91,
        end: 305,
        reference_id: req.reference_id.clone().unwrap(),
        gene_index: None,
        vcf_id: None,
    };
    assert!(genome::window(app, &id, window()).await.is_err());
    for mode in 0..=u8::from(paired) {
        if mode == 1 {
            cfg.target_reference_id = req.target_reference_id.clone();
            cfg.resumable = true;
            let dest = dir.join("wgs");
            fs::create_dir(&dest).unwrap();
            cfg.output_dir = Some(dest.to_string_lossy().to_string());
            assert!(workflows::start(app, cfg.clone()).await.is_err());
            cfg.confirm_realign = true;
        }
        let wf = workflows::start(app, cfg.clone()).await.unwrap();
        let mut prior = None;
        if paired && mode == 0 {
            // Cancel once the index is committed, then verify that it is not replaced.
            prior = tokio::time::timeout(Duration::from_secs(25), async {
                loop {
                    let w = workflows::get(app, &wf.id).await.unwrap();
                    if w.steps[1].state == WorkflowState::Completed {
                        break w.steps[1].job_id.clone();
                    }
                    assert_ne!(w.state, WorkflowState::Failed, "{:?}", w.error_message);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert!(prior.is_some());
            let stopped = workflows::cancel(app, &wf.id).await.unwrap();
            assert_eq!(stopped.state, WorkflowState::Cancelled);
            tokio::time::timeout(Duration::from_secs(15), async {
                while workflows::resume(app, &wf.id).await.is_err() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .unwrap();
        }
        let done = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let w = workflows::get(app, &wf.id).await.unwrap();
                if !matches!(w.state, WorkflowState::Running | WorkflowState::Pending) {
                    break w;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(done.state, WorkflowState::Completed, "{:?}", done.error_message);
        if prior.is_some() {
            assert_eq!(prior, done.steps[1].job_id);
        }
        let input = if mode == 1 {
            done.steps[1].output_file_id.as_ref().unwrap()
        } else {
            &id
        };
        for step in &done.steps[2..] {
            let j = jobs::get(app, step.job_id.as_deref().unwrap()).await.unwrap();
            assert_eq!(j.input_file_id.as_ref(), Some(input));
            let result = j.result.unwrap();
            if j.kind == JobKind::Stats {
                assert!(result["depth_bins"][0].as_u64().unwrap() > 0)
            }
            if j.kind == JobKind::Coverage {
                assert_eq!(result["rows"][0]["name"], if mode == 0 { "old" } else { "new" });
                assert_eq!(result["rows"][0]["cov_bases"], if paired { 300 } else { 150 });
            }
        }
    }
    let frame = genome::window(app, &id, window()).await.unwrap();
    assert_eq!(frame["reads"], 1);
    assert_eq!(frame["locus"], "old:91-305");
    let mut bad = window();
    bad.end = 50000;
    assert!(genome::window(app, &id, bad).await.is_err());
    let mut wrong = window();
    wrong.reference_id = req.target_reference_id.clone().unwrap();
    assert!(genome::window(app, &id, wrong).await.is_err());
    if paired {
        let bcf = genome_service::vcf::engine(app).await.unwrap();
        let v = dir.join("example.vcf");
        let gz = dir.join("example.vcf.gz");
        fs::write(&v,format!("##fileformat=VCFv4.2\n##contig=<ID=old,length=2000,md5={digest}>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nold\t151\tsecret\t{}\tAC\t60\tPASS\t.\n",&seq[150..151])).unwrap();
        assert!(Command::new(&bcf)
            .args(["view", "-Oz", "-o"])
            .arg(&gz)
            .arg(&v)
            .status()
            .unwrap()
            .success());
        assert!(Command::new(&bcf)
            .args(["index", "-t"])
            .arg(&gz)
            .status()
            .unwrap()
            .success());
        let file = files::register(app, &gz.to_string_lossy(), true).await.unwrap();
        let mut q = window();
        q.vcf_id = Some(file.id);
        let view = genome::window(app, &id, q).await.unwrap();
        assert_eq!(view["variants"]["features"][0]["start"], 150);
        assert!(!view.to_string().contains("secret"));
    }
}
