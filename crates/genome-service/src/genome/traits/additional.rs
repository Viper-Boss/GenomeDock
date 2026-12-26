// SPDX-License-Identifier: AGPL-3.0-only
//! Qualitative human trait associations. All query sites are forward-strand,
//! 1-based Ensembl primary placements for GRCh37 and GRCh38, respectively.
//! Other reported ALTs are outside the cited studies and not interpreted.

use super::{Site, Value};
use serde_json::json;

pub(super) const TEXTURE: [Site; 2] = [
    Site {
        rs: "rs3827760",
        gene: "EDAR",
        chr: "2",
        pos: [109513601, 108897145],
        reference: "A",
        alt: "G",
        zh: "正链 G 对应研究中的 1540C。日本、泰国 Thai-Mai 和印度尼西亚样本中，研究者比较了发丝横截面积。",
        en: "Forward G corresponds to 1540C. Researchers compared hair cross-sectional area in Japanese, Thai-Mai and Indonesian samples.",
        source: "https://pubmed.ncbi.nlm.nih.gov/18704500/",
    },
    Site {
        rs: "rs11803731",
        gene: "TCHH",
        chr: "1",
        pos: [152083325, 152110849],
        reference: "A",
        alt: "T",
        zh: "澳大利亚的三组欧洲血统人群研究比较了直发、波浪发和卷发。这个区域只解释了部分差异。",
        en: "Three Australian samples of European ancestry were studied for straight, wavy and curly hair. This region explained only part of the variation.",
        source: "https://pmc.ncbi.nlm.nih.gov/articles/PMC2775823/",
    },
];

pub(super) const EARWAX: [Site; 1] = [Site {
    rs: "rs17822931",
    gene: "ABCC11",
    chr: "16",
    pos: [48258198, 48224287],
    reference: "C",
    alt: "T",
    zh: "研究使用基因转录方向的 538G>A，正链 VCF 对应 C>T。两种写法中的字母互补。",
    en: "The study reports 538G>A on the transcript strand. The corresponding forward-strand VCF alleles are C>T.",
    source: "https://pubmed.ncbi.nlm.nih.gov/16444273/",
}];

pub(super) const LACTOSE: [Site; 1] = [Site {
    rs: "rs4988235",
    gene: "MCM6",
    chr: "2",
    pos: [136608646, 135851076],
    reference: "G",
    alt: "A",
    zh: "这个位点位于 MCM6 内调节 LCT 表达的区域。正链 A 对应芬兰家系等研究中的 −13910 T。",
    en: "This site lies within an LCT regulatory region in MCM6. Forward A corresponds to −13910 T in studies including Finnish families.",
    source: "https://pubmed.ncbi.nlm.nih.gov/11788828/",
}];

pub(super) const HEIGHT: [Site; 1] = [Site {
    rs: "rs1042725",
    gene: "HMGA2",
    chr: "12",
    pos: [66358347, 65964567],
    reference: "C",
    alt: "T",
    zh: "在欧洲人群研究中，C 与略高的平均身高相关。研究估计这个位点只解释了样本中约 0.3% 的身高差异。",
    en: "In European cohorts, C was associated with slightly greater mean height. This site explained about 0.3% of height variation in the study.",
    source: "https://pubmed.ncbi.nlm.nih.gov/17767157/",
}];

// Table 2 reports genotype groups separately, without a combined predictor.
const PIGMENTATION: &str = "https://pmc.ncbi.nlm.nih.gov/articles/PMC4014568/";
pub(super) const SKIN: [Site; 2] = [
    Site {
        rs: "rs1426654",
        gene: "SLC24A5",
        chr: "15",
        pos: [48426484, 48134287],
        reference: "A",
        alt: "G",
        zh: "在巴西的两组样本中，这个位点的 G 与较高的皮肤黑色素指数相关。研究测量的是皮肤色素水平。",
        en: "In two Brazilian samples, G at this site was associated with a higher skin melanin index, a measure of pigmentation.",
        source: PIGMENTATION,
    },
    Site {
        rs: "rs16891982",
        gene: "SLC45A2",
        chr: "5",
        pos: [33951693, 33951588],
        reference: "C",
        alt: "G",
        zh: "在同一项巴西研究中，这个位点的 C 与较高的皮肤黑色素指数相关。这里的 C 是参考等位基因。",
        en: "In the same Brazilian study, C was associated with a higher skin melanin index. C is the reference allele at this site.",
        source: PIGMENTATION,
    },
];

