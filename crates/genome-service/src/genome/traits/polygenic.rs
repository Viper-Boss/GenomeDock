// SPDX-License-Identifier: AGPL-3.0-only
//! Explicit opt-in only. Methods, orientation and limitations in docs/POLYGENIC.md.
use super::{additional, additional::dosages, Site, Value};
use serde_json::json;

// Lettre et al. Table 1, first four signals, combined estimates.
// Coordinates in the source are NCBI35. Use rsID placements on GRCh37/38.
const LETTRE: &str = "https://pmc.ncbi.nlm.nih.gov/articles/PMC2687076/";
const HEIGHT: [Site; 4] = [
    Site {
        rs: "rs724016",
        gene: "ZBTB38",
        chr: "3",
        pos: [141105570, 141386728],
        reference: "A",
        alt: "G",
        zh: "研究权重为每份 G 加 0.365。附近基因名沿用原表。",
        en: "Study weight of +0.365 per G. Nearby gene labels follow the source table.",
        source: LETTRE,
    },
    Site {
        zh: "研究权重为每份 T 减 0.484。",
        en: "Study weight of −0.484 per T.",
        source: LETTRE,
        ..additional::HEIGHT[0]
    },
    Site {
        rs: "rs4896582",
        gene: "GPR126",
        chr: "6",
        pos: [142703877, 142382740],
        reference: "G",
        alt: "A",
        zh: "研究权重为每份 A 减 0.378。",
        en: "Study weight of −0.378 per A.",
        source: LETTRE,
    },
    Site {
        rs: "rs10946808",
        gene: "HIST1H1D",
        chr: "6",
        pos: [26233387, 26233159],
        reference: "A",
        alt: "G",
        zh: "研究权重为每份 G 减 0.358。",
        en: "Study weight of −0.358 per G.",
        source: LETTRE,
    },
];

// Valenzuela et al. Table 3, skin reflectance. The coefficient for a
// heterozygote is not necessarily the midpoint of the two homozygotes.
const SKIN: [Site; 3] = [
    Site {
        zh: "按完整基因型查表。C/C、C/G、G/G 的权重依次为 −2.9、−0.1、+3.0。",
        en: "Genotype weights for C/C, C/G and G/G are −2.9, −0.1 and +3.0.",
        source: super::MELANIN,
        ..additional::SKIN[1]
    },
    Site {
        zh: "A/A、A/G、G/G 的权重依次为 +1.1、−1.7、+0.5。",
        en: "Genotype weights for A/A, A/G and G/G are +1.1, −1.7 and +0.5.",
        source: super::MELANIN,
        ..additional::SKIN[0]
    },
    Site {
        rs: "rs2424984",
        gene: "ASIP",
        chr: "20",
        pos: [32850375, 34262569],
        reference: "T",
        alt: "C",
        zh: "T/T、T/C、C/C 的权重依次为 +3.2、+3.0、−6.2。",
        en: "Genotype weights for T/T, T/C and C/C are +3.2, +3.0 and −6.2.",
        source: super::MELANIN,
    },
];

pub(super) enum Model {
    Height,
    Skin,
}

