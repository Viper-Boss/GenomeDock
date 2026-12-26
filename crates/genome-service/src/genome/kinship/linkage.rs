// SPDX-License-Identifier: AGPL-3.0-only
//! A single predeclared two-marker experiment. No phase or genotype is saved.
//! Linkage and LD are separate dependencies (Kling et al., PMID 25425094).
//! This restricted model has no mutation, error or population adjustment.
//! Signed D' and squared correlation follow https://pmc.ncbi.nlm.nih.gov/articles/PMC3326652/
use super::*;
use frequencies::{Marker, Panel};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    panel_sha256: String,
    population: String,
    rsids: [String; 2],
    counts: [u32; 4],
    source: String,
    release: String,
    recombination: f64,
    map_source: String,
}

fn bad() -> AppError {
    AppError::invalid(
        "请核对 GD110 分组、同一染色体的有序标记、单倍型计数、来源和重组率",
        "Check GD110 population, ordered markers on one chromosome, haplotype counts, sources and recombination fraction",
    )
}

pub(super) fn source(s: &str) -> bool {
    !s.trim().is_empty() && s.len()<=160 && !s.chars().any(|c|
        c.is_control() || matches!(c,'\u{00ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}

pub(super) struct Pair {
    rsids: [String; 2],
    sha256: String,
    pub(super) builtin: bool,
    n: u32,
    frequency: [f64; 4],
    theta: f64,
    // Per marker, unphased ALT dosage for child, tested parent and optional other parent.
    observations: [Option<[Option<u8>; 3]>; 2],
}

impl Input {
    pub(super) async fn matches_snapshot(&self, app: &App) -> bool {
        let Ok(expected) = frequencies::phased::linkage(app, &self.panel_sha256, &self.rsids).await else {
            return false;
        };
        self.matches_expected(expected)
    }

    fn matches_expected(&self, mut expected: Value) -> bool {
        // JSON round trips through a browser can change the last bit.
        if !expected["recombination"]
            .as_f64()
            .is_some_and(|v| (v - self.recombination).abs() <= f64::EPSILON)
        {
            return false;
        }
        expected["recombination"] = json!(self.recombination);
        expected == json!(self)
    }

    pub(super) fn validate(&self, panel: &Panel) -> AppResult<Pair> {
        if frequencies::gd22_subset(panel)?.is_none()
            || panel.sha256 != self.panel_sha256
            || panel.population != self.population
            || matches!(self.population.as_str(), "AFR" | "AMR" | "EUR" | "EAS" | "SAS")
            || !(0.0..=0.5).contains(&self.recombination)
            || ![&self.source, &self.release, &self.map_source]
                .iter()
                .all(|s| source(s))
        {
            return Err(bad());
        }
        let find = |i: usize| panel.markers.iter().find(|m| m.rsid == self.rsids[i]).ok_or_else(bad);
        let (a, b) = (find(0)?, find(1)?);
        // The AN of both markers must match the full set of called haplotypes
        // from this exact population. No imputation, smoothing or pseudocounts.
        let [_, n01, n10, n11] = self.counts;
        let total = self
            .counts
            .iter()
            .copied()
            .try_fold(0u32, u32::checked_add)
            .ok_or_else(bad)?;
        if a.chromosome != b.chromosome
            || a.pos >= b.pos
            || total != a.an
            || total != b.an
            || self.counts.contains(&0)
            || n10 + n11 != a.ac
            || n01 + n11 != b.ac
        {
            return Err(bad());
        }
        let bytes = serde_json::to_vec(self).map_err(AppError::internal)?;
        Ok(Pair {
            rsids: self.rsids.clone(),
            sha256: hex::encode(Sha256::digest(bytes)),
            builtin: false,
            n: total,
            frequency: self.counts.map(|n| f64::from(n) / f64::from(total)),
            theta: self.recombination,
            observations: [None; 2],
        })
    }
}

type Genotype = [u8; 2];
type Distribution = [f64; 4];

// A haplotype's two bits are the alleles at the selected SNPs in ascending
// genomic order. Sum over both phase assignments of heterozygous calls.
fn dosage(a: usize, b: usize) -> Genotype {
    [((a >> 1) + (b >> 1)) as u8, ((a & 1) + (b & 1)) as u8]
}

// Ordered HWE diplotypes. Condition on the unphased genotype if observed.
// Every diplotype offers two intact and two recombinant transmissions,
// including for a randomly drawn parent under the alternative hypothesis.
fn gametes(freq: Distribution, theta: f64, observed: Option<Genotype>) -> Distribution {
    let mut out = [0.0; 4];
    let mut weight = 0.0;
    for (a, fa) in freq.iter().enumerate() {
        for (b, fb) in freq.iter().enumerate() {
            if observed.is_some_and(|g| g != dosage(a, b)) {
                continue;
            }
            let w = fa * fb;
            weight += w;
            out[a] += w * (1.0 - theta) * 0.5;
            out[b] += w * (1.0 - theta) * 0.5;
            out[(a & 2) | (b & 1)] += w * theta * 0.5;
            out[(b & 2) | (a & 1)] += w * theta * 0.5;
        }
    }
    out.map(|p| p / weight)
}

fn probability(first: Distribution, second: Distribution, child: Genotype) -> f64 {
    let mut p = 0.0;
    for (a, fa) in first.iter().enumerate() {
        for (b, fb) in second.iter().enumerate() {
            if dosage(a, b) == child {
                p += fa * fb
            }
        }
    }
    // A deterministic transmission may round just above one.
    p.min(1.0)
}

pub(super) fn ld(freq: Distribution) -> (f64, f64, f64) {
    let [_, p01, p10, p11] = freq;
    let x = p10 + p11;
    let y = p01 + p11;
    let d = p11 - x * y;
    let bound = if d >= 0.0 {
        (x * (1.0 - y)).min((1.0 - x) * y)
    } else {
        (x * y).min((1.0 - x) * (1.0 - y))
    };
    (d, d / bound, d * d / (x * (1.0 - x) * y * (1.0 - y)))
}

impl Pair {
    pub(super) fn observe(&mut self, m: &Marker, child: u8, tested: u8, known: Option<u8>) {
        if let Some(i) = self.rsids.iter().position(|r| *r == m.rsid) {
            self.observations[i] = Some([Some(child), Some(tested), known]);
        }
    }

    pub(super) fn report(&self, trio: bool) -> Option<Value> {
        let genotype = |i: usize| -> Option<Genotype> { Some([self.observations[0]?[i]?, self.observations[1]?[i]?]) };
        let child = genotype(0)?;
        let tested = gametes(self.frequency, self.theta, Some(genotype(1)?));
        let other = gametes(self.frequency, self.theta, if trio { Some(genotype(2)?) } else { None });
        let random = gametes(self.frequency, self.theta, None);
        let numerator = probability(tested, other, child);
        let denominator = probability(random, other, child);
        if !(numerator > 0.0 && denominator > 0.0) {
            return None;
        }
        let (d, d_prime, r2) = ld(self.frequency);
        Some(
            json!({"builtin":self.builtin,"rsids":self.rsids,"sha256":self.sha256,"n":self.n,"d":d,"d_prime":d_prime,
            "r2":r2,"recombination":self.theta,"numerator":numerator,"denominator":denominator,"pi":numerator/denominator}),
        )
    }
}

#[cfg(test)]
mod tests;