// Forward alleles cross-checked against Ensembl VEP. Mature enzyme numbering
// in the papers (487 and 47) differs from precursor numbering (504 and 48).
pub(super) const ALCOHOL: [Site; 2] = [
    Site {
        rs: "rs671",
        gene: "ALDH2",
        chr: "12",
        pos: [112241766, 111803962],
        reference: "G",
        alt: "A",
        zh: "ALDH2 参与清除乙醛。人肝组织研究中，带有 A（Lys504）的样本表现出较低的酶活性。",
        en: "ALDH2 helps clear acetaldehyde. Human liver samples carrying A (Lys504) showed lower enzyme activity.",
        source: "https://pubmed.ncbi.nlm.nih.gov/23909789/",
    },
    Site {
        rs: "rs1229984",
        gene: "ADH1B",
        chr: "4",
        pos: [100239319, 99318162],
        reference: "T",
        alt: "C",
        zh: "ADH1B 参与把乙醇转为乙醛。体外实验中，T 对应的 His48 型酶比 C 对应的 Arg48 型酶有更高的乙醇氧化最大速率。",
        en: "ADH1B helps convert ethanol to acetaldehyde. In vitro, the His48 enzyme (T) had a higher maximum ethanol oxidation rate than the Arg48 enzyme (C).",
        source: "https://pubmed.ncbi.nlm.nih.gov/3885259/",
    },
];

type Summary = (&'static str, &'static str);

// Consume only the in-process output of describe() after sample QC. In
// particular, absent variants in a variants-only VCF are never REF calls.
pub(super) fn dosages<const N: usize>(rows: &[Value], sites: &[Site; N]) -> Result<[u8; N], &'static str> {
    let mut result = [0; N];
    let mut build = None;
    if rows.len() > N {
        return Err("conflict");
    }
    for (site, count) in sites.iter().zip(&mut result) {
        let mut matches = rows.iter().filter(|r| r["rs"] == site.rs);
        let row = matches.next().ok_or("insufficient")?;
        if matches.next().is_some() || matches!(row["status"].as_str(), Some("duplicate" | "mismatch")) {
            return Err("conflict");
        }
        if row["status"] != "called" {
            return Err("insufficient");
        }
        let chr = row["chr"].as_str().ok_or("conflict")?;
        let index = site.pos.iter().position(|&p| row["pos"] == p).ok_or("conflict")?;
        if build.replace(index).is_some_and(|other| other != index)
            || chr.strip_prefix("chr").unwrap_or(chr) != site.chr
            || row["gene"] != site.gene
            || row["reference"] != site.reference
            || row["alt"] != site.alt
        {
            return Err("conflict");
        }
        let (a, b) = row["genotype"]
            .as_str()
            .and_then(|g| g.split_once('/'))
            .ok_or("insufficient")?;
        for allele in [a, b] {
            if allele == site.alt {
                *count += 1;
            } else if allele != site.reference {
                return Err("conflict");
            }
        }
    }
    Ok(result)
}

// Thickness and curvature are distinct, population-dependent associations.
// EDAR direction: Fujimoto et al. <https://pubmed.ncbi.nlm.nih.gov/18065779/>.
// TCHH direction: Medland et al., Table 3 and Figure 1 (see site above).
fn texture([edar, tchh]: [u8; 2]) -> Summary {
    match (edar > 0, tchh > 0) {
        (true, true) => (
            "同时观察到亚洲研究中与发丝较粗相关的标记和欧洲血统研究中与直发相关的标记。两项来自不同人群，不能合并预测个人发质。",
            "Both markers were observed, one linked to thicker strands in Asian samples and one to straighter hair in European-ancestry samples. They cannot be combined to predict personal hair texture.",
        ),
        (true, false) => (
            "观察到亚洲研究中与发丝较粗相关的标记。缺少所查的直发相关等位基因，不能反推卷发。",
            "The marker linked to thicker strands in Asian samples was observed. Absence of the tested straight-hair allele does not imply curly hair.",
        ),
        (false, true) => (
            "观察到欧洲血统研究中与直发相关的标记。缺少所查的粗发相关等位基因，不能反推发丝较细。",
            "The marker linked to straighter hair in European-ancestry samples was observed. Absence of the tested thickness allele does not imply fine hair.",
        ),
        (false, false) => (
            "两处均有明确记录，未观察到所查的粗发或直发相关等位基因。其他基因和环境也会影响发质，不能反推细发或卷发。",
            "Both sites were called without the tested thickness or straightness alleles. Other genes and environment also matter. Fine or curly hair cannot be inferred.",
        ),
    }
}

