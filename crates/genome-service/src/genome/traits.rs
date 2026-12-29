// SPDX-License-Identifier: AGPL-3.0-only
//! Local, opt-in observations at selected human variants. Optional research models require separate opt-in.
//! The caller holds a window slot and verifies profile consent before and after.
use super::{mismatch, personal::Source, window::capture, App, AppError, AppResult, Path, Value};
use genome_core::{dictionary, fasta::ContigDigest};
use genome_tools::ToolCommand;
use serde_json::json;

mod abo;
mod additional;
pub(super) mod height_pgs;
mod models;
mod polygenic;
#[cfg(test)]
mod tests;

struct Site {
    rs: &'static str,
    gene: &'static str,
    chr: &'static str,
    // 1-based forward-strand placements, GRCh37 then GRCh38.
    pos: [u64; 2],
    reference: &'static str,
    alt: &'static str,
    zh: &'static str,
    en: &'static str,
    source: &'static str,
}

// Ensembl REST variation/human/{rsid}, primary mappings at grch37.rest.ensembl.org
// and rest.ensembl.org. The pairs below explicitly exclude other reported ALTs.
const ABO: &str = "https://pmc.ncbi.nlm.nih.gov/articles/PMC11631141/";
const HAIR: &str = "https://doi.org/10.1038/s41467-018-07691-z";
const EYES: &str = "https://doi.org/10.1038/s41598-026-44580-8";

