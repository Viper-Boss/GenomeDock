// SPDX-License-Identifier: AGPL-3.0-only
//! Optional preselected SNP likelihood model, separate from descriptive IBS.
//! ISFG, doi:10.1016/j.fsigen.2007.06.006 §§1–2 (hypotheses, product rule).
//! NIJ, Parentage and Relatedness, https://nij.ojp.gov/es/node/191881
use super::*;
use frequencies::{Marker, Panel};

pub(super) fn region(chr: &ContigDigest, marker: &Marker) -> String {
    format!("{}:{}-{}", chr.name, marker.pos, marker.pos)
}

pub(super) async fn verify(
    app: &App,
    panel: &Panel,
    assembly: &str,
    fasta: &Path,
    chromosomes: &[&ContigDigest],
) -> AppResult<()> {
    if assembly != panel.assembly || panel.markers.is_empty() || panel.markers.len() > 22 {
        return Err(mismatch());
    }
    let mut seen = HashSet::new();
    let mut regions = Vec::new();
    for m in &panel.markers {
        let chr = chromosomes
            .iter()
            .find(|c| autosome(&c.name) == Some(m.chromosome))
            .ok_or_else(mismatch)?;
        if !seen.insert(m.chromosome)
            || !(1..=chr.length).contains(&m.pos)
            || m.ac == 0
            || m.ac >= m.an
            || base(&m.reference).is_none()
            || base(&m.alt).is_none()
            || m.reference == m.alt
        {
            return Err(mismatch());
        }
        regions.push(region(chr, m));
    }
    // Check each reference base against the local FASTA as well as the
    // dictionary and the participating VCF headers. No remote lookup.
    let cmd = app.tools().await?.sam().arg("faidx").arg(fasta).args(&regions);
    let bytes = window::capture(app, cmd).await?;
    let mut lines = std::str::from_utf8(&bytes).map_err(|_| mismatch())?.lines();
    for (marker, region) in panel.markers.iter().zip(regions) {
        if lines.next().and_then(|s| s.strip_prefix('>')) != Some(region.as_str())
            || !lines.next().is_some_and(|s| s.eq_ignore_ascii_case(&marker.reference))
        {
            return Err(mismatch());
        }
    }
    if lines.next().is_some() {
        return Err(mismatch());
    }
    Ok(())
}

// The probability of the observed, unphased diploid child genotype under
// independent parental gametes with ALT transmission probabilities x and y.
fn likelihood(child: u8, x: f64, y: f64) -> f64 {
    match child {
        0 => (1.0 - x) * (1.0 - y),
        1 => x * (1.0 - y) + (1.0 - x) * y,
        2 => x * y,
        _ => 0.0,
    }
}

// H1 conditions on the tested parent. H2 substitutes an unrelated random
// parent from the panel population. In a duo the unobserved other parent
// contributes a random gamete under both hypotheses. No prior is applied.
fn terms(child: u8, tested: u8, known: Option<u8>, frequency: f64) -> (f64, f64) {
    let other = known.map_or(frequency, |dose| f64::from(dose) * 0.5);
    (
        likelihood(child, f64::from(tested) * 0.5, other),
        likelihood(child, frequency, other),
    )
}

#[derive(Default)]
pub(super) struct Evidence {
    complete: usize,
    mismatch: bool,
    incompatible: bool,
    different: [bool; 3],
    rows: Vec<Value>,
    sum: f64,
}

impl Evidence {
    pub(super) fn observe(&mut self, marker: &Marker, chrom: &str, calls: &[Option<Call>]) {
        if calls.iter().flatten().any(|c| {
            c.pos != marker.pos || base(&marker.reference) != Some(c.bases[0]) || base(&marker.alt) != Some(c.bases[1])
        }) {
            self.mismatch = true;
            return;
        }
        let (child, tested, known) = match calls {
            [Some(a), Some(b)] => (a.dose, b.dose, None),
            [Some(a), Some(b), Some(c)] => (a.dose, b.dose, Some(c.dose)),
            _ => return,
        };
        self.complete += 1;
        self.different[0] |= child != tested;
        if let Some(parent) = known {
            self.different[1] |= parent != child;
            self.different[2] |= parent != tested;
        }
        let frequency = f64::from(marker.ac) / f64::from(marker.an);
        let (numerator, denominator) = terms(child, tested, known, frequency);
        if numerator <= 0.0 || denominator <= 0.0 {
            // A zero denominator can result from an incompatible known parent.
            // Never divide by zero or silently omit an incompatible locus.
            self.incompatible = true;
            return;
        }
        let pi = numerator / denominator;
        self.sum += pi.log10();
        self.rows.push(json!({"rsid":marker.rsid,"chrom":chrom,"pos":marker.pos,
            "alt_frequency":frequency,"numerator":numerator,"denominator":denominator,"pi":pi}));
    }