fn earwax([t]: [u8; 1]) -> Summary {
    if t == 2 {
        (
            "更符合干型耳垢的常见遗传模式。单个位点未覆盖罕见缺失，实际类型仍可能不同。",
            "The common genetic pattern favours dry earwax. Rare deletions are outside this single-site check, so the observed type may differ.",
        )
    } else {
        (
            "更符合湿型耳垢的常见遗传模式。单个位点未覆盖罕见缺失，实际类型仍可能不同。",
            "The common genetic pattern favours wet earwax. Rare deletions are outside this single-site check, so the observed type may differ.",
        )
    }
}

// Population scope: <https://pubmed.ncbi.nlm.nih.gov/17159977/>.
// Expression: <https://pmc.ncbi.nlm.nih.gov/articles/PMC8073975/>.
// Symptoms: <https://www.niddk.nih.gov/health-information/digestive-diseases/lactose-intolerance/definition-facts>.
fn lactose([a]: [u8; 1]) -> Summary {
    if a > 0 {
        (
            "观察到欧洲人群研究中与成年后乳糖酶活性持续相关的标记。它不能预测是否出现症状，也不能确诊或排除乳糖不耐受。",
            "A marker associated with persistent lactase activity in adulthood in European studies was observed. It cannot predict symptoms or confirm or exclude lactose intolerance.",
        )
    } else {
        (
            "此处未观察到欧洲研究中常见的乳糖酶活性持续标记。其他人群可能有不同的相关变异，不能据此确诊或排除乳糖不耐受。",
            "The persistence marker common in European studies was absent at this site. Other populations may carry different variants. This cannot confirm or exclude lactose intolerance.",
        )
    }
}

// The height-associated C is REF. Do not convert an average cohort effect
// per allele into an individual's height or a growth forecast.
fn height([t]: [u8; 1]) -> Summary {
    if t == 2 {
        (
            "本次记录为 T/T，未观察到研究中的 C。不能由此推断身材偏矮。身高还受许多其他基因和成长环境影响。",
            "The T/T call lacks the studied C allele. It does not imply short stature. Many other genes and the growth environment also affect height.",
        )
    } else {
        (
            "观察到研究中与平均身高略高相关的 C。个体差异远大于这项关联，不能换算成个人身高或预测儿童成长。",
            "The C allele associated with slightly greater average height was observed. Individual variation is much larger. This cannot estimate personal height or predict childhood growth.",
        )
    }
}

fn skin([slc24_g, slc45_g]: [u8; 2]) -> Summary {
    // The higher-index alleles are ALT at rs1426654 and REF at rs16891982.
    match (slc24_g > 0, slc45_g < 2) {
        (true, true) => (
            "两处都观察到巴西研究中与较高黑色素指数相关的等位基因。两项关联不能相加推算个人肤色或祖源。",
            "Both sites carry alleles linked to a higher melanin index in the Brazilian study. Their effects cannot be added to infer personal skin tone or ancestry.",
        ),
        (true, false) => (
            "仅 SLC24A5 观察到该研究中与较高黑色素指数相关的等位基因。其他基因和日晒也会影响肤色，不能据此判断个人肤色或祖源。",
            "Only SLC24A5 carries the allele linked to a higher melanin index in this study. Other genes and sun exposure also matter. Personal skin tone and ancestry cannot be inferred.",
        ),
        (false, true) => (
            "仅 SLC45A2 观察到该研究中与较高黑色素指数相关的等位基因。其他基因和日晒也会影响肤色，不能据此判断个人肤色或祖源。",
            "Only SLC45A2 carries the allele linked to a higher melanin index in this study. Other genes and sun exposure also matter. Personal skin tone and ancestry cannot be inferred.",
        ),
        (false, false) => (
            "两处都有明确记录，均未观察到该研究中与较高黑色素指数相关的等位基因。不能反推肤色偏浅或判断祖源。",
            "Neither call contains the allele linked to a higher melanin index in this study. This does not imply light skin or establish ancestry.",
        ),
    }
}

