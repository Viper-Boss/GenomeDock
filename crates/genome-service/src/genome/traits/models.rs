// SPDX-License-Identifier: AGPL-3.0-only
//! Experimental, local-only models. Methods and limitations in docs/TRAIT_MODELS.md.
use super::{abo, Site, Value, EYE_SITES, HAIR_SITES};
use serde_json::json;

pub(super) fn predict(topic: &str, rows: &[Value]) -> Value {
    match topic {
        "blood" => json!({"candidate":abo::predict(rows),"reason":abo::reason(rows)}),
        "eyes" => json!({"scores":dosages(rows,&EYE_SITES).map(eyes)}),
        "hair" => {
            let pigment = dosages(rows, &HAIR_SITES[3..]).map(melanin);
            let red = dosages(rows, &HAIR_SITES[..3]).map(red_tint);
            json!({"pigment":pigment,"red":red})
        }
        "texture" | "earwax" | "lactose" | "height" | "skin" | "alcohol" => super::additional::predict(topic, rows),
        _ => Value::Null,
    }
}

// Rows are constructed internally by describe after reference and QC checks.
// Match identifiers and both alleles, never assume a missing call is REF.
fn dosages<const N: usize>(rows: &[Value], sites: &[Site]) -> Option<[usize; N]> {
    let mut result = [0; N];
    if sites.len() != N {
        return None;
    }
    for (site, d) in sites.iter().zip(&mut result) {
        let mut matches = rows.iter().filter(|r| r["rs"] == site.rs);
        let row = matches.next()?;
        if matches.next().is_some()
            || row["status"] != "called"
            || row["reference"] != site.reference
            || row["alt"] != site.alt
        {
            return None;
        }
        let (a, b) = row["genotype"].as_str()?.split_once('/')?;
        for v in [a, b] {
            if v == site.alt {
                *d += 1
            } else if v != site.reference {
                return None;
            }
        }
    }
    Some(result)
}

// Walsh et al. developmental validation, PMID 20947461, supplementary table 2.
// Forward-strand counted alleles A,T,G,C,A,T. Brown is the baseline.
fn eyes([h, o, s, l, t, i]: [usize; 6]) -> [f64; 3] {
    let doses = [2 - h, o, 2 - s, 2 - l, t, i];
    let mut blue = 3.84_f64;
    let mut intermediate = 0.37_f64;
    for (n, (b, m)) in doses.into_iter().zip([
        (-4.87, -1.99),
        (1.15, 1.05),
        (-0.53, -0.01),
        (-1.53, -0.74),
        (0.44, 0.26),
        (0.60, 0.69),
    ]) {
        blue += n as f64 * b;
        intermediate += n as f64 * m;
    }
    let scores = [blue.exp(), intermediate.exp(), 1.0];
    let sum = scores.iter().sum::<f64>();
    scores.map(|x| x / sum)
}

// Valenzuela et al. (2011), Table 3. Continuous total hair melanin estimate.
// No colour bins or personal percentiles. Independent test R² = 0.252.
fn melanin([slc45, slc24, herc]: [usize; 3]) -> f64 {
    12011.2 + [2932.7, 163.4, -3096.2][slc45] + [-2196.4, 953.4, 1243.1][slc24] + [2347.4, -115.4, -2232.0][herc]
}

// Morgan et al. (2018), Supplementary Table 2. Report cohort counts only.
// Do not combine two unphased heterozygotes as a compound heterozygote.
fn red_tint(d: [usize; 3]) -> Value {
    let (cases, total) = match d {
        [2, 0, 0] => (2973, 4034),
        [0, 2, 0] => (975, 2813),
        [0, 0, 2] => (143, 161),
        _ if d.iter().filter(|&&x| x == 1).count() >= 2 => return json!({"reason":"phase"}),
        _ => return json!({"reason":"unsupported"}),
    };
    json!({"cases":cases,"total":total})
}

#[cfg(test)]
mod tests {
    use super::super::{describe, Call};
    use super::*;
    fn calls(sites: &[Site], n: &[usize]) -> Vec<Value> {
        sites
            .iter()
            .zip(n)
            .map(|(s, &copies)| {
                describe(
                    s,
                    s.chr,
                    s.pos[1],
                    Ok(Call {
                        copies,
                        dp: 25,
                        gq: 50,
                        qual: 61.0,
                    }),
                )
            })
            .collect()
    }
    #[test]
    fn iris_validation_reduces_error_on_the_published_example_24() {
        // Walsh thesis Appendix, illustrative Table 1. Calibration check only.
        let observed = [0.13, 0.18, 0.69];
        let revised = eyes([1, 0, 0, 2, 1, 0]);
        for (p, q) in revised.into_iter().zip(observed) {
            assert!((p - q).abs() < 0.006);
        }
        assert!(revised.iter().all(|&p| p < 0.7));
    }
    #[test]
    fn iris_reference_examples_and_all_genotypes() {
        // Synthetic dosage vectors checked independently against the printed coefficients.
        for (d, expected) in [
            ([2, 0, 2, 2, 0, 0], [0.950019, 0.029562, 0.020419]),
            ([1, 0, 0, 2, 1, 0], [0.133033, 0.174268, 0.692699]),
            ([0, 0, 0, 0, 0, 0], [0.000044, 0.006000, 0.993956]),
        ] {
            let mut rows = calls(&EYE_SITES, &d);
            rows.reverse();
            let report = predict("eyes", &rows);
            for (i, score) in expected.iter().enumerate() {
                assert!((report["scores"][i].as_f64().unwrap() - score).abs() < 1e-6);
            }
            rows[1]["status"] = json!("quality");
            assert!(predict("eyes", &rows)["scores"].is_null());
        }
        for mut n in 0..729 {
            let d = std::array::from_fn(|_| {
                let r = n % 3;
                n /= 3;
                r
            });
            let p = eyes(d);
            assert!(p.iter().all(|v| *v > 0.0 && *v < 1.0));
            assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        }
    }
    #[test]
    fn hair_dimensions_require_their_own_complete_calls() {
        let mut rows = calls(&HAIR_SITES, &[2, 0, 0, 0, 2, 0]);
        let out = predict("hair", &rows);
        assert_eq!(out["red"]["cases"], 2973);
        assert!((out["pigment"].as_f64().unwrap() - 18534.4).abs() < 1e-6);
        assert!((melanin([2, 0, 2]) - 4486.6).abs() < 1e-6);
        rows[0]["status"] = json!("missing");
        assert!(predict("hair", &rows)["red"].is_null());
        assert!(predict("hair", &rows)["pigment"].is_number());
        rows.push(rows[3].clone());
        assert!(predict("hair", &rows)["pigment"].is_null());
        assert_eq!(red_tint([1, 1, 0])["reason"], "phase");
        assert_eq!(red_tint([0, 0, 0])["reason"], "unsupported");
        assert_eq!(red_tint([0, 0, 2])["total"], 161);
    }
}
