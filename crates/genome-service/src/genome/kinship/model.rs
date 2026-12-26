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
    let regions = validated_regions(panel, assembly, chromosomes)?;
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

fn validated_regions(panel: &Panel, assembly: &str, chromosomes: &[&ContigDigest]) -> AppResult<Vec<String>> {
    let limit = if panel.builtin { 128 } else { 22 };
    if assembly != panel.assembly || !(1..=limit).contains(&panel.markers.len()) {
        return Err(mismatch());
    }
    let mut seen = HashSet::new();
    let mut names = HashSet::new();
    let mut imported = HashSet::new();
    let mut regions = Vec::new();
    for m in &panel.markers {
        let chr = chromosomes
            .iter()
            .find(|c| autosome(&c.name) == Some(m.chromosome))
            .ok_or_else(mismatch)?;
        if !seen.insert((m.chromosome, m.pos))
            || !names.insert(&m.rsid)
            || (!panel.builtin && !imported.insert(m.chromosome))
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
    Ok(regions)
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
    indices: Vec<f64>,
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
        self.indices.push(pi);
        self.rows.push(json!({"rsid":marker.rsid,"chrom":chrom,"pos":marker.pos,
            "alt_frequency":frequency,"numerator":numerator,"denominator":denominator,"pi":pi}));
    }

    pub(super) fn report(mut self, panel: &Panel, trio: bool) -> Value {
        let expected = panel.markers.len();
        let mut seen = HashSet::new();
        let multiple = panel.markers.iter().any(|m| !seen.insert(m.chromosome));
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
        } else if multiple {
            "individual_only"
        } else {
            "ok"
        };
        // Withhold *all* individual terms when any quality guard fails.
        if !matches!(status, "ok" | "individual_only") {
            self.rows.clear()
        }
        // Markers on a common chromosome may not segregate independently.
        // Never compute a product (including a log sum) for such panels.
        let log10_cpi = (status == "ok").then(|| self.indices.iter().map(|pi| pi.log10()).sum::<f64>());
        json!({"id":panel.id,"sha256":panel.sha256,"assembly":panel.assembly,"population":panel.population,
            "release":panel.release,"source":panel.source,"status":status,"expected":expected,"complete":self.complete,
            "multiple_per_chromosome":multiple,"rows":self.rows,"log10_cpi":log10_cpi})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_panels_keep_only_fully_checked_single_site_indices() {
        let chr = ContigDigest {
            name: "chr1".into(),
            length: 128,
            md5: "0".repeat(32),
        };
        let mut panel = Panel {
            id: "demo".into(),
            sha256: "demo".into(),
            assembly: "sandbox".into(),
            population: "SYN".into(),
            release: "v1".into(),
            source: "synthetic".into(),
            builtin: true,
            markers: (1..=128)
                .map(|pos| Marker {
                    rsid: format!("rs{pos}"),
                    chromosome: 1,
                    pos,
                    reference: "A".into(),
                    alt: "T".into(),
                    ac: 250,
                    an: 1000,
                })
                .collect(),
        };
        let regions = validated_regions(&panel, "sandbox", &[&chr]).unwrap();
        assert_eq!(regions.len(), 128);
        assert_eq!(regions[0], "chr1:1-1");
        assert_eq!(regions[127], "chr1:128-128");
        for (scenario, status) in [
            ("full", "individual_only"),
            ("missing", "missing"),
            ("mismatch", "mismatch"),
            ("identical", "identical"),
            ("incompatible", "incompatible"),
        ] {
            let mut evidence = Evidence::default();
            for m in &panel.markers {
                let call = |dose| {
                    Some(Call {
                        dose,
                        bases: *b"AT",
                        pos: m.pos,
                    })
                };
                let mut calls = [call(1), call(2), call(0)];
                match scenario {
                    "missing" if m.pos == 18 => calls[0] = None,
                    "mismatch" if m.pos == 33 => calls[1].as_mut().unwrap().bases = *b"AC",
                    "identical" => calls[1] = calls[0],
                    "incompatible" if m.pos == 128 => calls[2] = call(2),
                    _ => {}
                }
                evidence.observe(m, &chr.name, &calls);
            }
            let result = evidence.report(&panel, true);
            assert_eq!(result["multiple_per_chromosome"], true);
            assert_eq!(result["expected"], 128);
            assert_eq!(result["status"], status);
            assert!(result["log10_cpi"].is_null());
            if scenario == "full" {
                assert_eq!(result["complete"], 128);
                assert_eq!(result["rows"].as_array().unwrap().len(), 128);
                assert!(result["rows"].as_array().unwrap().iter().all(|r| r["pi"] == 4.0));
            } else {
                assert_eq!(result["rows"], json!([]));
            }
        }
        assert!(validated_regions(&panel, "GRCh38", &[&chr]).is_err());
        panel.markers.push(panel.markers[0].clone());
        assert!(validated_regions(&panel, "sandbox", &[&chr]).is_err());
        panel.markers.truncate(2);
        panel.builtin = false;
        assert!(validated_regions(&panel, "sandbox", &[&chr]).is_err());
        panel.builtin = true;
        assert!(validated_regions(&panel, "sandbox", &[&chr]).is_ok());
        panel.markers[1].rsid = "rs1".into();
        assert!(validated_regions(&panel, "sandbox", &[&chr]).is_err());
        panel.markers[1].rsid = "rs2".into();
        for pos in [0, 1, 129] {
            panel.markers[1].pos = pos;
            assert!(validated_regions(&panel, "sandbox", &[&chr]).is_err());
        }
        panel.markers[1].pos = 2;
        panel.markers[1].chromosome = 2;
        assert!(validated_regions(&panel, "sandbox", &[&chr]).is_err());
    }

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
