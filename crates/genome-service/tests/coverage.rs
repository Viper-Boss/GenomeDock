// SPDX-License-Identifier: AGPL-3.0-only
//! Real samtools and bcftools, synthetic data only. Missing engines fail the tests.
use genome_core::{model::JobState, ErrorCode};
use genome_service::{
    config::{AppConfig, Mode},
    files,
    genome::{
        coverage::{contigs, inspect, options, Region},
        personal::{handle, Request},
    },
    jobs, references, vcf, App,
};
use md5::{Digest, Md5};
use serde_json::json;
use std::{
    fs,
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, SystemTime},
};

async fn reference(app: &Arc<App>, path: &Path, seq: &str) -> String {
    fs::write(path, format!(">chr1\r\n{seq}\r\n>chr2\r\nTGCA\r\n")).unwrap();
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
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let j = jobs::get(app, &job.id).await.unwrap();
            if j.state.is_terminal() {
                assert_eq!(j.state, JobState::Completed, "{:?}", j.error_message);
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    reference.id
}

async fn offline_app(root: &Path) -> Arc<App> {
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: root.join("private"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    })
    .await
    .unwrap();
    app.set_offline(true).await.unwrap();
    app
}

#[tokio::test]
async fn checked_local_indexes() {
    let tmp = tempfile::tempdir().unwrap();
    let app = offline_app(tmp.path()).await;
    let dir = &app.cfg.public_dir;
    let fasta = dir.join("test ref.fa");
    let seq = "ACGTACGT";
    let rid = reference(&app, &fasta, seq).await;
    let bcf = vcf::engine(&app).await.expect("bcftools required");
    let plain = dir.join("sample.vcf");
    let vcf = dir.join("sample #1.vcf.gz");
    fs::write(
        &plain,
        format!(
            "##fileformat=VCFv4.2\n\
        ##contig=<ID=chr1,length=8,md5={}>\n\
        ##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n\
        #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tSYNTHETIC\n\
        chr1\t1\t.\tA\tG\t50\tPASS\t.\tGT\t0/1\n",
            hex::encode(Md5::digest(seq))
        ),
    )
    .unwrap();
    assert!(Command::new(&bcf)
        .args(["view", "-Oz", "-o"])
        .arg(&vcf)
        .arg(&plain)
        .status()
        .unwrap()
        .success());
    for flag in ["-t", "-c"] {
        assert!(Command::new(&bcf)
            .args(["index", flag])
            .arg(&vcf)
            .status()
            .unwrap()
            .success());
    }
    let f = files::register(&app, &vcf.to_string_lossy(), true).await.unwrap();
    assert!(options(&app).await.unwrap()["files"].as_array().unwrap().is_empty());
    assert!(contigs(&app, &f.id).await.is_err());
    let profile = handle(
        &app,
        Request::Create {
            alias: "Synthetic".into(),
            vcf: f.id,
            reference_id: rid,
            consent: true,
        },
    )
    .await
    .unwrap();
    let open = || {
        handle(
            &app,
            Request::Open {
                id: profile["id"].as_str().unwrap().into(),
            },
        )
    };
    open().await.unwrap();
    for path in [
        vcf.with_extension("gz.csi"),
        vcf.with_extension("gz.tbi"),
        fasta.with_extension("fa.fai"),
    ] {
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, []).unwrap();
        assert_eq!(open().await.unwrap_err().code, ErrorCode::ReferenceMismatch);
        fs::write(&path, bytes).unwrap();
        open().await.unwrap();
    }
    #[cfg(unix)]
    {
        let csi = vcf.with_extension("gz.csi");
        let moved = tmp.path().join("out-of-scope.csi");
        fs::rename(&csi, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &csi).unwrap();
        assert_eq!(open().await.unwrap_err().code, ErrorCode::ReferenceMismatch);
    }
    app.stop().await;
}

