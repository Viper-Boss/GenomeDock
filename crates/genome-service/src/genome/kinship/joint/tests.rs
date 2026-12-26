// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

fn fixture() -> (&'static Panel, Input, Vec<f64>) {
    let panel = frequencies::builtins()
        .unwrap()
        .iter()
        .find(|p| p.population == "CHB" && p.markers.len() == 110)
        .unwrap();
    // For algebraic validation only. These internal fixtures are arbitrary
    // positive tables with the required margins, not population estimates.
    let pairs = panel
        .markers
        .windows(2)
        .filter(|w| w[0].chromosome == w[1].chromosome)
        .map(|w| {
            let (a, b) = (&w[0], &w[1]);
            let both = ((a.ac + b.ac).saturating_sub(a.an) + a.ac.min(b.ac)) / 2;
            Adjacent {
                rsids: [a.rsid.clone(), b.rsid.clone()],
                counts: [a.an + both - a.ac - b.ac, b.ac - both, a.ac - both, both],
            }
        })
        .collect();
    let input = Input {
        panel_sha256: panel.sha256.clone(),
        population: panel.population.clone(),
        source: "synthetic".into(),
        release: "v1".into(),
        pairs,
        regularize: false,
    };
    (panel, input, (0..110).map(|i| i as f64 * 2.5).collect())
}

// Independent small-chromosome oracle. Enumerate complete haplotypes and
// every parental transmission trajectory, without a forward recursion.
fn enumerate(sites: &[Site], parent: Option<usize>) -> Vec<f64> {
    let states = 1usize << sites.len();
    let bit = |x: usize, i: usize| (x >> i) & 1;
    let mut gametes = vec![0.0; states];
    let mut total = 0.0;
    for a in 0..states {
        for b in 0..states {
            let mut w = 1.0;
            for (i, s) in sites.iter().enumerate() {
                let g = s.calls.unwrap();
                let dose = match parent {
                    Some(0) => Some(g.tested),
                    Some(1) => g.other,
                    _ => None,
                };
                if dose.is_some_and(|d| usize::from(d) != bit(a, i) + bit(b, i)) {
                    w = 0.0;
                    break;
                }
                for x in [a, b] {
                    w *= s.transition.allele[if i == 0 { 0 } else { bit(x, i - 1) }][bit(x, i)];
                }
            }
            total += w;
            for path in 0..states {
                let mut p = w * 0.5;
                for (i, s) in sites.iter().enumerate().skip(1) {
                    let r = s.transition.theta;
                    p *= if bit(path, i) != bit(path, i - 1) { r } else { 1.0 - r };
                }
                gametes[(a & path) | (b & !path)] += p;
            }
        }
    }
    gametes.iter_mut().for_each(|p| *p /= total);
    gametes
}

fn oracle(sites: &[Site]) -> f64 {
    let second = enumerate(sites, Some(1));
    let likelihood = |parent| {
        let mut result = 0.0;
        for (a, pa) in enumerate(sites, parent).iter().enumerate() {
            for (b, pb) in second.iter().enumerate() {
                if sites
                    .iter()
                    .enumerate()
                    .all(|(i, s)| ((a >> i) & 1) + ((b >> i) & 1) == usize::from(s.calls.unwrap().child))
                {
                    result += pa * pb;
                }
            }
        }
        result
    };
    (likelihood(Some(0)) / likelihood(None)).log10()
}

#[test]
fn matches_explicit_phase_and_recombination_enumeration() {
    let (panel, input, mut cm) = fixture();
    for distance in [0.0, 2.5, 50.0] {
        cm[1] = distance;
        for (i, c) in cm.iter_mut().enumerate().skip(2) {
            *c = distance + i as f64
        }
        let mut study = input.prepare(panel, &cm).unwrap();
        let chr = &mut study.groups[0];
        assert!((chr[1].transition.theta - (1.0 - (-distance / 50.0).exp()) * 0.5).abs() < 1e-14);
        for n in [2, 3, 4] {
            for trio in [false, true] {
                for (i, s) in chr[..n].iter_mut().enumerate() {
                    s.calls = Some(Calls {
                        child: [1, 1, 2, 0][i],
                        tested: [1, 1, 1, 0][i],
                        other: trio.then_some([1, 0, 2, 1][i]),
                    });
                }
                let expected = oracle(&chr[..n]);
                let observed = chromosome_log_ratio(&chr[..n]).unwrap();
                assert!((expected - observed).abs() < 1e-11, "{expected} != {observed}");
            }
        }
    }
}