impl Model {
    pub(super) fn sites(&self) -> &'static [Site] {
        match self {
            Self::Height => &HEIGHT,
            Self::Skin => &SKIN,
        }
    }

    pub(super) fn predict(&self, rows: &[Value]) -> Value {
        // Integer arithmetic preserves the precision of the printed weights.
        let (model, min, max, score) = match self {
            Self::Height => (
                "height4-lettre-2008-v1",
                -2.440,
                0.730,
                dosages(rows, &HEIGHT).map(|d| {
                    let [g, t, a, g2] = d.map(i32::from);
                    f64::from(365 * g - 484 * t - 378 * a - 358 * g2) / 1000.
                }),
            ),
            Self::Skin => (
                "skin3-valenzuela-2011-v1",
                49.0,
                67.1,
                dosages(rows, &SKIN).map(|d| {
                    let [g5, g15, c20] = d.map(usize::from);
                    let tenths = 598 + [-29, -1, 30][g5] + [11, -17, 5][g15] + [32, 30, -62][c20];
                    f64::from(tenths) / 10.
                }),
            ),
        };
        let (zh,en) = match (self,score) {
            (Self::Height,Ok(n)) => (
                format!("四位点加权差值 {n:+.3} cm，以四处均为参考纯合的假设组合为零点。权重来自以欧洲血统为主的研究。该差值不能当作与人群平均身高的差距，也不能推算个人身高或成长。"),
                format!("Four-site weighted contrast {n:+.3} cm against a hypothetical all-reference genotype. The weights come mainly from European-ancestry studies. This is neither a difference from average height nor a prediction of stature or growth."),
            ),
            (Self::Skin,Ok(n)) => (
                format!("三位点上臂内侧皮肤明度估计为 {n:.1}（CIE L*）。原研究独立测试集 R² 为 0.350。跨人群适用性有限，不能换算个人肤色色号或推断祖源。"),
                format!("Three-site inner upper arm lightness estimate {n:.1} (CIE L*). Original test-set R² was 0.350. Transfer across populations is limited. This cannot give a personal colour swatch or ancestry."),
            ),
            (_, Err("conflict")) => (
                "位点重复或参考、等位基因不一致，未计算多位点评分。".into(),
                "Duplicate sites, inconsistent references or conflicting alleles prevent scoring.".into(),
            ),
            (_, Err(_)) => (
                "必须全部位点都有通过质量检查的明确记录。未填补缺失分型，未计算评分。".into(),
                "Every site needs an explicit quality-passing call. Missing genotypes were not imputed. No score was calculated.".into(),
            ),
        };
        json!({
            "model":model, "min":min, "max":max, "score":score.ok(), "reason":score.err(),
            "summary_zh":zh, "summary_en":en
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{describe, evaluate};
    use super::*;

    fn calls(model: &Model, build: usize, alt: &[u8]) -> Vec<Value> {
        assert_eq!(model.sites().len(), alt.len());
        model
            .sites()
            .iter()
            .zip(alt)
            .map(|(site, &dose)| {
                let chr = if build == 0 {
                    site.chr.to_owned()
                } else {
                    format!("chr{}", site.chr)
                };
                let pos = site.pos[build];
                let gt = ["0/0", "1|0", "1/1"][usize::from(dose)];
                let raw = format!(
                    "{chr}\t{pos}\t.\t{}\t{}\t65\tPASS\t.\tGT:DP:GQ\t{gt}:20:40\n",
                    site.reference, site.alt
                );
                describe(site, &chr, pos, evaluate(raw.as_bytes(), site, &chr, pos))
            })
            .collect()
    }

    #[test]
    fn forward_genotype_examples_on_both_assemblies() {
        for build in 0..=1 {
            let height = Model::Height;
            let mut rows = calls(&height, build, &[1, 1, 1, 1]);
            assert_eq!(
                rows.iter().map(|r| r["genotype"].as_str().unwrap()).collect::<Vec<_>>(),
                ["A/G", "C/T", "G/A", "A/G"]
            );
            rows.reverse();
            assert_eq!(height.predict(&rows)["score"], -0.855);
            for (i, effect) in [0.365, -0.484, -0.378, -0.358].into_iter().enumerate() {
                let mut d = [0; 4];
                d[i] = 1;
                assert_eq!(height.predict(&calls(&height, build, &d))["score"], effect);
            }
            let skin = Model::Skin;
            // Paper column order is GG, GC, CC for rs16891982, reversed
            // from ALT count. Check a heterozygote and both extremes.
            for (d, gt, value) in [
                ([0, 0, 0], ["C/C", "A/A", "T/T"], 61.2),
                ([1, 1, 1], ["C/G", "A/G", "T/C"], 61.0),
                ([2, 2, 2], ["G/G", "G/G", "C/C"], 57.1),
                ([2, 0, 0], ["G/G", "A/A", "T/T"], 67.1),
                ([0, 1, 2], ["C/C", "A/G", "C/C"], 49.0),
            ] {
                let mut rows = calls(&skin, build, &d);
                assert_eq!(
                    rows.iter().map(|r| r["genotype"].as_str().unwrap()).collect::<Vec<_>>(),
                    gt
                );
                rows.rotate_left(1);
                assert_eq!(skin.predict(&rows)["score"], value);
            }
        }
    }

    #[test]
    fn exhaust_diploid_combinations_and_require_every_call() {
        for model in [Model::Height, Model::Skin] {
            let count = model.sites().len();
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            for mut i in 0..3_usize.pow(count as u32) {
                let mut d = vec![0; count];
                for dose in &mut d {
                    *dose = (i % 3) as u8;
                    i /= 3;
                }
                let report = model.predict(&calls(&model, 0, &d));
                assert!(report["reason"].is_null());
                let score = report["score"].as_f64().unwrap();
                min = min.min(score);
                max = max.max(score);
            }
            let rows = calls(&model, 1, &vec![1; count]);
            let report = model.predict(&rows);
            assert_eq!(report["min"], min);
            assert_eq!(report["max"], max);
            let reject = |panel: &[Value], reason: &str| {
                let result = model.predict(panel);
                assert_eq!(result["reason"], reason);
                assert!(result["score"].is_null());
            };
            for (i, site) in model.sites().iter().enumerate() {
                let mut bad = rows.clone();
                bad.remove(i);
                reject(&bad, "insufficient");
                let mut bad = rows.clone();
                bad.push(rows[i].clone());
                reject(&bad, "conflict");
                for status in ["quality", "missing", "genotype", "contig", "duplicate", "mismatch"] {
                    let mut bad = rows.clone();
                    bad[i]["status"] = json!(status);
                    reject(
                        &bad,
                        if matches!(status, "duplicate" | "mismatch") {
                            "conflict"
                        } else {
                            "insufficient"
                        },
                    );
                }
                for (key, value) in [
                    ("pos", json!(site.pos[0])),
                    ("chr", json!("chrY")),
                    ("alt", json!("N")),
                    ("genotype", json!("A/.")),
                ] {
                    let mut bad = rows.clone();
                    bad[i][key] = value;
                    reject(&bad, "conflict");
                }
            }
        }
    }
}
