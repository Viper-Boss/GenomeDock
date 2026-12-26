// SPDX-License-Identifier: AGPL-3.0-only
//! Research model: per-chromosome first-order approximation to founder LD,
//! separate from meiotic linkage (Kling et al., PMID 25425094). No mutation,
//! genotyping error, crossover interference or population mixture model.
//! Haldane map function: https://faculty.washington.edu/eathomp/Stat550_2001-12/Notes/Ch3_Secs1-2.pdf#page=3
use super::*;
use frequencies::{Marker, Panel};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    panel_sha256: String,
    population: String,
    source: String,
    release: String,
    pairs: Vec<Adjacent>,
    // Consent is outside the aggregate data. Keep the unmodified source
    // digest stable across strength settings and across older clients.
    #[serde(default, skip_serializing)]
    pub(super) regularize: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Adjacent {
    rsids: [String; 2],
    counts: [u32; 4],
}

fn bad() -> AppError {
    AppError::invalid(
        "请提供同一 GD110 人群全部 88 组相邻位点数据，核对顺序、频率和来源",
        "Check the source, order and frequencies of all 88 adjacent pairs from one GD110 population",
    )
}

// Shrink all four cells of a sparse table toward linkage equilibrium.
// Row and column marginals are preserved. Never apply this to a missing
// observation, a custom panel, or a pair with four positive cells.
fn shrink(counts: [u32; 4], k: f64) -> [[f64; 2]; 2] {
    let [a, b, c, d] = counts.map(f64::from);
    let n = a + b + c + d;
    let px = [(a + b) / n, (c + d) / n];
    let py = [(a + c) / n, (b + d) / n];
    let joint = [[a, b], [c, d]];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let prob = (joint[i][j] + k * px[i] * py[j]) / (n + k);
            prob / px[i]
        })
    })
}

impl Input {
    pub(super) fn prepare(&self, panel: &Panel, cm: &[f64]) -> AppResult<Study> {
        if frequencies::gd22_subset(panel)?.is_none()
            || panel.sha256 != self.panel_sha256
            || panel.population != self.population
            || matches!(self.population.as_str(), "AFR" | "AMR" | "EUR" | "EAS" | "SAS")
            || !linkage::source(&self.source)
            || !linkage::source(&self.release)
            || self.pairs.len() != 88
            || cm.len() != panel.markers.len()
            || cm.iter().any(|v| !v.is_finite() || *v < 0.0)
        {
            return Err(bad());
        }
        let builtin = if self.regularize {
            // Mode::Table checks the pinned file SHA, exact marker order,
            // sample totals and both allele counts without dropping zero cells.
            let original = frequencies::phased::query(&panel.sha256, frequencies::phased::Mode::Table)?;
            if original != json!(self) || !self.pairs.iter().any(|p| p.counts.contains(&0)) {
                return Err(AppError::invalid(
                    "零计数研究仅支持与内置分相表完全一致的原始数据",
                    "Regularization requires an exact match to the built-in sparse phased table",
                ));
            }
            true
        } else {
            frequencies::phased::matches(panel, &json!(self))
        };
        let n = panel.markers[0].an;
        let mut min_count = n;
        let mut min_theta = 0.5f64;
        let mut max_theta = 0.0f64;
        let mut max_r2 = 0.0f64;
        let mut pairs = self.pairs.iter();
        let mut groups = Vec::new();
        let mut start = 0;
        for markers in panel.markers.chunk_by(|a, b| a.chromosome == b.chromosome) {
            let mut chromosome = Vec::with_capacity(markers.len());
            for (offset, m) in markers.iter().enumerate() {
                if m.an != n {
                    return Err(bad());
                }
                let mut sparse = None;
                let transition = if offset == 0 {
                    let p = f64::from(m.ac) / f64::from(n);
                    Transition {
                        allele: [[1.0 - p, p]; 2],
                        theta: 0.5,
                    }
                } else {
                    let prev = &markers[offset - 1];
                    let index = start + offset;
                    let delta = cm[index] - cm[index - 1];
                    let pair = pairs.next().ok_or_else(bad)?;
                    if pair.rsids[0] != prev.rsid || pair.rsids[1] != m.rsid || delta < 0.0 {
                        return Err(bad());
                    }
                    let [a, b, c, d] = pair.counts;
                    if pair.counts.contains(&0) && !self.regularize {
                        return Err(AppError::invalid(
                            "相邻单倍型含零计数，无法评估该组转移概率。请保留原始数据，不要补值。",
                            "A haplotype count is zero. Transition support is uncertain. Do not impute missing counts.",
                        ));
                    }
                    let total = pair.counts.iter().map(|x| u64::from(*x)).sum::<u64>();
                    if total != u64::from(n) || c + d != prev.ac || b + d != m.ac {
                        return Err(bad());
                    }
                    let theta = -0.5 * (-delta / 50.0).exp_m1();
                    min_theta = min_theta.min(theta);
                    max_theta = max_theta.max(theta);
                    // Use the count-scale phi coefficient. At perfect LD, computing
                    // D from normalized frequencies can give r² just above 1.
                    let r2 = {
                        let [a, b, c, d] = pair.counts.map(f64::from);
                        (a * d - b * c).powi(2) / ((a + b) * (c + d) * (a + c) * (b + d))
                    };
                    if !(0.0..=1.0).contains(&r2) {
                        return Err(bad());
                    }
                    max_r2 = max_r2.max(r2);
                    min_count = pair.counts.iter().copied().min().unwrap_or(n).min(min_count);
                    let normalize = |x: u32, y: u32| [f64::from(x) / f64::from(x + y), f64::from(y) / f64::from(x + y)];
                    let allele = if pair.counts.contains(&0) {
                        sparse = Some(pair.counts);
                        shrink(pair.counts, 1.0)
                    } else {
                        [normalize(a, b), normalize(c, d)]
                    };
                    Transition { allele, theta }
                };
                chromosome.push(Site {
                    transition,
                    sparse,
                    rsid: m.rsid.clone(),
                    calls: None,
                });
            }
            start += markers.len();
            groups.push(chromosome);
        }
        if groups.len() != 22 || pairs.next().is_some() {
            return Err(bad());
        }
        let sha256 = hex::encode(Sha256::digest(serde_json::to_vec(self).map_err(AppError::internal)?));
        let map_sha256 = hex::encode(Sha256::digest(serde_json::to_vec(cm).map_err(AppError::internal)?));
        Ok(Study {
            groups,
            summary: json!({"builtin":builtin,"sha256":sha256,"map_sha256":map_sha256,
            "markers":110,"chromosomes":22,"pairs":88,"n":n,"min_count":min_count,
            "max_r2":max_r2,"max_theta":max_theta,"min_theta":min_theta}),
        })
    }
}

