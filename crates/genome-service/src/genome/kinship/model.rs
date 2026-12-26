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
    subset: Option<Subset>,
    pub(super) linkage: Option<linkage::Pair>,
    pub(super) joint: Option<joint::Study>,
}

// ISFG recommendations, doi:10.1016/j.fsigen.2007.06.006 (product rule).
// This fixed one-per-autosome choice does not prove independence:
// population structure may induce associations across chromosomes.
struct Subset {
    panel: &'static Panel,
    indices: [Option<f64>; 22],
    different: [bool; 3],
}

fn differences(child: u8, tested: u8, known: Option<u8>) -> [bool; 3] {
    [
        child != tested,
        known.is_some_and(|k| k != child),
        known.is_some_and(|k| k != tested),
    ]
}

fn distinct(different: [bool; 3], trio: bool) -> bool {
    different[0] && (!trio || different[1] && different[2])
}

impl Subset {
    fn attach(self, report: &mut Value, trio: bool) {
        if !distinct(self.different, trio) {
            report["subset_status"] = json!("identical");
            return;
        }
        let Some(indices) = self.indices.into_iter().collect::<Option<Vec<_>>>() else {
            return;
        };
        let log10_cpi = indices.iter().map(|v| v.log10()).sum::<f64>();
        report["subset"] = json!({
            "release":self.panel.release,"sha256":self.panel.sha256,
            "rsids":self.panel.markers.iter().map(|m|&m.rsid).collect::<Vec<_>>(),
            "log10_cpi":log10_cpi,"excluded":110-self.panel.markers.len()
        });
    }
}

impl Evidence {
    pub(super) fn for_panel(panel: Option<&Panel>, linkage: Option<&linkage::Input>) -> AppResult<Self> {
        let selected = panel.map(frequencies::gd22_subset).transpose()?.flatten();
        Ok(Self {
            linkage: linkage
                .map(|input| input.validate(panel.ok_or_else(invalid)?))
                .transpose()?,
            subset: selected.map(|panel| Subset {
                panel,
                indices: [None; 22],
                different: [false; 3],
            }),
            ..Self::default()
        })
    }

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
        if let Some(pair) = &mut self.linkage {
            pair.observe(marker, child, tested, known)
        }
        if let Some(study) = &mut self.joint {
            study.observe(marker, child, tested, known)
        }
        let differences = differences(child, tested, known);
        for (flag, observed) in self.different.iter_mut().zip(differences) {
            *flag |= observed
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
        if let Some(subset) = &mut self.subset {
            if let Some(i) = subset.panel.markers.iter().position(|m| m == marker) {
                subset.indices[i] = Some(pi);
                for (flag, observed) in subset.different.iter_mut().zip(differences) {
                    *flag |= observed
                }
            }
        }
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
        } else if !distinct(self.different, trio) {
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
        let mut report = json!({"id":panel.id,"sha256":panel.sha256,"assembly":panel.assembly,"population":panel.population,
            "release":panel.release,"source":panel.source,"status":status,"expected":expected,"complete":self.complete,
            "multiple_per_chromosome":multiple,"rows":self.rows,"log10_cpi":log10_cpi});
        if status == "individual_only" {
            if let Some(subset) = self.subset {
                subset.attach(&mut report, trio);
                if report.get("subset").is_some() {
                    if let Some(study) = self.joint.and_then(joint::Study::report) {
                        report["joint"] = study;
                    }
                    if let Some(pair) = self.linkage.and_then(|pair| pair.report(trio)) {
                        // Separate experiment. Never multiply this result into GD22.
                        report["linkage"] = pair;
                    }
                }
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simulated(panel: &Panel, trio: bool, mut change: impl FnMut(&Marker, &mut [Option<Call>])) -> Value {
        let mut model = Evidence::for_panel(Some(panel), None).unwrap();
        for m in &panel.markers {
            // Fully synthetic, compatible calls; no real individuals.
            let call = |dose| {
                Some(Call {
                    pos: m.pos,
                    bases: [base(&m.reference).unwrap(), base(&m.alt).unwrap()],
                    dose,
                })
            };
            let mut calls = [call(1), call(2), call(0)];
            let row = &mut calls[..if trio { 3 } else { 2 }];
            change(m, row);
            model.observe(m, &m.chromosome.to_string(), row);
        }
        model.report(panel, trio)
    }

    #[test]
    fn gd110_never_multiplies_all_markers_and_matches_a_separate_gd22_run() {
        for full in frequencies::builtins()
            .unwrap()
            .iter()
            .filter(|p| p.markers.len() == 110)
        {
            let sub = frequencies::gd22_subset(full).unwrap().unwrap();
            for trio in [true, false] {
                let result = simulated(full, trio, |_, _| {});
                assert_eq!(result["status"], "individual_only");
                assert!(result["log10_cpi"].is_null());
                assert_eq!(result["rows"].as_array().unwrap().len(), 110);
                let subset = &result["subset"];
                assert_eq!(subset["excluded"], 88);
                assert_eq!(subset["sha256"], sub.sha256);
                assert_eq!(subset["release"], sub.release);
                assert_eq!(
                    subset["rsids"],
                    json!(sub.markers.iter().map(|m| &m.rsid).collect::<Vec<_>>())
                );
                let separate = simulated(sub, trio, |_, _| {});
                assert_eq!(separate["status"], "ok");
                assert!(separate.get("subset").is_none());
                assert_eq!(subset["log10_cpi"], separate["log10_cpi"]);
                let factor = if trio { 1.0 } else { 2.0 };
                let expected = sub
                    .markers
                    .iter()
                    .map(|m| (f64::from(m.an) / (factor * f64::from(m.ac))).log10())
                    .sum::<f64>();
                assert!((subset["log10_cpi"].as_f64().unwrap() - expected).abs() < 1e-11);
            }
        }
    }

    #[test]
    fn gd110_requires_full_qc_and_distinct_subset_profiles() {
        let full = frequencies::builtins()
            .unwrap()
            .iter()
            .find(|p| p.markers.len() == 110)
            .unwrap();
        let sub = frequencies::gd22_subset(full).unwrap().unwrap();
        let excluded = full.markers.iter().find(|m| !sub.markers.contains(m)).unwrap();
        for target in [&sub.markers[0], excluded] {
            for scenario in ["missing", "mismatch", "incompatible"] {
                let result = simulated(full, true, |m, calls| {
                    if m == target {
                        match scenario {
                            "missing" => calls[2] = None,
                            "mismatch" => calls[1].as_mut().unwrap().bases.swap(0, 1),
                            _ => calls[2] = calls[1],
                        }
                    }
                });
                assert_eq!(result["status"], scenario);
                assert_eq!(result["rows"], json!([]));
                assert!(result.get("subset").is_none());
                assert!(result["log10_cpi"].is_null());
            }
        }
        for trio in [true, false] {
            let result = simulated(full, trio, |m, calls| {
                if sub.markers.contains(m) {
                    calls[1] = calls[0]
                }
            });
            assert_eq!(result["status"], "individual_only");
            assert_eq!(result["subset_status"], "identical");
            assert!(result.get("subset").is_none());
            assert!(result["log10_cpi"].is_null());
        }
        let mut other = full.clone();
        other.release = "Unrelated panel".into();
        let result = simulated(&other, true, |_, _| {});
        assert_eq!(result["status"], "individual_only");
        assert!(result.get("subset").is_none());
        assert!(result["log10_cpi"].is_null());
    }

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