const BLOOD_SITES: [Site; 3] = [
    Site {
        rs: "rs8176746",
        gene: "ABO",
        chr: "9",
        pos: [136131322, 133255935],
        reference: "G",
        alt: "T",
        zh: "该位点的 T 是常见 B 相关标记。只看这个位点无法确认完整的 ABO 单倍型或血型。",
        en: "T is associated with common B alleles. This site alone cannot establish the full ABO haplotype or blood group.",
        source: ABO,
    },
    Site {
        rs: "rs8176747",
        gene: "ABO",
        chr: "9",
        pos: [136131315, 133255928],
        reference: "C",
        alt: "G",
        zh: "G 是另一处常见 B 相关标记。不同人群中标记间的关联有所差异。此组合不覆盖全部 O 相关变异、稀有亚型或 RhD。",
        en: "G is another common B marker. Linkage with other ABO markers varies by population. These markers do not cover all O-associated variants, rare subgroups or RhD.",
        source: ABO,
    },
    Site {
        rs:"rs8176719",
        gene:"ABO",
        chr:"9",
        pos:[136132908,133257521],
        reference:"T",
        alt:"TC",
        zh:"此处采用正链 VCF 的 T→TC 表示。含常见 O 相关缺失的是较短的 T，不能将插入的 C 当作缺失。仅凭这一标记不能判定 O 型。",
        en:"In the forward-strand T to TC representation, the shorter T carries the common O-associated deletion. The inserted C is not the deletion. This site cannot establish type O.",
        source:"https://pubs.broadinstitute.org/mammals/haploreg/detail_v4.2.php?id=rs8176719",
    },
];
const MELANIN: &str = "https://doi.org/10.4172/2157-7145.1000139";
const IRIS: &str = "https://pubmed.ncbi.nlm.nih.gov/21813346/";
const HAIR_SITES: [Site; 6] = [
    Site {
        rs: "rs1805007",
        gene: "MC1R",
        chr: "16",
        pos: [89986117, 89919709],
        reference: "C",
        alt: "T",
        zh: "英国生物样本库的欧洲血统研究中，T（R151C）与红发相关。其他基因也有影响，无法据此确定个人发色。",
        en: "In a UK Biobank study of European ancestry, T (R151C) was associated with red hair. Other genes also contribute. Individual colour remains undetermined.",
        source: HAIR,
    },
    Site {
        rs: "rs1805008",
        gene: "MC1R",
        chr: "16",
        pos: [89986144, 89919736],
        reference: "C",
        alt: "T",
        zh: "英国生物样本库的欧洲血统研究中，T（R160W）与红发相关。人群关联不能直接用于推断个人或其他人群的发色。",
        en: "In a UK Biobank study of European ancestry, T (R160W) was associated with red hair. This association cannot predict an individual's hair colour or be generalised to other populations.",
        source: HAIR,
    },
Site{rs:"rs1805009",gene:"MC1R",chr:"16",pos:[89986546,89920138],reference:"G",alt:"C",source:HAIR,zh:"C（D294H）与红发相关。仅对有队列记录的特定组合展示观察人数。",en:"C (D294H) is associated with red hair. Cohort counts cover selected patterns only."},
Site{rs:"rs16891982",gene:"SLC45A2",chr:"5",pos:[33951693,33951588],reference:"C",alt:"G",source:MELANIN,zh:"用于估计头发总黑色素的三位点模型，单独不能确定发色。",en:"One input to the three-marker hair pigment model. It cannot determine colour alone."},
Site{rs:"rs1426654",gene:"SLC24A5",chr:"15",pos:[48426484,48134287],reference:"A",alt:"G",source:MELANIN,zh:"用于估计头发总黑色素的三位点模型，单独不能确定发色。",en:"One input to the three-marker hair pigment model. It cannot determine colour alone."},
Site{rs:"rs12913832",gene:"HERC2",chr:"15",pos:[28365618,28120472],reference:"A",alt:"G",source:MELANIN,zh:"用于估计头发总黑色素的三位点模型，单独不能确定发色。",en:"One input to the three-marker hair pigment model. It cannot determine colour alone."},
];
const EYE_SITES: [Site; 6] = [
    Site {
        rs: "rs12913832",
        gene: "HERC2",
        chr: "15",
        pos: [28365618, 28120472],
        reference: "A",
        alt: "G",
        zh: "加拿大欧洲血统队列用 G/G 分组研究浅色虹膜。这段区域调节 OCA2，单个基因型不能确定眼睛颜色。",
        en: "A Canadian cohort of European ancestry used G/G to study a light-eye genetic background. This region regulates OCA2. The genotype alone does not determine eye colour.",
        source: EYES,
    },
    Site {
        rs: "rs1800407",
        gene: "OCA2",
        chr: "15",
        pos: [28230318, 27985172],
        reference: "C",
        alt: "T",
        zh: "在加拿大欧洲血统队列的特定 HERC2 背景中，T 与较浅的虹膜颜色相关。这一关联不保证适用于其他人群。",
        en: "In a Canadian cohort of European ancestry, T was associated with lighter eyes in a specific HERC2 background. This may not generalize to other populations.",
        source: EYES,
    },
Site{rs:"rs12896399",gene:"SLC24A4",chr:"14",pos:[92773663,92307319],reference:"G",alt:"T",source:IRIS,zh:"虹膜模型按正链 G 的拷贝数计入，单独不能确定瞳色。",en:"The iris model counts forward-strand G alleles. One marker cannot establish colour."},
Site{rs:"rs16891982",gene:"SLC45A2",chr:"5",pos:[33951693,33951588],reference:"C",alt:"G",source:IRIS,zh:"虹膜模型按正链 C 的拷贝数计入，单独不能确定瞳色。",en:"The iris model counts forward-strand C alleles. One marker cannot establish colour."},
Site{rs:"rs1393350",gene:"TYR",chr:"11",pos:[89011046,89277878],reference:"G",alt:"A",source:IRIS,zh:"虹膜模型按正链 A 的拷贝数计入，单独不能确定瞳色。",en:"The iris model counts forward-strand A alleles. One marker cannot establish colour."},
Site{rs:"rs12203592",gene:"IRF4",chr:"6",pos:[396321,396321],reference:"C",alt:"T",source:IRIS,zh:"虹膜模型按正链 T 的拷贝数计入，单独不能确定瞳色。",en:"The iris model counts forward-strand T alleles. One marker cannot establish colour."},
];

struct Call {
    copies: usize,
    dp: u32,
    gq: u32,
    qual: f64,
}

fn evaluate(raw: &[u8], site: &Site, chr: &str, pos: u64) -> Result<Call, &'static str> {
    evaluate_pair(raw, Some(site.rs), site.reference, site.alt, chr, pos)
}