#[test]
fn independent_founder_alleles_match_unlinked_likelihood_at_eight_loci() {
    let (panel, input, cm) = fixture();
    for trio in [true, false] {
        let mut study = input.prepare(panel, &cm).unwrap();
        let chr = study.groups.iter_mut().find(|c| c.len() == 8).unwrap();
        let mut independent = 0.0;
        for (i, s) in chr.iter_mut().enumerate() {
            let p = 0.12 + 0.09 * i as f64;
            s.transition.allele = [[1.0 - p, p]; 2];
            s.calls = Some(Calls {
                child: 1,
                tested: 2,
                other: trio.then_some(0),
            });
            // H1 vs H2 for a heterozygote with an ALT homozygous tested
            // parent. Average over the unobserved other parent in duos.
            independent -= (if trio { p } else { 2.0 * p }).log10();
        }
        assert!((chromosome_log_ratio(chr).unwrap() - independent).abs() < 1e-11);
        chr[7].calls = None;
        assert!(chromosome_log_ratio(chr).is_none());
    }
}

#[test]
fn all_markers_required_and_gd22_unchanged() {
    let (panel, input, cm) = fixture();
    for trio in [true, false] {
        let run = |with_joint: bool, skip: bool| {
            let mut evidence = model::Evidence::for_panel(Some(panel), None).unwrap();
            if with_joint {
                evidence.joint = Some(input.prepare(panel, &cm).unwrap())
            }
            for (i, m) in panel.markers.iter().enumerate() {
                let call = |dose| {
                    Some(Call {
                        dose,
                        pos: m.pos,
                        bases: [base(&m.reference).unwrap(), base(&m.alt).unwrap()],
                    })
                };
                let calls = [call(1), if skip && i == 101 { None } else { call(2) }, call(0)];
                evidence.observe(m, &m.chromosome.to_string(), &calls[..if trio { 3 } else { 2 }]);
            }
            evidence.report(panel, trio)
        };
        let mut report = run(true, false);
        let joint = report.as_object_mut().unwrap().remove("joint").unwrap();
        assert_eq!(report, run(false, false));
        assert!(run(true, true).get("joint").is_none());
        assert_eq!(joint["builtin"], false);
        assert!(joint.get("regularization").is_none());
        assert_eq!(joint["pairs"], 88);
        assert_eq!(joint["n"], panel.markers[0].an);
        assert_eq!(joint["map_sha256"].as_str().unwrap().len(), 64);
        let terms = joint["by_chromosome"].as_array().unwrap();
        assert_eq!(terms.len(), 22);
        assert_eq!(
            terms.iter().map(|v| v.as_f64().unwrap()).sum::<f64>(),
            joint["log10_cpi"].as_f64().unwrap()
        );
        assert!(!joint.to_string().contains("synthetic"));
        assert_ne!(report["subset"]["log10_cpi"], joint["log10_cpi"]);
    }
}

#[test]
fn authorization_complete_ordered_tables_and_valid_map_only() {
    let (panel, input, cm) = fixture();
    let mut req = json!({"left_id":"a","right_id":"b","reference_id":"r",
        "panel_id":panel.id,"confirm_model":true,"consent_left":true,"consent_right":true,
        "minor":"none","research_only":true,"joint":input});
    let allowed = |q: &Value| serde_json::from_value::<Request>(q.clone()).is_ok_and(|req| req.consent().is_ok());
    assert!(!allowed(&req));
    req["confirm_joint"] = json!(true);
    assert!(allowed(&req));
    req["confirm_linkage"] = json!(true);
    req["linkage"] = json!({"panel_sha256":panel.sha256,"population":"CHB","rsids":["rs1","rs2"],"counts":[1,2,3,4],"source":"test","release":"v1","recombination":0.1,"map_source":"test"});
    assert!(!allowed(&req));
    for field in ["panel_sha256", "population", "source", "release"] {
        let mut raw = json!(input);
        raw[field] = json!("");
        assert!(serde_json::from_value::<Input>(raw)
            .unwrap()
            .prepare(panel, &cm)
            .is_err());
    }
    for mode in 0..6 {
        let mut data = serde_json::from_value::<Input>(json!(input)).unwrap();
        match mode {
            0 => {
                data.pairs.pop();
            }
            1 => data.pairs.swap(0, 1),
            2 => data.pairs[1].counts[0] = 0,
            3 => data.pairs[2].counts = [u32::MAX; 4],
            4 => data.pairs[3].rsids = data.pairs[2].rsids.clone(),
            _ => {
                data.pairs[4].counts[2] += 1;
                data.pairs[4].counts[3] -= 1;
            }
        }
        assert!(data.prepare(panel, &cm).is_err());
    }
    assert!(input.prepare(panel, &cm[..109]).is_err());
    for v in [f64::NAN, f64::INFINITY, -0.1, 0.1] {
        let mut map = cm.clone();
        map[2] = v;
        assert!(input.prepare(panel, &map).is_err());
    }
}