pub(super) struct Study {
    groups: Vec<Vec<Site>>,
    summary: Value,
}

struct Site {
    transition: Transition,
    sparse: Option<[u32; 4]>,
    rsid: String,
    calls: Option<Calls>,
}

#[derive(Clone, Copy)]
struct Calls {
    child: u8,
    tested: u8,
    other: Option<u8>,
}

// Each parent's state (0..8) has two ordered founder alleles in bits
// 0 and 1 and the transmitted homolog in bit 2. A 64-state forward pass
// integrates phase, switches of transmitted homolog and unknown genotypes.
struct Transition {
    allele: [[f64; 2]; 2],
    theta: f64,
}

impl Transition {
    fn probability(&self, from: usize, to: usize) -> f64 {
        self.allele[from & 1][to & 1]
            * self.allele[(from >> 1) & 1][(to >> 1) & 1]
            * if from >> 2 == to >> 2 {
                1.0 - self.theta
            } else {
                self.theta
            }
    }
}

fn dose(s: usize) -> u8 {
    (s & 3).count_ones() as u8
}
fn inherited(s: usize) -> u8 {
    ((s >> (s >> 2)) & 1) as u8
}

// The first step has both rows set to the marginal frequencies and switch
// probability 1/2, so the initial previous state is immaterial. GD110 has
// 2..8 markers per chromosome. Rescale each step for numerical stability.
fn forward(sites: &[Site], tested: bool, child: bool) -> Option<f64> {
    let mut log = 0.0;
    let mut prior = [0.0; 64];
    prior[0] = 1.0;
    for site in sites {
        let g = site.calls?;
        let mut posterior = [0.0; 64];
        for (to, p) in posterior.iter_mut().enumerate() {
            let a = to & 7;
            let b = to >> 3;
            if (tested && dose(a) != g.tested)
                || g.other.is_some_and(|v| dose(b) != v)
                || (child && inherited(a) + inherited(b) != g.child)
            {
                continue;
            }
            for (from, w) in prior.iter().enumerate() {
                if *w != 0.0 {
                    *p += w * site.transition.probability(from & 7, a) * site.transition.probability(from >> 3, b);
                }
            }
        }
        let sum = posterior.iter().sum::<f64>();
        if !sum.is_finite() || sum <= 0.0 {
            return None;
        }
        log += sum.log10();
        prior = posterior.map(|p| p / sum);
    }
    Some(log)
}

fn chromosome_log_ratio(sites: &[Site]) -> Option<f64> {
    // Condition on observed parental genotypes. Under H2 the replacement
    // parent's alleles and meiosis follow the same model, unconditioned.
    let h1 = forward(sites, true, true)? - forward(sites, true, false)?;
    let h2 = forward(sites, false, true)? - forward(sites, false, false)?;
    Some(h1 - h2)
}

impl Study {
    pub(super) fn observe(&mut self, m: &Marker, child: u8, tested: u8, other: Option<u8>) {
        if let Some(site) = self.groups[usize::from(m.chromosome) - 1]
            .iter_mut()
            .find(|s| s.rsid == m.rsid)
        {
            site.calls = Some(Calls { child, tested, other });
        }
    }
    fn logs(&self) -> Option<Vec<f64>> {
        self.groups.iter().map(|group| chromosome_log_ratio(group)).collect()
    }

    fn sensitivity(&mut self, k: f64) -> Option<f64> {
        for site in self.groups.iter_mut().flatten() {
            if let Some(original) = site.sparse {
                // Always start from the observed counts, never from another
                // strength's fitted transition probabilities.
                site.transition.allele = shrink(original, k);
            }
        }
        Some(self.logs()?.iter().sum())
    }

    pub(super) fn report(mut self) -> Option<Value> {
        let logs = self.logs()?;
        let zero_pairs = self.groups.iter().flatten().filter(|s| s.sparse.is_some()).count();
        if zero_pairs > 0 {
            let half = self.sensitivity(0.5)?;
            let double = self.sensitivity(2.0)?;
            self.summary["regularization"] = json!({"k":1,"zero_pairs":zero_pairs,
                "log10_cpi_k05":half,"log10_cpi_k2":double});
        }
        self.summary["log10_cpi"] = json!(logs.iter().sum::<f64>());
        self.summary["by_chromosome"] = json!(logs);
        Some(self.summary)
    }
}