// A (ALDH2) and T (ADH1B) concern different steps. Purified-enzyme
// kinetics do not establish in vivo clearance or personal tolerance.
fn alcohol([aldh_a, adh_c]: [u8; 2]) -> Summary {
    match (aldh_a > 0, adh_c < 2) {
        (true, true) => (
            "观察到与乙醛清除活性较低相关的 ALDH2 标记，也观察到与体外乙醇氧化较快相关的 ADH1B 标记。两者涉及不同步骤，无法推算酒量或安全饮酒量。",
            "Both markers were observed, one linked to lower acetaldehyde clearance activity and one to faster ethanol oxidation in vitro. These are different steps. Neither tolerance nor a safe intake can be inferred.",
        ),
        (true, false) => (
            "观察到与乙醛清除活性较低相关的 ALDH2 标记，未观察到所查的 ADH1B His48 标记。无法据此推算酒量或安全饮酒量。",
            "The ALDH2 marker for lower acetaldehyde clearance activity was observed. The tested ADH1B His48 marker was absent. Neither tolerance nor a safe intake can be inferred.",
        ),
        (false, true) => (
            "仅观察到与体外乙醇氧化较快相关的 ADH1B 标记。这不代表体内清除酒精更快，不能推算酒量或安全饮酒量。",
            "Only the ADH1B marker linked to faster ethanol oxidation in vitro was observed. This does not establish faster alcohol clearance in the body, tolerance or a safe intake.",
        ),
        (false, false) => (
            "两处都有明确记录，未观察到所查的两种活性相关标记。这不能证明代谢正常，也不能推算酒量或安全饮酒量。",
            "Both sites were called without the two studied activity markers. This does not establish normal metabolism, tolerance or a safe intake.",
        ),
    }
}

pub(super) fn predict(topic: &str, rows: &[Value]) -> Value {
    let result = match topic {
        "height" => dosages(rows, &HEIGHT).map(height),
        "skin" => dosages(rows, &SKIN).map(skin),
        "alcohol" => dosages(rows, &ALCOHOL).map(alcohol),
        "texture" => dosages(rows, &TEXTURE).map(texture),
        "earwax" => dosages(rows, &EARWAX).map(earwax),
        "lactose" => dosages(rows, &LACTOSE).map(lactose),
        _ => Err("unsupported"),
    };
    let (zh, en) = match result {
        Ok(summary) => summary,
        Err("insufficient") => (
            "缺少通过质量检查的完整记录，无法解读。",
            "Complete quality-passing calls are required.",
        ),
        Err("conflict") => (
            "记录重复或与目标位点不一致，无法解读。",
            "Duplicate or incompatible records prevent interpretation.",
        ),
        Err(_) => ("暂不支持这项特征。", "This trait is unsupported."),
    };
    json!({"summary_zh":zh, "summary_en":en, "reason":result.err()})
}

#[cfg(test)]
mod tests {
    use super::super::{describe, evaluate};
    use super::*;

    fn row(site: &Site, build: usize, gt: &str) -> Value {
        let chr = if build == 0 {
            site.chr.to_string()
        } else {
            format!("chr{}", site.chr)
        };
        let pos = site.pos[build];
        let line = format!(
            "{chr}\t{pos}\t.\t{}\t{}\t60\tPASS\t.\tGT:DP:GQ\t{gt}:25:41\n",
            site.reference, site.alt
        );
        describe(site, &chr, pos, evaluate(line.as_bytes(), site, &chr, pos))
    }

    #[test]
    fn both_builds_forward_strand_and_recessive_dry_pattern() {
        for build in [0, 1] {
            for (gt, dry, persistence) in [("0/0", false, false), ("1|0", false, true), ("1/1", true, true)] {
                let wax = row(&EARWAX[0], build, gt);
                assert_eq!(wax["genotype"] == "T/T", dry);
                let report = predict("earwax", &[wax]);
                assert_eq!(report["reason"], Value::Null);
                assert!(report["summary_en"]
                    .as_str()
                    .unwrap()
                    .contains(if dry { "dry earwax" } else { "wet earwax" }));
                let lactase = row(&LACTOSE[0], build, gt);
                assert_eq!(lactase["genotype"] == "G/G", !persistence);
                let report = predict("lactose", &[lactase]);
                assert_eq!(report["reason"], Value::Null);
                let en = report["summary_en"].as_str().unwrap();
                assert!(en.contains(if persistence { "was observed" } else { "was absent" }));
                assert!(en.contains("confirm or exclude lactose intolerance"));
                assert!(report["summary_zh"].as_str().unwrap().contains("确诊或排除乳糖不耐受"));
            }
        }
    }

    #[test]
    fn independent_hair_associations_all_diploid_combinations() {
        for build in [0, 1] {
            for e in ["0/0", "1/0", "1/1"] {
                for t in ["0/0", "0|1", "1|1"] {
                    let rows = [row(&TEXTURE[1], build, t), row(&TEXTURE[0], build, e)];
                    let report = predict("texture", &rows);
                    assert_eq!(report["reason"], Value::Null);
                    let en = report["summary_en"].as_str().unwrap();
                    assert_eq!(en.contains("thicker strands"), e != "0/0");
                    assert_eq!(en.contains("straighter hair"), t != "0/0");
                }
            }
        }
    }