#[tokio::test]
async fn offline_bam_and_cram_depth() {
    let tmp = tempfile::tempdir().unwrap();
    let app = offline_app(tmp.path()).await;
    let dir = &app.cfg.public_dir;
    let samtools = app.tools().await.expect("samtools required").samtools;
    let fasta = dir.join("source.fa");
    let bases = "ACGTACGTACGTACGTACGT";
    let rid = reference(&app, &fasta, bases).await;
    let wrong = reference(&app, &dir.join("wrong.fa"), "TCGTACGTACGTACGTACGT").await;
    let source = fs::read(&fasta).unwrap();
    let sam = dir.join("private.sam");
    let mut text = format!(
        "@HD\tVN:1.6\tSO:coordinate\n\
         @SQ\tSN:chr1\tLN:20\tM5:{}\n\
         @SQ\tSN:chr2\tLN:4\tM5:{}\n\
         @RG\tID:secret\tSM:PRIVATE_SAMPLE\n\
         PRIVATE_READ\t0\tchr1\t2\t60\t4M\t*\t0\t0\tCGTA\tIIII\n",
        hex::encode(Md5::digest(bases)),
        hex::encode(Md5::digest("TGCA"))
    );
    for flag in [256, 512, 1024, 2048] {
        text.push_str(&format!("skip{flag}\t{flag}\tchr1\t2\t30\t4M\t*\t0\t0\tCGTA\tIIII\n"));
    }
    text.push_str(
        "read2\t0\tchr1\t3\t60\t3M1D2M\t*\t0\t0\tGTAGT\tIIIII\n\
                   read3\t0\tchr1\t8\t60\t1M1N1M\t*\t0\t0\tTC\tII\n",
    );
    fs::write(&sam, &text).unwrap();
    let query = |start, end, threshold| Region {
        reference_id: rid.clone(),
        chrom: "chr1".into(),
        start,
        end,
        threshold,
    };
    for (ext, out) in [("bam", "-b"), ("cram", "-C")] {
        let data = dir.join(format!("private.{ext}"));
        assert!(Command::new(&samtools)
            .args(["view", out, "-T"])
            .arg(&fasta)
            .arg("-o")
            .arg(&data)
            .arg(&sam)
            .status()
            .unwrap()
            .success());
        let original = fs::read(&data).unwrap();
        let f = files::register(&app, &data.to_string_lossy(), true).await.unwrap();
        let menu = options(&app).await.unwrap();
        assert!(menu["files"].as_array().unwrap().iter().any(|item| item["id"] == f.id));
        assert!(menu["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == rid));
        for key in ["PRIVATE_", "secret", "header", "path", "stats_json", "uri", "sha256"] {
            assert!(!menu.to_string().contains(key));
        }
        assert_eq!(
            contigs(&app, &f.id).await.unwrap(),
            json!({"sample_scope":"single","sequences":[
                {"name":"chr1","length":20},{"name":"chr2","length":4}
            ]})
        );
        let check = |q| inspect(&app, &f.id, q);
        assert_eq!(check(query(1, 10, 2)).await.unwrap_err().code, ErrorCode::IndexRequired);
        assert!(Command::new(&samtools)
            .arg("index")
            .arg(&data)
            .status()
            .unwrap()
            .success());
        let index = files::find_index(&data, f.format).unwrap();
        let idx = fs::read(&index).unwrap();
        let window = || genome_service::genome::Window {
            chrom: "chr1".into(),
            start: 1,
            end: 10,
            reference_id: rid.clone(),
            vcf_id: None,
            gene_index: None,
        };
        let frame = genome_service::genome::window(&app, &f.id, window()).await.unwrap();
        assert_eq!(frame["reads"], 3);
        assert!(frame["bam"].as_str().unwrap().starts_with("H4s"));
        assert!(!frame.to_string().contains("PRIVATE_"));
        assert!(!fs::read_dir(app.cfg.private_dir()).unwrap().any(|x| x
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".igv-window-")));
        let a = check(query(1, 10, 2)).await.unwrap();
        assert_eq!(a["depths"], json!([0, 1, 2, 2, 2, 0, 1, 2, 0, 1]));
        assert_eq!(a["min_depth"], 0);
        assert_eq!(a["max_depth"], 2);
        assert_eq!(a["mean_depth"], 1.1);
        assert_eq!(a["zero_bases"], 3);
        assert_eq!(a["low_bases"], 6);
        assert_eq!(a["longest_gap"], 2);
        assert_eq!(a["gap_count"], 3);
        for (i, start) in [1, 6, 9].into_iter().enumerate() {
            assert_eq!(
                a["gaps"][i],
                json!({"start":start,"end":start+1,"length":2,"min_depth":0,"mean_depth":0.5,"zero_bases":1})
            );
        }
        for token in ["PRIVATE_", "private.", "secret", &f.id, &rid] {
            assert!(!a.to_string().contains(token));
        }
        let empty = check(Region {
            chrom: "chr2".into(),
            ..query(2, 4, 1)
        })
        .await
        .unwrap();
        assert_eq!(empty["depths"], json!([0, 0, 0]));
        assert_eq!(empty["longest_gap"], 3);
        assert_eq!(empty["gaps"][0]["start"], 2);
        assert_eq!(check(query(3, 3, 2)).await.unwrap()["gap_count"], 0);
        assert_eq!(
            check(Region {
                reference_id: wrong.clone(),
                ..query(1, 1, 1)
            })
            .await
            .unwrap_err()
            .code,
            ErrorCode::ReferenceMismatch
        );
        for q in [
            query(0, 1, 2),
            query(3, 2, 1),
            query(1, 20001, 1),
            query(1, 1, 0),
            query(1, 1, 1001),
            Region {
                chrom: "chr1:2".into(),
                ..query(1, 1, 2)
            },
        ] {
            assert_eq!(check(q).await.unwrap_err().code, ErrorCode::InvalidInput);
        }
        assert_eq!(fs::read(&data).unwrap(), original);
        assert_eq!(fs::read(&index).unwrap(), idx);
        if ext == "bam" {
            let multi = dir.join("multi.bam");
            let multisam = dir.join("multi.sam");
            fs::write(
                &multisam,
                text.replace("@RG\t", "@RG\tID:second\tSM:PRIVATE_OTHER\n@RG\t"),
            )
            .unwrap();
            assert!(Command::new(&samtools)
                .args(["view", "-b", "-o"])
                .arg(&multi)
                .arg(&multisam)
                .status()
                .unwrap()
                .success());
            assert!(Command::new(&samtools)
                .arg("index")
                .arg(&multi)
                .status()
                .unwrap()
                .success());
            let m = files::register(&app, &multi.to_string_lossy(), true).await.unwrap();
            assert_eq!(
                contigs(&app, &m.id).await.unwrap(),
                json!({"sample_scope":"multiple","sequences":[]})
            );
            let err = inspect(&app, &m.id, query(1, 4, 1)).await.unwrap_err();
            assert_eq!(err.code, ErrorCode::FormatUnsupported);
            assert!(!serde_json::to_string(&err).unwrap().contains("PRIVATE_"));
            // A stale registration claims only one label. The live header
            // must prevent returning pooled depth even with a direct request.
            let stale = serde_json::to_string(&f.header).unwrap();
            app.db
                .with(|db| {
                    db.execute("UPDATE files SET header_json=?1 WHERE id=?2", [&stale, &m.id])
                        .unwrap();
                    Ok(())
                })
                .unwrap();
            assert_eq!(
                inspect(&app, &m.id, query(1, 4, 1)).await.unwrap_err().code,
                ErrorCode::Conflict
            );

            // Model an older registration outside today's authorized roots.
            let revoked = tmp.path().join("REVOKED.bam");
            app.db
                .with(|db| {
                    db.execute(
                        "UPDATE files SET canonical_path=?1 WHERE id=?2",
                        [revoked.to_str().unwrap(), &m.id],
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            assert!(!options(&app).await.unwrap().to_string().contains(&m.id));
            let err = contigs(&app, &m.id).await.unwrap_err();
            assert_eq!(err.code, ErrorCode::PathForbidden);
            assert!(err.detail.is_none());
        }
        if ext == "cram" {
            // Reject a remote UR in the header before attempting any regional read.
            let header = dir.join("uri.sam");
            let updated = text
                .lines()
                .take_while(|s| s.starts_with('@'))
                .map(|s| {
                    if s.starts_with("@SQ\t") {
                        format!("{s}\tUR:https://example.invalid/ref.fa\n")
                    } else {
                        format!("{s}\n")
                    }
                })
                .collect::<String>();
            fs::write(&header, updated).unwrap();
            let remote = dir.join("uri.cram");
            let rewritten = Command::new(&samtools)
                .args(["reheader", "-P"])
                .arg(&header)
                .arg(&data)
                .output()
                .unwrap();
            assert!(rewritten.status.success());
            fs::write(&remote, rewritten.stdout).unwrap();
            assert!(Command::new(&samtools)
                .arg("index")
                .arg(&remote)
                .status()
                .unwrap()
                .success());
            let file = files::register(&app, &remote.to_string_lossy(), true).await.unwrap();
            assert_eq!(
                genome_service::genome::window(&app, &file.id, window())
                    .await
                    .unwrap_err()
                    .code,
                ErrorCode::PathForbidden
            );
            assert_eq!(
                inspect(&app, &file.id, query(1, 1, 1)).await.unwrap_err().code,
                ErrorCode::PathForbidden
            );
        }
        // Only the synthetic index is modified, after checking read-only behavior.
        fs::File::options()
            .write(true)
            .open(&index)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .unwrap();
        assert_eq!(check(query(1, 1, 1)).await.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(
            genome_service::genome::window(&app, &f.id, window())
                .await
                .unwrap_err()
                .code,
            ErrorCode::Conflict
        );
        fs::write(&index, b"not an index").unwrap();
        assert!(check(query(1, 1, 1)).await.is_err());
    }
    assert_eq!(fs::read(&fasta).unwrap(), source);
    assert_eq!(fs::read_to_string(&sam).unwrap(), text);
    app.stop().await;
}