#[test]
fn compiled_tables_preserve_observed_zeros_and_block_joint_inference() {
    use frequencies::phased::{query, Mode};
    let mut checked = 0;
    let cm = (0..110).map(|i| i as f64 * 0.5).collect::<Vec<_>>();
    for panel in frequencies::builtins().unwrap() {
        let status = query(&panel.sha256, Mode::Status);
        if panel.markers.len() != 110 || matches!(panel.population.as_str(), "AFR" | "AMR" | "EUR" | "EAS" | "SAS") {
            assert!(status.is_err());
            assert!(query(&panel.sha256, Mode::Table).is_err());
            continue;
        }
        let status = status.unwrap();
        checked += 1;
        let table = query(&panel.sha256, Mode::Table).unwrap();
        let mut input: Input = serde_json::from_value(table).unwrap();
        assert_eq!(input.pairs.len(), 88);
        assert_eq!(input.panel_sha256, panel.sha256);
        assert_eq!(input.population, panel.population);
        let zeros = input.pairs.iter().filter(|row| row.counts.contains(&0)).count();
        assert!(zeros > 0);
        assert_eq!(status["zero_pairs"], zeros);
        assert_eq!(status["pairs"], 88);
        assert_eq!(status["missing_pairs"], 0);
        assert_eq!(status["inconsistent_pairs"], 0);
        assert_eq!(status["available"], false);
        assert!(query(&panel.sha256, Mode::Model).is_err());
        assert!(input.prepare(panel, &cm).is_err());
        input.regularize = true;
        let study = input.prepare(panel, &cm).unwrap();
        assert_eq!(study.summary["builtin"], true);
        assert_eq!(study.summary["min_count"], 0);
        let r2 = study.summary["max_r2"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&r2));
        if panel.population == "CHB" {
            assert_eq!(r2, 1.0);
        }
        assert_eq!(
            study
                .groups
                .iter()
                .flatten()
                .filter(|site| site.sparse.is_some())
                .count(),
            zeros
        );
        input.regularize = false;
        // Synthetic, valid margins with the same labels are not a built-in snapshot.
        let other = fixture().1;
        if panel.sha256 == other.panel_sha256 {
            input.pairs = other.pairs;
            assert_eq!(input.prepare(panel, &cm).unwrap().summary["builtin"], false);
        }
    }
    assert_eq!(checked, 52);
}

#[test]
fn sparse_tables_preserve_marginals_and_shrink_ld() {
    for counts in [
        [0, 30, 20, 50],
        [50, 0, 40, 10],
        [40, 10, 0, 50],
        [10, 40, 50, 0],
        [50, 0, 0, 50],
        [0, 70, 30, 0],
    ] {
        let [a, b, c, d] = counts.map(f64::from);
        let n = a + b + c + d;
        let x = (c + d) / n;
        let y = (b + d) / n;
        for k in [0.5, 1.0, 2.0] {
            let q = shrink(counts, k);
            for [p0, p1] in q {
                assert!(p0 > 0.0 && p1 > 0.0);
                assert!((p0 + p1 - 1.0).abs() < 1e-14);
            }
            assert!(((1.0 - x) * q[0][1] + x * q[1][1] - y).abs() < 1e-14);
            assert!((x * q[1][1] - x * y - (d / n - x * y) * n / (n + k)).abs() < 1e-14);
        }
    }
}

