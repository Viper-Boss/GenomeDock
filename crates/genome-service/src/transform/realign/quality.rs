// SPDX-License-Identifier: AGPL-3.0-only
//! Common denominators from samtools flagstat JSON. Include both QC groups.
//! Duplicate and vendor QC flags are not restored; never compare their rates.
use super::*;

// HTSlib on Windows can truncate a multibyte absolute reference path when
// loading its FAI for CRAM decoding. Only use relative names for the two
// fixed files inside the raw-read encoder's private working directory.
#[cfg(windows)]
fn read_pack_flagstat(
    tools: &Tools,
    input: &Path,
    reference: Option<&Path>,
    threads: u32,
) -> AppResult<Vec<ToolCommand>> {
    let dir = input.parent().ok_or_else(verify_error)?;
    let cram = Path::new("result.cram");
    let fasta = Path::new("target_reference_id.fa");
    if !tools.samtools.is_absolute()
        || !dir.is_absolute()
        || input != dir.join(cram)
        || reference != Some(dir.join(fasta).as_path())
    {
        return Err(verify_error());
    }
    Ok(tools
        .flagstat(cram, Some(fasta), threads)
        .into_iter()
        .map(|cmd| cmd.current_dir(dir))
        .collect())
}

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
        #[cfg(not(windows))]
        let pipeline = tools.flagstat(input, reference, threads);
        #[cfg(windows)]
        let pipeline = if ctx.job.kind == JobKind::ReadsCram {
            read_pack_flagstat(tools, input, reference, threads)?
        } else {
            tools.flagstat(input, reference, threads)
        };
        let res = ctx.run_tools(pipeline, stage, Some(input.into()), vec![]).await?;
        Ok(Self::parse(&res.stdout_text())?)
    }
}
#[cfg(windows)]
#[test]
fn windows_sample_qc_uses_only_fixed_names_in_its_private_folder() {
    let mut tools = Tools {
        samtools: "C:/tools/samtools.exe".into(),
        bgzip: None,
        tabix: None,
        ref_cache: "C:/tools/local-cache".into(),
    };
    let root = PathBuf::from("C:/").join("临".repeat(145)).join(".reads-part-abcdef");
    let input = root.join("result.cram");
    let fasta = root.join("target_reference_id.fa");
    let commands = read_pack_flagstat(&tools, &input, Some(&fasta), 1).unwrap();
    assert_eq!(commands.len(), 2);
    assert!(commands
        .iter()
        .all(|c| c.cwd.as_ref() == Some(&root) && c.program.is_absolute()));
    assert_eq!(commands[0].args.last().unwrap(), "result.cram");
    assert!(commands[0].args.iter().any(|arg| arg == "target_reference_id.fa"));
    assert!(commands[0].envs.iter().any(|(key, _)| key == "REF_PATH"));
    assert!(read_pack_flagstat(&tools, &input, Some(Path::new("D:/target_reference_id.fa")), 1).is_err());
    assert!(read_pack_flagstat(&tools, &root.join("other.cram"), Some(&fasta), 1).is_err());
    tools.samtools = "samtools.exe".into();
    assert!(read_pack_flagstat(&tools, &input, Some(&fasta), 1).is_err());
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
