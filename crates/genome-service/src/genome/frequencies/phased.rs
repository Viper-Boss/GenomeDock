// SPDX-License-Identifier: AGPL-3.0-only
//! Read-only, aggregate counts for a fixed set of adjacent GD110 SNPs.
//! No calls, individual haplotypes, file paths or requests to remote services.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    source: String,
    release: String,
    codes: Vec<String>,
    pairs: Vec<Pair>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    rsids: [String; 2],
    counts: Vec<Option<[u32; 4]>>,
}

fn bad() -> AppError {
    AppError::invalid(
        "内置分相数据不完整，或与 GD110 标记不匹配",
        "The built-in phased snapshot is incomplete or does not match GD110",
    )
}

fn load() -> AppResult<&'static Snapshot> {
    static CACHE: std::sync::OnceLock<Snapshot> = std::sync::OnceLock::new();
    if let Some(data) = CACHE.get() {
        return Ok(data);
    }
    use sha2::Digest;
    let raw = include_bytes!("phased.json");
    if hex::encode(sha2::Sha256::digest(raw)) != "193d4f76c461dcc7cb45224c1bc04e752b3eed2e852cec998e8595e6f314ba91" {
        return Err(bad());
    }
    let data: Snapshot = serde_json::from_slice(raw).map_err(|_| bad())?;
    let _ = CACHE.set(data);
    CACHE.get().ok_or_else(bad)
}

#[derive(Serialize)]
struct Status<'a> {
    pairs: usize,
    zero_pairs: usize,
    missing_pairs: usize,
    inconsistent_pairs: usize,
    available: bool,
    source: &'a str,
    release: &'a str,
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::genome) enum Mode {
    Status,
    Table,
    Model,
}