    #[test]
    fn height_counts_the_reference_allele_without_a_personal_estimate() {
        for build in [0, 1] {
            for gt in ["0/0", "1|0", "1/1"] {
                let report = predict("height", &[row(&HEIGHT[0], build, gt)]);
                assert_eq!(report["reason"], Value::Null);
                let en = report["summary_en"].as_str().unwrap();
                assert_eq!(en.contains("lacks the studied C"), gt == "1/1");
                assert_eq!(en.contains("greater average height"), gt != "1/1");
                assert!(!en.contains(" cm"));
                assert!(!report["summary_zh"].as_str().unwrap().contains("厘米"));
            }
        }
    }

    #[test]
    fn skin_and_alcohol_count_alt_then_ref_without_joining_scores() {
        for build in [0, 1] {
            for first in ["0/0", "0/1", "1/1"] {
                for second in ["0/0", "1|0", "1/1"] {
                    let skin_rows = [row(&SKIN[1], build, second), row(&SKIN[0], build, first)];
                    let alcohol_rows = [row(&ALCOHOL[1], build, second), row(&ALCOHOL[0], build, first)];
                    let s = predict("skin", &skin_rows);
                    let a = predict("alcohol", &alcohol_rows);
                    assert_eq!(s["reason"], Value::Null);
                    assert_eq!(a["reason"], Value::Null);
                    let s_en = s["summary_en"].as_str().unwrap();
                    let a_en = a["summary_en"].as_str().unwrap();
                    assert!(s_en.contains("ancestry"));
                    assert!(a_en.contains("safe intake"));
                    let (pigment, activity) = match (first != "0/0", second != "1/1") {
                        (true, true) => ("Both sites", "Both markers"),
                        (true, false) => ("Only SLC24A5", "The ALDH2 marker"),
                        (false, true) => ("Only SLC45A2", "Only the ADH1B"),
                        (false, false) => ("Neither call", "Both sites were called"),
                    };
                    assert!(s_en.starts_with(pigment));
                    assert!(a_en.starts_with(activity));
                    assert!(a["summary_zh"].as_str().unwrap().contains("安全饮酒量"));
                }
            }
        }
    }

    #[test]
    fn never_use_a_partial_panel_or_mixed_assembly() {
        for (topic, sites) in [("skin", &SKIN), ("alcohol", &ALCOHOL)] {
            let left = row(&sites[0], 0, "1/1");
            let mut right = row(&sites[1], 0, "1/0");
            assert_eq!(predict(topic, std::slice::from_ref(&left))["reason"], "insufficient");
            right["status"] = json!("quality");
            assert_eq!(predict(topic, &[left.clone(), right])["reason"], "insufficient");
            assert_eq!(predict(topic, &[left, row(&sites[1], 1, "0/1")])["reason"], "conflict");
        }
    }

    #[test]
    fn abstain_on_missing_or_ambiguous_calls() {
        assert_eq!(predict("other", &[])["reason"], "unsupported");
        for (topic, site) in [
            ("earwax", &EARWAX[0]),
            ("lactose", &LACTOSE[0]),
            ("texture", &TEXTURE[0]),
            ("height", &HEIGHT[0]),
            ("skin", &SKIN[0]),
            ("alcohol", &ALCOHOL[0]),
        ] {
            assert_eq!(predict(topic, &[])["reason"], "insufficient");
            assert_eq!(predict(topic, &[row(site, 1, "./.")])["reason"], "insufficient");
            let valid = row(site, 1, "0/1");
            assert_eq!(predict(topic, &[valid.clone(), valid.clone()])["reason"], "conflict");
            for (key, invalid) in [
                ("status", json!("duplicate")),
                ("status", json!("mismatch")),
                ("chr", json!("X")),
                ("alt", json!("N")),
                ("reference", json!("A,C")),
                ("pos", json!(42)),
                ("genotype", json!("A/T/T")),
            ] {
                let mut changed = valid.clone();
                changed[key] = invalid;
                assert_eq!(predict(topic, &[changed])["reason"], "conflict", "{topic} {key}");
            }
            for status in ["quality", "missing", "genotype", "contig"] {
                let mut failed = valid.clone();
                failed["status"] = json!(status);
                assert_eq!(predict(topic, &[failed])["reason"], "insufficient");
            }
        }
        let one = row(&TEXTURE[0], 1, "0/1");
        assert_eq!(predict("texture", std::slice::from_ref(&one))["reason"], "insufficient");
        assert_eq!(
            predict("texture", &[one, row(&TEXTURE[1], 0, "0/1")])["reason"],
            "conflict"
        );
    }
}
