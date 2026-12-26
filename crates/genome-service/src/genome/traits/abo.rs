// SPDX-License-Identifier: AGPL-3.0-only
//! Common-pattern research candidates only. No serological typing,
//! RhD, rare or weak subgroup, cis-AB, FUT1 or transfusion interpretation.
//!
//! Three-marker studies: <https://pmc.ncbi.nlm.nih.gov/articles/PMC12432810/>
//! and <https://pmc.ncbi.nlm.nih.gov/articles/PMC12208603/>.
//! Forward strand and insertion direction:
//! <https://pubs.broadinstitute.org/mammals/haploreg/detail_v4.2.php?id=rs8176719>
//! <https://blooddatabase.isbtweb.org/allele/ABO%2ABEL.03>
//! For ambiguity of the deletion/B double heterozygote see
//! <https://pmc.ncbi.nlm.nih.gov/articles/PMC3732019/> (genotype table, note c).
use super::BLOOD_SITES;
use serde_json::Value;

// Consume the quality-filtered output of describe(). A missing row
// never contributes zero and all positions must match one assembly.
fn dosage(rows: &[Value], rs: &str, build: usize) -> Option<u8> {
    let site = BLOOD_SITES.iter().find(|s| s.rs == rs)?;
    let row = rows.iter().find(|r| r["rs"] == rs)?;
    if row["status"] != "called"
        || row["gene"] != site.gene
        || !matches!(row["chr"].as_str(), Some("chr9" | "9"))
        || row["pos"].as_u64()? != site.pos[build]
        || row["reference"] != site.reference
        || row["alt"] != site.alt
    {
        return None;
    }
    let (a, b) = row["genotype"].as_str()?.split_once('/')?;
    [a, b].into_iter().try_fold(0, |n, allele| {
        if allele == site.reference {
            Some(n)
        } else if allele == site.alt {
            Some(n + 1)
        } else {
            None
        }
    })
}

fn classify(rows: &[Value]) -> Result<&'static str, &'static str> {
    if rows.len() != 3 || rows.iter().any(|r| r["chr"] != rows[0]["chr"]) {
        return Err("insufficient");
    }
    // On both builds rs8176719 REF=T already carries c.261delG.
    // ALT=TC counts copies lacking that common deletion. The B-associated
    // alleles on the genomic forward strand are rs8176746:T and rs8176747:G.
    let (intact, b1, b2) = (0..2)
        .find_map(|build| {
            Some((
                dosage(rows, "rs8176719", build)?,
                dosage(rows, "rs8176746", build)?,
                dosage(rows, "rs8176747", build)?,
            ))
        })
        .ok_or("insufficient")?;
    match (intact, b1, b2) {
        (0, 0, 0) => Ok("O"),
        (1 | 2, 0, 0) => Ok("A"),
        (2, 2, 2) => Ok("B"),
        (2, 1, 1) => Ok("AB"),
        // Unphased B markers could be on the deleted copy. Do not
        // choose BO over AO on the basis of population frequencies.
        (1, 1, 1) => Err("phase"),
        // Inconsistent B markers or an atypical deletion background.
        _ => Err("conflict"),
    }
}

pub(super) fn predict(rows: &[Value]) -> Option<&'static str> {
    classify(rows).ok()
}

pub(super) fn reason(rows: &[Value]) -> Option<&'static str> {
    classify(rows).err()
}

#[cfg(test)]
mod tests {
    use super::super::{describe, evaluate};
    use super::*;
    use serde_json::json;

    // Use real REF/ALT/GT parsing and the production JSON shape.
    fn panel(build: usize, doses: [usize; 3]) -> Vec<Value> {
        ["rs8176719", "rs8176746", "rs8176747"]
            .into_iter()
            .zip(doses)
            .map(|(rs, n)| {
                let site = BLOOD_SITES.iter().find(|s| s.rs == rs).unwrap();
                let chr = ["9", "chr9"][build];
                let pos = site.pos[build];
                let gt = ["0/0", "1|0", "1/1"][n];
                let line = format!(
                    "{chr}\t{pos}\t{rs}\t{}\t{}\t60\tPASS\t.\tGT:DP:GQ\t{gt}:28:46\n",
                    site.reference, site.alt
                );
                describe(site, chr, pos, evaluate(line.as_bytes(), site, chr, pos))
            })
            .collect()
    }

    #[test]
    fn complete_diploid_grid_on_both_builds() {
        for build in 0..=1 {
            for intact in 0..=2 {
                for b1 in 0..=2 {
                    for b2 in 0..=2 {
                        let rows = panel(build, [intact, b1, b2]);
                        let expected = if b1 != b2 || b1 > intact {
                            Err("conflict")
                        } else if intact == 1 && b1 == 1 {
                            Err("phase")
                        } else if intact == 0 {
                            Ok("O")
                        } else if b1 == 0 {
                            Ok("A")
                        } else if b1 == 2 {
                            Ok("B")
                        } else {
                            Ok("AB")
                        };
                        assert_eq!(
                            predict(&rows),
                            expected.ok(),
                            "build {build}, non-deletion {intact}, B {b1}/{b2}"
                        );
                        assert_eq!(reason(&rows), expected.err());
                    }
                }
            }
        }
    }

    #[test]
    fn shorter_allele_is_the_deletion_and_phase_is_never_imputed() {
        let oo = panel(1, [0, 0, 0]);
        assert_eq!(oo[0]["genotype"], "T/T");
        assert_eq!(oo[0]["pos"], 133257521);
        assert_eq!(predict(&oo), Some("O"));
        let aa = panel(0, [2, 0, 0]);
        assert_eq!(aa[0]["pos"], 136132908);
        assert_eq!(aa[0]["genotype"], "TC/TC");
        assert_eq!(predict(&aa), Some("A"));
        let bb = panel(1, [2, 2, 2]);
        assert_eq!(bb[1]["genotype"], "T/T");
        assert_eq!(bb[2]["genotype"], "G/G");
        assert_eq!(predict(&bb), Some("B"));
        let ambiguous = panel(1, [1, 1, 1]);
        assert_eq!(ambiguous[0]["genotype"], "T/TC");
        assert_eq!(predict(&ambiguous), None);
        assert_eq!(reason(&ambiguous), Some("phase"));
    }

    #[test]
    fn malformed_partial_duplicate_or_mixed_panels_abstain() {
        let rows = panel(1, [2, 1, 1]);
        assert_eq!(predict(&rows), Some("AB"));
        assert_eq!(predict(&[]), None);
        assert_eq!(predict(&rows[..2]), None);
        assert_eq!(predict(&[rows.clone(), rows.clone()].concat()), None);
        for i in 0..3 {
            for (key, value) in [
                ("status", json!("quality")),
                ("status", json!("missing")),
                ("status", json!("duplicate")),
                ("status", json!("contig")),
                ("status", json!("mismatch")),
                ("status", json!("genotype")),
                ("genotype", Value::Null),
                ("genotype", json!("./.")),
                ("genotype", json!("A/T/G")),
                ("genotype", json!("T")),
                ("gene", json!("other")),
                ("chr", json!("9")),
                ("reference", json!("N")),
                ("alt", json!(".")),
                ("rs", rows[(i + 1) % 3]["rs"].clone()),
                ("pos", panel(0, [2, 1, 1])[i]["pos"].clone()),
            ] {
                let mut changed = rows.clone();
                changed[i][key] = value;
                assert_eq!(predict(&changed), None, "{i} {key}");
                assert_eq!(reason(&changed), Some("insufficient"));
            }
        }
    }
}