impl Snapshot {
    fn read(&self, panel: &Panel, mode: Mode) -> AppResult<Value> {
        if gd22_subset(panel)?.is_none() || matches!(panel.population.as_str(), "AFR" | "AMR" | "EAS" | "EUR" | "SAS") {
            return Err(AppError::invalid(
                "请选择 GD110 下的单独人群，不支持合并人群",
                "Choose an individual GD110 cohort. Pooled populations are unsupported",
            ));
        }
        if !text(&self.source)
            || !text(&self.release)
            || self.pairs.len() != 88
            || self.codes.len() != 26
            || self.codes.iter().collect::<HashSet<_>>().len() != 26
            || !self
                .codes
                .iter()
                .all(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
        {
            return Err(bad());
        }
        // The 26 specific populations must each occur exactly once. Never
        // substitute a pooled group, or infer the group from array position.
        let catalog = builtins()?;
        if self.codes.iter().any(|code| {
            matches!(code.as_str(), "AFR" | "AMR" | "EAS" | "EUR" | "SAS")
                || !catalog
                    .iter()
                    .any(|p| p.population == *code && p.assembly == panel.assembly && p.markers.len() == 110)
        }) {
            return Err(bad());
        }
        let i = self
            .codes
            .iter()
            .position(|code| *code == panel.population)
            .ok_or_else(bad)?;
        let mut status = Status {
            pairs: 88,
            zero_pairs: 0,
            missing_pairs: 0,
            inconsistent_pairs: 0,
            available: false,
            source: &self.source,
            release: &self.release,
        };
        let mut rows = Vec::new();
        let mut expected = panel.markers.windows(2).filter(|w| w[0].chromosome == w[1].chromosome);
        for pair in &self.pairs {
            let markers = expected.next().ok_or_else(bad)?;
            let (a, b) = (&markers[0], &markers[1]);
            if pair.counts.len() != 26 || pair.rsids[0] != a.rsid || pair.rsids[1] != b.rsid {
                return Err(bad());
            }
            let Some(counts) = pair.counts[i] else {
                status.missing_pairs += 1;
                continue;
            };
            let total = counts.iter().map(|n| u64::from(*n)).sum::<u64>();
            if total != u64::from(a.an)
                || a.an != b.an
                || counts[2] + counts[3] != a.ac
                || counts[1] + counts[3] != b.ac
            {
                status.inconsistent_pairs += 1;
            } else {
                if counts.contains(&0) {
                    status.zero_pairs += 1;
                }
                rows.push(json!({"rsids":pair.rsids,"counts":counts}));
            }
        }
        if expected.next().is_some() {
            return Err(bad());
        }
        status.available = rows.len() == status.pairs && status.zero_pairs == 0;
        if mode == Mode::Status {
            return Ok(json!(status));
        }
        if status.missing_pairs > 0 || status.inconsistent_pairs > 0 {
            return Err(bad());
        }
        if mode == Mode::Model && status.zero_pairs > 0 {
            return Err(AppError::invalid(
                "该人群有单倍型零计数，暂不支持全模型。请勿补值或改选不适用的人群。",
                "Zero haplotype counts prevent this analysis. Do not impute or substitute another population.",
            ));
        }
        Ok(json!({"panel_sha256":panel.sha256,"population":panel.population,
            "source":self.source,"release":self.release,"pairs":rows}))
    }
}

pub(in crate::genome) fn query(id: &str, mode: Mode) -> AppResult<Value> {
    let panel = builtins()?
        .iter()
        .find(|p| p.sha256 == id)
        .ok_or_else(AppError::not_found)?;
    load()?.read(panel, mode)
}

/// A supplied object can only receive the built-in label if every field
/// matches a usable compiled-in snapshot. A label or digest alone is insufficient.
pub(in crate::genome) fn matches(panel: &Panel, input: &Value) -> bool {
    load()
        .and_then(|s| s.read(panel, Mode::Model))
        .is_ok_and(|v| v == *input)
}

/// Read the same locally authenticated GD110 map used by the joint model.
/// Never trigger a download as a side effect of looking up a marker pair.
pub(in crate::genome) async fn linkage(app: &App, id: &str, rsids: &[String; 2]) -> AppResult<Value> {
    let panel = builtins()?
        .iter()
        .find(|p| p.sha256 == id)
        .ok_or_else(AppError::not_found)?;
    let table = load()?.read(panel, Mode::Table)?;
    let cm = crate::genome::recombination::positions(app, panel).await?;
    pair_input(panel, &table, rsids, &cm)
}

fn pair_input(panel: &Panel, table: &Value, rsids: &[String; 2], cm: &[f64]) -> AppResult<Value> {
    let selected = panel
        .markers
        .windows(2)
        .position(|w| w[0].chromosome == w[1].chromosome && w[0].rsid == rsids[0] && w[1].rsid == rsids[1])
        .ok_or_else(|| {
            AppError::invalid(
                "请选同一染色体上按顺序相邻的两个 GD110 标记",
                "Select two adjacent GD110 markers in order on one chromosome",
            )
        })?;
    let pair = table["pairs"]
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .find(|p| p["rsids"][0] == rsids[0] && p["rsids"][1] == rsids[1])
        .ok_or_else(bad)?;
    if pair["counts"].as_array().ok_or_else(bad)?.iter().any(|n| n == 0) {
        return Err(AppError::invalid(
            "该位点对含零计数，无法用于两位点研究。请勿填补原始数据。",
            "This pair has a zero count. Do not impute missing haplotypes.",
        ));
    }
    if cm.len() != panel.markers.len()
        || cm[selected] < 0.0
        || cm[selected + 1] < cm[selected]
        || !cm[selected].is_finite()
        || !cm[selected + 1].is_finite()
    {
        return Err(bad());
    }
    let delta = cm[selected + 1] - cm[selected];
    let theta = -0.5 * (-delta / 50.0).exp_m1();
    let hash = hex::encode(Sha256::digest(serde_json::to_vec(cm).map_err(AppError::internal)?));
    let map_source = format!(
        "HapMap II / Beagle {} / Haldane / GD110 cM SHA-256 {}",
        panel.assembly, hash
    );
    Ok(
        json!({"panel_sha256":panel.sha256,"population":panel.population,"rsids":rsids,
        "counts":pair["counts"],"source":table["source"],"release":table["release"],
        "recombination":theta,"map_source":map_source}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(panel: &Panel) -> Snapshot {
        // Artificial transition tables for validator tests only.
        let codes: Vec<String> = builtins()
            .unwrap()
            .iter()
            .filter(|p| p.assembly == panel.assembly && p.markers.len() == 110)
            .filter(|p| !matches!(p.population.as_str(), "AFR" | "AMR" | "EAS" | "EUR" | "SAS"))
            .map(|p| p.population.clone())
            .collect();
        let pairs = panel
            .markers
            .windows(2)
            .filter(|p| p[0].chromosome == p[1].chromosome)
            .map(|p| {
                let (a, b) = (&p[0], &p[1]);
                let both = ((a.ac + b.ac).saturating_sub(a.an) + a.ac.min(b.ac)) / 2;
                let row = [a.an + both - a.ac - b.ac, b.ac - both, a.ac - both, both];
                Pair {
                    rsids: [a.rsid.clone(), b.rsid.clone()],
                    counts: codes.iter().map(|c| (c == &panel.population).then_some(row)).collect(),
                }
            })
            .collect();
        Snapshot {
            source: "synthetic".into(),
            release: "test".into(),
            codes,
            pairs,
        }
    }

    #[test]
    fn unavailable_pairs_are_counted_once_without_substitution() {
        let panel = builtins()
            .unwrap()
            .iter()
            .find(|p| p.population == "CHB" && p.markers.len() == 110)
            .unwrap();
        let mut data = synthetic(panel);
        let i = data.codes.iter().position(|s| s == &panel.population).unwrap();
        assert_eq!(data.read(panel, Mode::Status).unwrap()["available"], true);
        assert_eq!(
            data.read(panel, Mode::Model).unwrap()["pairs"]
                .as_array()
                .unwrap()
                .len(),
            88
        );
        data.pairs[0].counts[i] = None;
        data.pairs[1].counts[i] = Some([0, 0, 0, u32::MAX]);
        let [a, b, c, d] = data.pairs[2].counts[i].unwrap();
        // Preserve both marginals and force one cell to zero.
        let shift = a.min(d);
        data.pairs[2].counts[i] = Some([a - shift, b + shift, c + shift, d - shift]);
        let status = data.read(panel, Mode::Status).unwrap();
        assert_eq!(status["available"], false);
        for field in ["missing_pairs", "inconsistent_pairs", "zero_pairs"] {
            assert_eq!(status[field], 1);
        }
        assert!(data.read(panel, Mode::Model).is_err());
        assert!(data.read(panel, Mode::Table).is_err());
        data.pairs.swap(1, 2);
        assert!(data.read(panel, Mode::Status).is_err());
        data.pairs.swap(1, 2);
        data.codes[1] = data.codes[0].clone();
        assert!(data.read(panel, Mode::Status).is_err());
    }

    #[test]
    fn compiled_snapshot_keeps_only_supported_pairs_for_each_build() {
        let data = load().unwrap();
        let cm = (0..110).map(|i| i as f64 * 1.5).collect::<Vec<_>>();
        for assembly in ["GRCh37", "GRCh38"] {
            let mut eligible = 0;
            let mut rejected = 0;
            for code in &data.codes {
                let panel = builtins()
                    .unwrap()
                    .iter()
                    .find(|p| p.population == *code && p.markers.len() == 110 && p.assembly == assembly)
                    .unwrap();
                let table = data.read(panel, Mode::Table).unwrap();
                for (i, row) in data.pairs.iter().enumerate() {
                    let selected = pair_input(panel, &table, &row.rsids, &cm);
                    if table["pairs"][i]["counts"].as_array().unwrap().iter().any(|n| n == 0) {
                        assert!(selected.is_err());
                        rejected += 1;
                    } else {
                        let result = selected.unwrap();
                        assert_eq!(result["counts"], table["pairs"][i]["counts"]);
                        assert_eq!(result["panel_sha256"], panel.sha256);
                        assert_eq!(result["population"], panel.population);
                        eligible += 1;
                    }
                }
            }
            // Freeze availability for phased v1. Re-audit on a snapshot update.
            assert_eq!((eligible, rejected), (2173, 115));
        }
    }

    #[test]
    fn adjacent_linkage_input_checks_order_map_and_zero_support() {
        let panel = builtins()
            .unwrap()
            .iter()
            .find(|p| p.population == "CHB" && p.markers.len() == 110)
            .unwrap();
        let mut data = synthetic(panel);
        let i = data.codes.iter().position(|code| code == &panel.population).unwrap();
        let rsids = data.pairs[0].rsids.clone();
        let mut cm = (0..110).map(|i| i as f64 * 5.0).collect::<Vec<_>>();
        let table = data.read(panel, Mode::Table).unwrap();
        let pair = pair_input(panel, &table, &rsids, &cm).unwrap();
        assert_eq!(pair.as_object().unwrap().len(), 8);
        assert_eq!(pair["counts"], table["pairs"][0]["counts"]);
        assert_eq!(pair["panel_sha256"], panel.sha256);
        assert_eq!(pair["population"], panel.population);
        assert!(pair["map_source"].as_str().unwrap().contains("Haldane"));
        assert!((pair["recombination"].as_f64().unwrap() - 0.04758129098202024).abs() < 1e-14);
        for j in [0, 2, 5] {
            assert!(pair_input(panel, &table, &[rsids[0].clone(), panel.markers[j].rsid.clone()], &cm).is_err());
        }
        assert!(pair_input(panel, &table, &[rsids[1].clone(), rsids[0].clone()], &cm).is_err());
        assert!(pair_input(panel, &table, &rsids, &cm[..109]).is_err());
        cm[0] = 6.0;
        assert!(pair_input(panel, &table, &rsids, &cm).is_err());
        cm[0] = 0.0;
        let [a, b, c, d] = data.pairs[0].counts[i].unwrap();
        let shift = a.min(d);
        data.pairs[0].counts[i] = Some([a - shift, b + shift, c + shift, d - shift]);
        let table = data.read(panel, Mode::Table).unwrap();
        assert!(pair_input(panel, &table, &rsids, &cm).is_err());
        assert!(pair_input(panel, &table, &data.pairs[1].rsids, &cm).is_ok());
    }

    #[test]
    fn endpoints_reject_forged_or_ineligible_requests() {
        for action in ["phased", "phased_status", "phased_table"] {
            assert!(serde_json::from_value::<Request>(
                json!({"action":action,"panel_sha256":"test","source":"forged"})
            )
            .is_err());
            let req: Request = serde_json::from_value(json!({"action":action,"panel_sha256":"test"})).unwrap();
            let db = genome_storage::Db::open_in_memory().unwrap();
            db.with(|conn| {
                assert!(dispatch(conn, req).is_err());
                Ok(())
            })
            .unwrap();
        }
    }
}