    pub(super) fn report(mut self, panel: &Panel, trio: bool) -> Value {
        let expected = panel.markers.len();
        let status = if self.mismatch {
            "mismatch"
        } else if self.complete != expected {
            "missing"
        } else if self.incompatible {
            "incompatible"
        } else if expected < 2 {
            "insufficient"
        } else if !self.different[0] || trio && !self.different[1..].iter().all(|v| *v) {
            "identical"
        } else {
            "ok"
        };
        // Withhold *all* individual terms when any quality guard fails.
        if status != "ok" {
            self.rows.clear()
        }
        json!({"id":panel.id,"sha256":panel.sha256,"assembly":panel.assembly,"population":panel.population,
            "release":panel.release,"source":panel.source,"status":status,"expected":expected,"complete":self.complete,
            "rows":self.rows,"log10_cpi":(status=="ok").then_some(self.sum)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_selective_omission_or_duplicate_profiles() {
        let marker = Marker {
            rsid: "rs1".into(),
            chromosome: 1,
            pos: 1,
            reference: "A".into(),
            alt: "T".into(),
            ac: 250,
            an: 1000,
        };
        let mut panel = Panel {
            id: "id".into(),
            sha256: "sha".into(),
            assembly: "sandbox".into(),
            population: "SYN".into(),
            release: "v1".into(),
            source: "synthetic".into(),
            builtin: false,
            markers: vec![marker.clone(), marker],
        };
        panel.markers[1].chromosome = 2;
        let call = |dose| {
            Some(Call {
                pos: 1,
                bases: *b"AT",
                dose,
            })
        };
        for (dosages, status) in [
            ([1, 1, 0], "identical"),
            ([1, 0, 1], "identical"),
            ([1, 1, 1], "identical"),
            ([0, 2, 1], "incompatible"),
            ([0, 1, 2], "incompatible"),
            ([1, 0, 0], "incompatible"),
        ] {
            let mut model = Evidence::default();
            for m in &panel.markers {
                model.observe(m, "1", &dosages.map(call))
            }
            let report = model.report(&panel, true);
            assert_eq!(report["status"], status);
            assert_eq!(report["rows"], json!([]));
            assert!(report["log10_cpi"].is_null());
        }
        let mut model = Evidence::default();
        model.observe(&panel.markers[0], "1", &[call(0), call(1)]);
        model.observe(&panel.markers[1], "2", &[call(0), call(2)]);
        let report = model.report(&panel, false);
        assert_eq!(report["status"], "incompatible");
        assert_eq!(report["rows"], json!([]));
        assert!(report["log10_cpi"].is_null());
        panel.markers.pop();
        let mut model = Evidence::default();
        model.observe(&panel.markers[0], "1", &[call(0), call(1)]);
        let report = model.report(&panel, false);
        assert_eq!(report["status"], "insufficient");
        assert!(report["log10_cpi"].is_null());
    }

    #[test]
    fn independent_gamete_enumeration() {
        // Population ALT frequency 1/4. Enumerate four equally likely
        // transmitted alleles per parent, independent of the dosage formula.
        let gametes = [[0, 0, 0, 0], [0, 0, 1, 1], [1, 1, 1, 1], [0, 0, 0, 1]];
        for known in [None, Some(0u8), Some(1), Some(2)] {
            for tested in 0..=2 {
                for child in 0..=2 {
                    let probability = |p: usize| {
                        let mut matches = 0;
                        for a in gametes[p] {
                            for b in gametes[usize::from(known.unwrap_or(3))] {
                                matches += i32::from(a + b == child);
                            }
                        }
                        f64::from(matches) / 16.0
                    };
                    assert_eq!(
                        terms(child, tested, known, 0.25),
                        (probability(usize::from(tested)), probability(3))
                    );
                }
            }
        }
    }
}
