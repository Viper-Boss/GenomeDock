// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

fn fixture() -> (&'static Panel, Input) {
    let p = frequencies::builtins()
        .unwrap()
        .iter()
        .find(|p| p.population == "CHB" && p.markers.len() == 110)
        .unwrap();
    let (a, b) = (&p.markers[0], &p.markers[1]);
    let n11 = ((a.ac + b.ac).saturating_sub(a.an) + a.ac.min(b.ac)) / 2;
    let counts = [a.an + n11 - a.ac - b.ac, b.ac - n11, a.ac - n11, n11];
    assert!(!counts.contains(&0));
    (
        p,
        Input {
            population: p.population.clone(),
            panel_sha256: p.sha256.clone(),
            rsids: [a.rsid.clone(), b.rsid.clone()],
            counts,
            source: "synthetic haplotypes".into(),
            release: "demo".into(),
            map_source: "synthetic map".into(),
            recombination: 0.1,
        },
    )
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn phase_weighting_and_unobserved_parent_transmission() {
    let freq = [0.4, 0.1, 0.1, 0.4];
    let (d, dp, r2) = ld(freq);
    close(d, 0.15);
    close(dp, 0.6);
    close(r2, 0.36);
    let (d, dp, r2) = ld([0.1, 0.4, 0.4, 0.1]);
    close(d, -0.15);
    close(dp, -0.6);
    close(r2, 0.36);
    let (d, dp, r2) = ld([0.25; 4]);
    assert_eq!((d, dp, r2), (0.0, 0.0, 0.0));
    for theta in [0.0, 0.1, 0.5] {
        let gamete = gametes(freq, theta, Some([1, 1]));
        // Conditional coupling:repulsion = 16:1 for the double heterozygote.
        close(gamete[0], (16.0 * (1.0 - theta) + theta) / 34.0);
        close(gamete[0], gamete[3]);
        close(gamete[1], gamete[2]);
        close(gamete.iter().sum(), 1.0);
        let random = gametes(freq, theta, None);
        // D contracts by (1 - theta) in the gametes of random founders.
        close(random[3], 0.4 - 0.15 * theta);
        close(random[1], 0.1 + 0.15 * theta);
        let known = gametes(freq, theta, Some([0, 0]));
        close(probability(gamete, known, [1, 1]), gamete[3]);
        close(probability(random, known, [1, 1]), random[3]);
        for parent in [random, known, gamete] {
            let mut total = 0.0;
            for i in 0..3 {
                for j in 0..3 {
                    total += probability(gamete, parent, [i, j]);
                }
            }
            close(total, 1.0);
        }
    }
}

#[test]
fn linkage_equilibrium_factorizes_for_every_diploid_combination() {
    // P(ALT1)=1/4 and P(ALT2)=1/2. Under LE the conditional child
    // probabilities must match a product of the two unlinked calculations.
    let freq = [0.375, 0.375, 0.125, 0.125];
    let gt = |i: u8| [i / 3, i % 3];
    let single = |c: u8, a: f64, b: f64| match c {
        0 => (1.0 - a) * (1.0 - b),
        1 => a + b - 2.0 * a * b,
        _ => a * b,
    };
    for theta in [0.0, 0.17, 0.5] {
        for i in 0..=9 {
            for j in 0..=9 {
                let tx = |x: u8| gametes(freq, theta, (x < 9).then(|| gt(x)));
                let marginal = |x: u8, k: usize| {
                    if x < 9 {
                        f64::from(gt(x)[k]) * 0.5
                    } else {
                        [0.25, 0.5][k]
                    }
                };
                for child in (0..9).map(gt) {
                    let one = |k: usize| single(child[k], marginal(i, k), marginal(j, k));
                    close(probability(tx(i), tx(j), child), one(0) * one(1))
                }
            }
        }
    }
}

#[test]
fn input_authorization_and_validation_before_comparison() {
    let (p, input) = fixture();
    assert!(input.validate(p).is_ok());
    let mut q = json!({"left_id":"a","right_id":"b","reference_id":"r",
        "panel_id":p.id,"confirm_model":true,"consent_left":true,"consent_right":true,
        "minor":"none","research_only":true,"linkage":input});
    let permitted = |q: &Value| serde_json::from_value::<Request>(q.clone()).is_ok_and(|req| req.consent().is_ok());
    assert!(!permitted(&q));
    q["confirm_linkage"] = json!(true);
    assert!(permitted(&q));
    q["panel_id"] = Value::Null;
    q["confirm_model"] = json!(false);
    assert!(!permitted(&q));
    for (field, value) in [
        ("population", json!("JPT")),
        ("panel_sha256", json!("x")),
        ("rsids", json!([input.rsids[1], input.rsids[0]])),
        ("rsids", json!([input.rsids[0], input.rsids[0]])),
        ("rsids", json!([input.rsids[0], p.markers.last().unwrap().rsid])),
        ("counts", json!([u32::MAX, 1, 1, 1])),
        ("counts", json!([1, 0, 1, 1])),
        ("counts", json!([1, 1, 1, 1])),
        ("counts", json!([1, 1, 1])),
        (
            "counts",
            json!([
                input.counts[0] + 1,
                input.counts[1],
                input.counts[2],
                input.counts[3] - 1
            ]),
        ),
        ("recombination", json!(-0.1)),
        ("recombination", json!(0.51)),
        ("source", json!("  ")),
        ("release", json!("x\n")),
        ("map_source", json!("a".repeat(161))),
        ("sample", json!("unwanted")),
    ] {
        let mut bad = json!(input);
        bad[field] = value;
        assert!(
            !serde_json::from_value::<Input>(bad).is_ok_and(|i| i.validate(p).is_ok()),
            "{field}"
        )
    }
    let mut other = p.clone();
    other.builtin = false;
    assert!(input.validate(&other).is_err());
    let pooled = frequencies::builtins()
        .unwrap()
        .iter()
        .find(|p| p.population == "EAS" && p.markers.len() == 110)
        .unwrap();
    let mut other: Input = serde_json::from_value(json!(input)).unwrap();
    other.population = pooled.population.clone();
    other.panel_sha256 = pooled.sha256.clone();
    assert!(other.validate(pooled).is_err());
}

#[test]
fn linked_likelihood_never_changes_gd22_or_survives_failed_qc() {
    let (panel, input) = fixture();
    let run = |trio: bool, link: bool, missing: bool| {
        let mut evidence = model::Evidence::for_panel(Some(panel), link.then_some(&input)).unwrap();
        for (i, m) in panel.markers.iter().enumerate() {
            let call = |dose| {
                Some(Call {
                    pos: m.pos,
                    bases: [base(&m.reference).unwrap(), base(&m.alt).unwrap()],
                    dose,
                })
            };
            let calls = [call(1), if i == 109 && missing { None } else { call(2) }, call(0)];
            evidence.observe(m, &m.chromosome.to_string(), &calls[..if trio { 3 } else { 2 }]);
        }
        evidence.report(panel, trio)
    };
    for trio in [true, false] {
        let mut report = run(trio, true, false);
        let linked = report.as_object_mut().unwrap().remove("linkage").unwrap();
        assert_eq!(report, run(trio, false, false));
        assert!(run(trio, true, true).get("linkage").is_none());
        let n = f64::from(panel.markers[0].an);
        let [p00, p01, p10, p11] = input.counts.map(|n_i| f64::from(n_i) / n);
        let delta = input.recombination * (p11 * p00 - p01 * p10);
        let q00 = p00 - delta;
        let q11 = p11 - delta;
        let a = if trio { 1.0 } else { q00 };
        let b = if trio {
            q11
        } else {
            2.0 * (q00 * q11 + (p01 + delta) * (p10 + delta))
        };
        close(linked["numerator"].as_f64().unwrap(), a);
        close(linked["denominator"].as_f64().unwrap(), b);
        close(linked["pi"].as_f64().unwrap(), a / b);
        assert_eq!(linked["sha256"].as_str().unwrap().len(), 64);
        assert!(!linked.to_string().contains("synthetic"));
    }
}

#[test]
fn snapshot_provenance_checks_more_than_source_and_version() {
    let (_, input) = fixture();
    assert!(input.matches_expected(json!(input)));
    for (field, bad) in [
        ("counts", json!([1, 2, 3, 4])),
        ("population", json!("JPT")),
        ("map_source", json!("wrong map")),
        ("recombination", json!(0.2)),
        ("panel_sha256", json!("wrong panel")),
        ("rsids", json!(["rs10", "rs12"])),
        ("source", json!("forged")),
        ("release", json!("older")),
    ] {
        let mut expected = json!(input);
        expected[field] = bad;
        assert!(!input.matches_expected(expected));
    }
}