fn evaluate_pair(
    raw: &[u8],
    rs: Option<&str>,
    expected_ref: &str,
    expected_alt: &str,
    chr: &str,
    pos: u64,
) -> Result<Call, &'static str> {
    let mut lines = std::str::from_utf8(raw).map_err(|_| "mismatch")?.lines();
    let line = lines.next().ok_or("missing")?;
    if lines.next().is_some() {
        return Err("duplicate");
    }
    let mut cols = line.split('\t');
    let [name, locus, id, reference, alt, qual, filter, _, keys, sample] =
        std::array::from_fn(|_| cols.next().unwrap_or(""));
    if name != chr
        || locus.parse::<u64>() != Ok(pos)
        || reference != expected_ref
        || alt != expected_alt
        || rs.is_some_and(|rs| id.split(';').any(|s| s.starts_with("rs") && s != rs))
        || cols.next().is_some()
    {
        return Err("mismatch");
    }
    let mut gt = None;
    let mut dp = None;
    let mut gq = None;
    let mut ft = None;
    let mut fields = sample.split(':');
    for key in keys.split(':') {
        let value = fields.next().unwrap_or(".");
        let target = match key {
            "GT" => &mut gt,
            "GQ" => &mut gq,
            "DP" => &mut dp,
            "FT" => &mut ft,
            _ => continue,
        };
        if target.replace(value).is_some() {
            return Err("mismatch");
        }
    }
    if fields.next().is_some() {
        return Err("mismatch");
    }
    let copies = match gt {
        Some("0/0" | "0|0") => 0,
        Some("0/1" | "1/0" | "0|1" | "1|0") => 1,
        Some("1/1" | "1|1") => 2,
        _ => return Err("genotype"),
    };
    let dp = dp.and_then(|x| x.parse::<u32>().ok()).ok_or("quality")?;
    let gq = gq.and_then(|x| x.parse::<u32>().ok()).ok_or("quality")?;
    let qual = qual.parse::<f64>().map_err(|_| "quality")?;
    if filter != "PASS" || ft.is_some_and(|x| x != "PASS") || dp < 10 || gq < 30 || !qual.is_finite() || qual < 30. {
        return Err("quality");
    }
    Ok(Call { copies, dp, gq, qual })
}

fn describe(site: &Site, chr: &str, pos: u64, result: Result<Call, &'static str>) -> Value {
    let mut row = json!({
        "rs":site.rs,"gene":site.gene,"chr":chr,"pos":pos,"reference":site.reference,"alt":site.alt,
        "status":"called","genotype":null,"qual":null,"dp":null,"gq":null,"source":site.source,
        "summary_zh":"","summary_en":""
    });
    match result {
        Err(reason) => row["status"] = json!(reason),
        Ok(call) => {
            let n = call.copies;
            let a = if n == 2 { site.alt } else { site.reference };
            let b = if n == 0 { site.reference } else { site.alt };
            row["genotype"] = json!(format!("{a}/{b}"));
            row["dp"] = json!(call.dp);
            row["gq"] = json!(call.gq);
            row["qual"] = json!(call.qual);
            row["summary_zh"] = json!(format!("本次记录中有 {n} 份 {} 等位基因。{}", site.alt, site.zh));
            row["summary_en"] = json!(format!(
                "{} allele count in this call is {n} of 2. {}",
                site.alt, site.en
            ));
        }
    }
    row
}

fn chromosome<'a>(seq: &'a [ContigDigest], assembly: &str, name: &str) -> Option<&'a str> {
    let mut matches = seq
        .iter()
        .filter(|r| r.name.strip_prefix("chr").unwrap_or(&r.name) == name);
    let r = matches.next()?;
    (matches.next().is_none() && dictionary::matches_primary(assembly, r)).then_some(&r.name)
}

fn view(engine: &Path, path: &Path, region: &str) -> ToolCommand {
    // Preserve FORMAT keys so missing sample DP/GQ never fall back to INFO.
    // Include overlapping records to avoid treating a second, spanning allele as unambiguous.
    ToolCommand::new(engine)
        .args(["view", "-H", "--regions-overlap", "1", "-r", region])
        .arg(path)
}

fn catalog(topic: &str) -> AppResult<&'static [Site]> {
    Ok(match topic {
        "blood" => &BLOOD_SITES,
        "hair" => &HAIR_SITES,
        "eyes" => &EYE_SITES,
        "texture" => &additional::TEXTURE,
        "earwax" => &additional::EARWAX,
        "lactose" => &additional::LACTOSE,
        "height" => &additional::HEIGHT,
        "skin" => &additional::SKIN,
        "alcohol" => &additional::ALCOHOL,
        _ => return Err(AppError::invalid("请选择支持的特征", "Choose a supported trait")),
    })
}

