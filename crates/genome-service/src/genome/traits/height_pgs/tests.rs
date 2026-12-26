// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

#[test]
fn pinned_catalog_files_when_supplied() {
    let Some(dir) = std::env::var_os("GD_TEST_PGS") else {
        return;
    };
    for file in MODELS {
        let path = Path::new(&dir).join(format!("{}.txt.gz", file.id));
        let m = panel(file.id).unwrap();
        let markers = load(&path, m).unwrap();
        assert_eq!(markers.len(), m.variants - m.zero);
        let mut score = Score::default();
        for site in markers {
            score.add(site.beta, Ok(1));
        }
        let result = score.finish(m).unwrap();
        assert_eq!(result["weight_coverage"], 1.);
        let expected = if m.variants == 251 { 14.296 } else { -0.5534470050314996 };
        assert!((result["score"].as_f64().unwrap() - expected).abs() < 1e-10);
    }
}

fn synthetic() -> [Marker; 3] {
    [
        marker("rs11\t1\t2\tA\tC\t-0.5\t.", None).unwrap(),
        marker("rs12\t1\t3\tG\t0.25", Some(b'C')).unwrap(),
        marker("\t1\t5\tA\tC\t5e-1\t.", None).unwrap(),
    ]
}
fn report(s: &Score) -> Value {
    let mut m = panel("PGS002748").unwrap();
    m.variants = 3;
    s.finish(m).unwrap()
}
const FA: &[u8] = b">1:2-2\nA\n>1:3-3\nc\n>1:5-5\nC\n";
const ROWS: &str = concat!(
    "1\t2\trs11\tA\tC\t60\tPASS\t.\tGT:DP:GQ\t0/0:20:40\n",
    "1\t3\trs12\tC\tG\t60\tPASS\t.\tGT:DP:GQ\t1|1:20:40\n",
    "1\t5\t.\tC\tA\t60\tPASS\t.\tGT:DP:GQ\t1/0:20:40\n"
);

#[test]
fn call_orientation_quality_overlap_and_bounds() {
    let run = |data: &str| {
        let mut score = Score::default();
        score_chunk(&mut score, &synthetic(), "1", FA, data.as_bytes()).unwrap();
        report(&score)
    };
    let full = run(ROWS);
    assert_eq!(full["called"], 3);
    assert_eq!(full["score"], 0.);
    assert_eq!(full["min_score"], full["max_score"]);
    assert_eq!(run(&ROWS.replace("0/0", "1/1"))["score"], 1.);
    let none = run("");
    assert_eq!(none["missing"], 3);
    assert_eq!(none["min_score"], -1.);
    assert_eq!(none["max_score"], 1.5);
    assert_eq!(none["weight_coverage"], 0.);
    assert!(none["score"].is_null());
    let partial = run(ROWS.split_once('\n').unwrap().1);
    assert_eq!(partial["min_score"], 0.);
    assert_eq!(partial["max_score"], 1.);
    assert_eq!(partial["weight_coverage"], 0.6);
    for (bad, status, n) in [
        (ROWS.replace("rs11", "rs13"), "mismatch", 1),
        (ROWS.replace("\tA\tC", "\tA\tG"), "mismatch", 1),
        (ROWS.replace("\tA\tC", "\tA\tC,T"), "mismatch", 1),
        (ROWS.replace("0/0", "./0"), "genotype", 1),
        (ROWS.replace("0/0:20", "0/0:9"), "quality", 1),
        (ROWS.repeat(2), "duplicate", 3),
        (
            format!("1\t1\t.\tA\t<DEL>\t60\tPASS\tEND=3\tGT\t0/1\n{ROWS}"),
            "duplicate",
            2,
        ),
        (format!("1\t1\t.\tAAC\tA\t60\tPASS\t.\tGT\t0/1\n{ROWS}"), "duplicate", 2),
    ] {
        let value = run(&bad);
        assert_eq!(value[status], n);
        assert!(value["score"].is_null());
    }
    assert!(score_chunk(&mut Score::default(), &synthetic(), "1", &FA[1..], ROWS.as_bytes()).is_err());
}