#[test]
fn only_explicit_confirmed_regularization_of_original_tables() {
    use frequencies::phased::{query, Mode};
    let (panel, mut synthetic, cm) = fixture();
    synthetic.regularize = true;
    assert!(synthetic.prepare(panel, &cm).is_err());
    let table = query(&panel.sha256, Mode::Table).unwrap();
    let mut req = json!({"left_id":"a","right_id":"b","reference_id":"r",
        "panel_id":panel.id,"confirm_model":true,"consent_left":true,"consent_right":true,
        "minor":"none","research_only":true,"confirm_joint":true,"joint":table});
    let accepted = |q: &Value| {
        serde_json::from_value::<Request>(q.clone())
            .is_ok_and(|req| req.consent().is_ok() && req.joint.is_some_and(|j| j.prepare(panel, &cm).is_ok()))
    };
    assert!(!accepted(&req));
    req["confirm_regularization"] = json!(true);
    assert!(!accepted(&req));
    req["joint"]["regularize"] = json!(true);
    assert!(accepted(&req));
    for key in [
        "confirm_regularization",
        "confirm_joint",
        "confirm_model",
        "consent_left",
        "consent_right",
        "research_only",
    ] {
        let mut missing = req.clone();
        missing[key] = json!(false);
        assert!(!accepted(&missing));
    }
    for key in ["source", "release", "population", "panel_sha256", "k"] {
        let mut altered = req.clone();
        altered["joint"][key] = json!("test");
        assert!(!accepted(&altered));
    }
    // Preserve the totals and both margins. Matching marginals alone do
    // not authenticate the original LD data.
    let mut forged: Input = serde_json::from_value(req["joint"].clone()).unwrap();
    let pair = forged
        .pairs
        .iter_mut()
        .find(|p| p.counts.iter().all(|&v| v > 1))
        .unwrap();
    let [a, b, c, d] = pair.counts;
    pair.counts = [a + 1, b - 1, c - 1, d + 1];
    assert!(forged.prepare(panel, &cm).is_err());
}

#[test]
fn regularized_duos_and_trios_recompute_from_raw_counts_at_each_strength() {
    use frequencies::phased::{query, Mode};
    let (panel, _, cm) = fixture();
    let mut input: Input = serde_json::from_value(query(&panel.sha256, Mode::Table).unwrap()).unwrap();
    let raw_hash = hex::encode(Sha256::digest(serde_json::to_vec(&input).unwrap()));
    input.regularize = true;
    for trio in [false, true] {
        let run = |skip: bool| {
            let mut evidence = model::Evidence::for_panel(Some(panel), None).unwrap();
            evidence.joint = Some(input.prepare(panel, &cm).unwrap());
            for (i, m) in panel.markers.iter().enumerate() {
                let call = |dose| {
                    Some(Call {
                        dose,
                        pos: m.pos,
                        bases: [base(&m.reference).unwrap(), base(&m.alt).unwrap()],
                    })
                };
                let calls = [call(1), if skip && i == 101 { None } else { call(2) }, call(0)];
                evidence.observe(m, &m.chromosome.to_string(), &calls[..if trio { 3 } else { 2 }]);
            }
            evidence.report(panel, trio)
        };
        assert!(run(true).get("joint").is_none());
        let report = run(false);
        assert!(report["log10_cpi"].is_null());
        let joint = &report["joint"];
        assert_eq!(joint["sha256"], raw_hash);
        assert_eq!(joint["builtin"], true);
        assert_eq!(joint["min_count"], 0);
        let reg = &joint["regularization"];
        assert_eq!(reg["k"], 1);
        assert_eq!(
            reg["zero_pairs"],
            input.pairs.iter().filter(|p| p.counts.contains(&0)).count()
        );
        for (k, observed) in [
            (0.5, &reg["log10_cpi_k05"]),
            (1.0, &joint["log10_cpi"]),
            (2.0, &reg["log10_cpi_k2"]),
        ] {
            let mut study = input.prepare(panel, &cm).unwrap();
            for m in &panel.markers {
                study.observe(m, 1, 2, trio.then_some(0));
            }
            // Alternate formulation: directly mix the empirical conditional
            // with the unconditioned second-marker allele frequency.
            for (site, pair) in study
                .groups
                .iter_mut()
                .flat_map(|g| g.iter_mut().skip(1))
                .zip(&input.pairs)
            {
                let [a, b, c, d] = pair.counts.map(f64::from);
                let n = a + b + c + d;
                let w = if pair.counts.contains(&0) { k / (n + k) } else { 0.0 };
                let conditional = |x: f64, y: f64| {
                    let alt = (1.0 - w) * y / (x + y) + w * (b + d) / n;
                    [1.0 - alt, alt]
                };
                site.transition.allele = [conditional(a, b), conditional(c, d)];
            }
            let logs = study.logs().unwrap();
            assert!((logs.iter().sum::<f64>() - observed.as_f64().unwrap()).abs() < 1e-10);
            if k == 1.0 {
                let primary = joint["by_chromosome"].as_array().unwrap();
                assert_eq!(primary.len(), 22);
                for (p, l) in primary.iter().zip(logs) {
                    assert!((p.as_f64().unwrap() - l).abs() < 1e-10);
                }
            }
        }
    }
}
