// SPDX-License-Identifier: AGPL-3.0-only
//! Common denominators from samtools flagstat JSON. Include both QC groups.
//! Duplicate and vendor QC flags are not restored; never compare their rates.
use super::*;

#[derive(Debug, serde::Serialize)]
pub(super) struct Quality {
    pub primary: u64,
    pub mapped: u64,
    pub unmapped: u64,
    pub paired: u64,
    pub proper: u64,
    pub singletons: u64,
    pub supplementary: u64,
}

impl Quality {
    fn parse(raw: &str) -> AppResult<Self> {
        let v: Value = serde_json::from_str(raw).map_err(|_| verify_error())?;
        let total = |key: &str| -> AppResult<u64> {
            let a = v["QC-passed reads"][key].as_u64().ok_or_else(verify_error)?;
            let b = v["QC-failed reads"][key].as_u64().ok_or_else(verify_error)?;
            a.checked_add(b).ok_or_else(verify_error)
        };
        let primary = total("primary")?;
        let mapped = total("primary mapped")?;
        let paired = total("paired in sequencing")?;
        let proper = total("properly paired")?;
        let singletons = total("singletons")?;
        if primary == 0 || mapped > primary || paired > primary || proper > paired || singletons > paired {
            return Err(verify_error());
        }
        Ok(Self {
            primary,
            mapped,
            unmapped: primary - mapped,
            paired,
            proper,
            singletons,
            supplementary: total("supplementary")?,
        })
    }
    pub async fn measure(
        ctx: &Ctx,
        tools: &Tools,
        input: &Path,
        reference: Option<&Path>,
        threads: u32,
    ) -> FResult<Self> {
        let stage = if reference.is_some() {
            "QC · before"
        } else {
            "QC · after"
        };
        ctx.check_cancel()?;
        let res = ctx
            .run_tools(
                tools.flagstat(input, reference, threads),
                stage,
                Some(input.into()),
                vec![],
            )
            .await?;
        Ok(Self::parse(&res.stdout_text())?)
    }
}
#[test]
fn qc_includes_failed_and_rejects_missing_counts() {
    let mut counts = json!({"primary":2,"primary mapped":1,"paired in sequencing":0,"properly paired":0,"singletons":0,"supplementary":1});
    let combine = |v: &Value| json!({"QC-passed reads":v,"QC-failed reads":v}).to_string();
    let q = Quality::parse(&combine(&counts)).unwrap();
    assert_eq!((q.primary, q.mapped, q.unmapped, q.supplementary), (4, 2, 2, 2));
    counts["primary mapped"] = Value::Null;
    assert!(Quality::parse(&combine(&counts)).is_err());
    counts["primary mapped"] = json!(3);
    assert!(Quality::parse(&combine(&counts)).is_err());
}