#[test]
fn strict_pins_and_opt_in() {
    use crate::genome::personal::Request;
    let path = tempfile::NamedTempFile::new().unwrap();
    let model = panel("PGS002748").unwrap();
    assert!(load(path.path(), model).is_err());
    std::fs::write(path.path(), vec![0u8; model.file.size]).unwrap();
    assert!(load(path.path(), model).is_err());
    assert!(panel("../model").is_err());
    assert!(marker("rs11\t1\t2\tA\tC\tNaN\t.", None).is_none());
    let req = json!({"action":"height_pgs","id":"p","model":"PGS002748","research_only":true,"consent":true});
    assert!(matches!(
        serde_json::from_value(req.clone()),
        Ok(Request::HeightPgs { .. })
    ));
    for key in ["model", "id", "research_only", "consent"] {
        let mut missing = req.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Request>(missing).is_err());
    }
}

#[test]
fn real_tools_batch_synthetic_sites() {
    use std::{fs, process::Command};
    let (Some((engine, _)), Some((sam, _))) = (
        genome_tools::engine::locate("bcftools", &[]),
        genome_tools::engine::locate("samtools", &[]),
    ) else {
        assert!(
            std::env::var_os("CI").is_none(),
            "CI must install SAMtools and BCFtools"
        );
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let fasta = tmp.path().join("synthetic.fa");
    fs::write(&fasta, ">1\nAACAC\n").unwrap();
    assert!(Command::new(&sam).arg("faidx").arg(&fasta).status().unwrap().success());
    let input = tmp.path().join("synthetic.vcf");
    let path = tmp.path().join("synthetic.vcf.gz");
    let header = concat!(
        "##fileformat=VCFv4.2\n##contig=<ID=1,length=5>\n",
        "##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n",
        "##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n",
        "##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Quality\">\n",
        "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic\n"
    );
    fs::write(&input, format!("{header}{ROWS}")).unwrap();
    assert!(Command::new(&engine)
        .args(["view", "-Oz", "-o"])
        .arg(&path)
        .arg(input)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(&engine)
        .arg("index")
        .arg(&path)
        .status()
        .unwrap()
        .success());
    let initial = fs::read(&path).unwrap();
    let (regions, tsv) = targets(tmp.path(), "1", &synthetic()).unwrap();
    let fa = Command::new(&sam)
        .args(["faidx", "-r"])
        .arg(regions.path())
        .arg(fasta)
        .output()
        .unwrap();
    for n in [3, 256] {
        let mut batch = synthetic().to_vec();
        batch.resize(n, synthetic()[2]);
        let cmd = command(&engine, &path, "1", &batch, tsv.path());
        let vcf = Command::new(cmd.program).args(cmd.args).output().unwrap();
        assert!(fa.status.success() && vcf.status.success());
        let mut s = Score::default();
        score_chunk(&mut s, &synthetic(), "1", &fa.stdout, &vcf.stdout).unwrap();
        assert_eq!(report(&s)["score"], 0.);
    }
    assert_eq!(fs::read(path).unwrap(), initial);
}

#[test]
fn compressed_parser_rejects_duplicate_coordinates_and_wrong_build() {
    let mut m = panel("PGS002803").unwrap();
    m.variants = 3;
    m.zero = 1;
    let data = concat!(
        "#pgs_id=PGS002803\n#genome_build=hg19\n#weight_type=beta\n",
        "rs1\t1\t1\tA\tG\t0.0\t.\n",
        "rs2\t1\t2\tG\tC\t-0.00234\t.\n",
        "\t1\t3\tA\tT\t1e-9\t.\n"
    );
    let read = |source: &str| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(source.as_bytes()).unwrap();
        parse(&encoder.finish().unwrap(), m)
    };
    let sites = read(data).unwrap();
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[1].rs, 0);
    assert_eq!(sites[1].beta, 1e-9);
    for bad in [
        data.replace("hg19", "GRCh38"),
        data.replace("\t3\t", "\t2\t"),
        data.replace("0.0\t", "0.5\t"),
        data.replace("PGS002803", "PGS002748"),
    ] {
        assert!(read(&bad).is_err());
    }
}
