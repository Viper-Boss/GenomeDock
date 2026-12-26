// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

#[test]
fn requires_unambiguous_primary_sequence() {
    let mut row = ContigDigest {
        name: "chr9".into(),
        length: 138394717,
        md5: "6c198acf68b5af7b9d676dfdd531b5de".into(),
    };
    assert_eq!(chromosome(std::slice::from_ref(&row), "GRCh38", "9"), Some("chr9"));
    assert_eq!(chromosome(std::slice::from_ref(&row), "GRCh37", "9"), None);
    let original = row.clone();
    row.name = "9".into();
    assert_eq!(chromosome(std::slice::from_ref(&row), "GRCh38", "9"), Some("9"));
    assert_eq!(chromosome(&[original, row.clone()], "GRCh38", "9"), None);
    row.md5 = "0".repeat(32);
    assert_eq!(chromosome(&[row], "GRCh38", "9"), None);
}

#[test]
fn no_inference_from_missing_filtered_ambiguous_or_partial_records() {
    let site = &EYE_SITES[0];
    let line = "chr15\t28120472\trs12913832\tA\tG\t30\tPASS\tDP=50\tGT:GQ:DP\t1|0:30:10\n";
    let report = |s: &str| {
        describe(
            site,
            "chr15",
            site.pos[1],
            evaluate(s.as_bytes(), site, "chr15", site.pos[1]),
        )
    };
    assert_eq!(report(line)["genotype"], "A/G");
    assert_eq!(report(&line.replace("1|0", "0/0"))["genotype"], "A/A");
    assert_eq!(report(&line.replace("1|0", "1/1"))["genotype"], "G/G");
    for (s, expected) in [
        ("".into(), "missing"),
        (line.repeat(2), "duplicate"),
        (line.replace("1|0", "1|."), "genotype"),
        (line.replace("1|0", "1"), "genotype"),
        (line.replace("1|0", "2/0"), "genotype"),
        (line.replace("1|0", "0/1/0"), "genotype"),
        (line.replace("A\tG", "A\tG,C"), "mismatch"),
        (line.replace("A\tG", "G\tA"), "mismatch"),
        (line.replace("rs12913832", "rs5"), "mismatch"),
        (line.replace("28120472", "28120473"), "mismatch"),
        (line.replace("PASS", "."), "quality"),
        (line.replace("30\tPASS", "NaN\tPASS"), "quality"),
        (line.replace("30\tPASS", "29\tPASS"), "quality"),
        (line.replace(":30:", ":29:"), "quality"),
        (line.replace(":10", ":9"), "quality"),
        (line.replace(":10", ":."), "quality"),
        (line.replace(":DP", "").replace(":10", ""), "quality"),
        (line.replace(":GQ", "").replace(":30:", ":"), "quality"),
        (line.replace(":DP", ":DP:FT").replace(":10", ":10:Low"), "quality"),
    ] {
        let row = report(&s);
        assert_eq!(row["status"], expected);
        for key in ["genotype", "dp", "gq", "qual"] {
            assert!(row[key].is_null());
        }
        assert_eq!(row["summary_zh"], "");
    }
}

#[tokio::test]
async fn reads_synthetic_indexed_sites_with_bcftools() {
    use sha2::{Digest, Sha256};
    use std::fs;
    use tokio::process::Command;
    let Some((engine, _)) = genome_tools::engine::locate("bcftools", &[]) else {
        assert!(std::env::var_os("CI").is_none(), "CI must install BCFtools");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("synthetic.vcf.gz");
    let input = tmp.path().join("synthetic.vcf");
    fs::write(
        &input,
        concat!(
            "##fileformat=VCFv4.2\n##contig=<ID=chr16,length=100>\n",
            "##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n",
            "##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Quality\">\n",
            "##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n",
            "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic\n",
            "chr16\t1\t.\tC\tT\t60\tPASS\t.\tGT:DP:GQ\t0/1:25:42\n",
            "chr16\t2\t.\tC\tT\t60\tPASS\t.\tGT\t0/1\n",
            "chr16\t3\t.\tC\tT\t60\tPASS\t.\tGT:DP:GQ\t0/1:25:42\n",
            "chr16\t3\t.\tC\tA\t60\tPASS\t.\tGT:DP:GQ\t0/1:25:42\n",
        ),
    )
    .unwrap();
    assert!(Command::new(&engine)
        .args(["view", "-Oz", "-o"])
        .arg(&path)
        .arg(&input)
        .status()
        .await
        .unwrap()
        .success());
    assert!(Command::new(&engine)
        .arg("index")
        .arg(&path)
        .status()
        .await
        .unwrap()
        .success());
    let before = Sha256::digest(fs::read(&path).unwrap());
    for (pos, status) in [(1, "called"), (2, "quality"), (3, "duplicate"), (4, "missing")] {
        let cmd = view(&engine, &path, &format!("chr16:{pos}-{pos}"));
        let out = Command::new(cmd.program).args(cmd.args).output().await.unwrap();
        assert!(out.status.success());
        let site = &HAIR_SITES[0];
        let row = describe(site, "chr16", pos, evaluate(&out.stdout, site, "chr16", pos));
        assert_eq!(row["status"], status);
        if pos == 1 {
            assert_eq!(row["genotype"], "C/T");
            assert_eq!(row["dp"], 25);
            assert_eq!(row["gq"], 42);
        }
    }
    assert_eq!(before, Sha256::digest(fs::read(&path).unwrap()));
}

#[test]
fn abo_forward_insertion_is_not_the_deletion() {
    let site = &BLOOD_SITES[2];
    for (gt, expected) in [("0/0", "T/T"), ("0/1", "T/TC"), ("1/1", "TC/TC")] {
        let line = format!("chr9\t133257521\trs8176719\tT\tTC\t60\tPASS\t.\tGT:DP:GQ\t{gt}:25:40\n");
        let call = evaluate(line.as_bytes(), site, "chr9", site.pos[1]);
        assert_eq!(describe(site, "chr9", site.pos[1], call)["genotype"], expected);
    }
}