// The chip carries no per-call depth, quality, phasing or verified REF.
// Expose observations only, never pass these through a VCF prediction model.
pub(super) fn chip_markers(assembly: &str, calls: &std::collections::HashMap<(u8, u64), [u8; 2]>) -> Value {
    let mut rows = Vec::new();
    for topic in [
        "eyes", "hair", "texture", "earwax", "blood", "skin", "lactose", "alcohol", "height",
    ] {
        let Ok(sites) = catalog(topic) else { continue };
        for s in sites {
            let pos = s.pos[usize::from(assembly == "GRCh38")];
            let call = s.chr.parse::<u8>().ok().and_then(|chr| calls.get(&(chr, pos)));
            let (status, genotype) = match call {
                _ if s.reference.len() != 1 || s.alt.len() != 1 => ("unsupported", None),
                None => ("unknown", None),
                Some(pair)
                    if pair
                        .iter()
                        .all(|b| *b == s.reference.as_bytes()[0] || *b == s.alt.as_bytes()[0]) =>
                {
                    (
                        "observed",
                        Some(format!("{}/{}", char::from(pair[0]), char::from(pair[1]))),
                    )
                }
                Some(_) => ("mismatch", None),
            };
            rows.push(
                json!({"topic":topic,"rs":s.rs,"gene":s.gene,"status":status,"genotype":genotype,
                "zh":s.zh,"en":s.en,"source":s.source}),
            );
        }
    }
    Value::Array(rows)
}

pub(super) async fn inspect(app: &App, src: &Source, topic: &str, predict: bool) -> AppResult<Value> {
    let sites = catalog(topic)?;
    let sites = if !predict && matches!(topic, "eyes" | "hair") {
        &sites[..2]
    } else {
        sites
    };
    let (assembly, rows) = read_sites(app, src, sites).await?;
    let mut report = json!({"assembly":assembly,"topic":topic,"edition":if predict {2} else {1}});
    if predict {
        report["prediction"] = models::predict(topic, &rows);
        if topic == "eyes" {
            report["edition"] = json!(3);
        }
    }
    report["rows"] = Value::Array(rows);
    Ok(report)
}

// Separate from inspect() and the historic bundled report. The caller
// must verify the additional opt-in before reading the expanded panel.
pub(super) async fn inspect_polygenic(app: &App, src: &Source, topic: &str) -> AppResult<Value> {
    let model = match topic {
        "height" => polygenic::Model::Height,
        "skin" => polygenic::Model::Skin,
        _ => {
            return Err(AppError::invalid(
                "仅支持身高或皮肤明度研究",
                "Choose height or skin lightness",
            ))
        }
    };
    let (assembly, rows) = read_sites(app, src, model.sites()).await?;
    let prediction = model.predict(&rows);
    Ok(json!({"assembly":assembly,"topic":topic,"edition":4,"prediction":prediction,"rows":rows}))
}

async fn read_sites(app: &App, src: &Source, sites: &[Site]) -> AppResult<(&'static str, Vec<Value>)> {
    let assembly = src
        .assembly
        .filter(|a| matches!(*a, "GRCh37" | "GRCh38"))
        .ok_or_else(mismatch)?;
    let mut rows = Vec::with_capacity(sites.len());
    for site in sites {
        let pos = site.pos[usize::from(assembly == "GRCh38")];
        let Some(chr) = chromosome(&src.sequences, assembly, site.chr) else {
            rows.push(describe(site, site.chr, pos, Err("contig")));
            continue;
        };
        let region = format!("{chr}:{pos}-{pos}");
        let fasta = capture(app, app.tools().await?.sam().arg("faidx").arg(&src.fasta).arg(&region)).await?;
        let expected = format!(">{region}");
        let mut lines = std::str::from_utf8(&fasta).map_err(|_| mismatch())?.lines();
        if lines.next() != Some(expected.as_str())
            || !lines
                .next()
                .is_some_and(|base| base.eq_ignore_ascii_case(site.reference))
            || lines.next().is_some()
        {
            return Err(mismatch());
        }
        let data = capture(app, view(&src.engine, &src.path, &region)).await?;
        rows.push(describe(site, chr, pos, evaluate(&data, site, chr, pos)));
    }
    Ok((assembly, rows))
}
