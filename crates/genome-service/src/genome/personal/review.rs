// SPDX-License-Identifier: AGPL-3.0-only
//! Recheck bookmarked alleles against the active profile before comparing
//! two local snapshots. Never collect the notebook text or return raw calls.
use super::*;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufWriter, Write};

const MAX_FAVORITES: usize = 500;
const MAX_RESPONSE: usize = 6 << 20;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Favorite {
    chr: String,
    pos: u32,
    reference: String,
    alt: String,
}

fn favorites(db: &Connection, profile: &str) -> AppResult<Vec<Favorite>> {
    binding(db, profile)?;
    let mut stmt = db
        .prepare("SELECT target FROM personal_notes WHERE profile=? AND favorite=1 ORDER BY target LIMIT 501")
        .map_err(AppError::internal)?;
    let mut rows = stmt.query([profile]).map_err(AppError::internal)?;
    let mut out = Vec::new();
    let mut count = 0;
    while let Some(row) = rows.next().map_err(AppError::internal)? {
        count += 1;
        if count > MAX_FAVORITES {
            return Err(invalid());
        }
        let raw = row.get_ref(0).map_err(|_| invalid())?.as_str().map_err(|_| invalid())?;
        let target: Target = serde_json::from_str(raw).map_err(|_| invalid())?;
        if key(&target)? != raw {
            return Err(invalid());
        }
        if let Target::Variant {
            chr,
            pos,
            reference,
            alt,
        } = target
        {
            out.push(Favorite {
                chr,
                pos: pos.try_into().map_err(|_| invalid())?,
                reference,
                alt,
            });
        }
    }
    out.sort();
    Ok(out)
}

// The locus picker needs unique coordinates, not the alleles or the notebook.
pub(super) fn coordinates(db: &Connection, id: &str) -> AppResult<Value> {
    let mut sites = favorites(db, id)?;
    sites.dedup_by(|a, b| a.chr == b.chr && a.pos == b.pos);
    Ok(Value::Array(
        sites.into_iter().map(|s| json!({"chr":s.chr, "pos":s.pos})).collect(),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Unverified,
    NotCalled,
    Filtered,
    Unsupported,
    TooMany,
    Ok,
}
#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    site: Favorite,
    status: Status,
    before: Vec<Value>,
    after: Vec<Value>,
}

type Position = (String, u32);
type Regions = BTreeMap<Position, u32>;

// The longest REF at a given position suffices to verify all shorter ones.
// Custom and alternate contigs must not inherit a build just from their name.
fn regions(sites: &[Favorite], src: &Source, build: &str) -> Regions {
    let mut lengths = HashMap::new();
    for seq in &src.sequences {
        if dictionary::matches_primary(build, seq) {
            lengths.insert(seq.name.as_str(), seq.length);
        }
    }
    let mut out = Regions::new();
    for s in sites {
        let Some(end) = s.pos.checked_add(s.reference.len() as u32 - 1) else {
            continue;
        };
        if lengths.get(s.chr.as_str()).is_some_and(|len| u64::from(end) <= *len) {
            let at = out.entry((s.chr.clone(), s.pos)).or_default();
            *at = (*at).max(end);
        }
    }
    out
}

// Keep sensitive coordinates out of command lines, URLs and logs. Both
// private, exclusively created target files are removed on drop.
fn lists(dir: &Path, ranges: &Regions) -> AppResult<(tempfile::NamedTempFile, tempfile::NamedTempFile)> {
    let fa = tempfile::Builder::new().suffix(".regions").tempfile_in(dir)?;
    let vcf = tempfile::Builder::new().suffix(".tsv").tempfile_in(dir)?;
    {
        let mut a = BufWriter::new(fa.as_file());
        let mut b = BufWriter::new(vcf.as_file());
        for ((chr, pos), end) in ranges {
            writeln!(a, "{chr}:{pos}-{end}")?;
            writeln!(b, "{chr}\t{pos}\t{pos}")?;
        }
        a.flush()?;
        b.flush()?;
    }
    Ok((fa, vcf))
}

fn parse_reference(ranges: &Regions, raw: &[u8]) -> AppResult<BTreeMap<Position, Vec<u8>>> {
    let mut seq = BTreeMap::new();
    let mut lines = std::str::from_utf8(raw).map_err(|_| mismatch())?.lines().peekable();
    for ((chr, pos), end) in ranges {
        if lines.next() != Some(format!(">{chr}:{pos}-{end}").as_str()) {
            return Err(mismatch());
        }
        let mut bases = Vec::new();
        while let Some(line) = lines.next_if(|s| !s.starts_with('>')) {
            if line.is_empty() || bases.len() + line.len() > 100 {
                return Err(mismatch());
            }
            bases.extend_from_slice(line.as_bytes());
        }
        if bases.len() != (*end - *pos + 1) as usize {
            return Err(mismatch());
        }
        bases.make_ascii_uppercase();
        seq.insert((chr.clone(), *pos), bases);
    }
    if lines.next().is_some() {
        return Err(mismatch());
    }
    Ok(seq)
}

fn recheck(sites: Vec<Favorite>, ranges: &Regions, fa: &[u8], vcf: &[u8]) -> AppResult<Vec<Row>> {
    let reference = parse_reference(ranges, fa)?;
    let mut calls: BTreeMap<Position, Vec<usize>> = BTreeMap::new();
    let mut result = Vec::with_capacity(sites.len());
    for site in sites {
        let loc = (site.chr.clone(), site.pos);
        let verified = reference
            .get(&loc)
            .is_some_and(|bases| bases.starts_with(site.reference.as_bytes()));
        if verified {
            calls.entry(loc).or_default().push(result.len())
        }
        result.push(Row {
            site,
            status: if verified {
                Status::NotCalled
            } else {
                Status::Unverified
            },
            before: vec![],
            after: vec![],
        });
    }
    let mut seen = vec![false; result.len()];
    for (n, line) in std::str::from_utf8(vcf).map_err(|_| invalid())?.lines().enumerate() {
        if n >= 10_000 || line.len() > 64 * 1024 {
            return Err(dense());
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        let [chr, pos, r, raw_alt, filter, gt] = fields.as_slice() else {
            return Err(invalid());
        };
        let pos = pos.parse::<u32>().map_err(|_| invalid())?;
        let loc = (chr.to_string(), pos);
        if !ranges.contains_key(&loc) {
            return Err(mismatch());
        }
        let Some(indices) = calls.get(&loc) else { continue };
        let alts = raw_alt.split(',').collect::<Vec<_>>();
        if alts.len() > 500 {
            return Err(dense());
        }
        let called = if gt.split(['|', '/']).count() > 2 || alts.iter().any(|alt| !dna(alt) || alt == r) {
            None
        } else {
            called(gt, alts.len())?
        };
        // Allele numbers start at 1. Reserve 0 for an ambiguous duplicate.
        let mut by_alt = HashMap::with_capacity(alts.len());
        for (j, alt) in alts.iter().enumerate() {
            by_alt.entry(*alt).and_modify(|v| *v = 0).or_insert(j + 1);
        }
        for &i in indices {
            let row = &mut result[i];
            if row.site.reference != *r {
                continue;
            }
            let Some(&at) = by_alt.get(row.site.alt.as_str()) else {
                continue;
            };
            // Ambiguous repeated records, missing alleles and non-PASS filters
            // do not qualify as confirmed calls for this review.
            row.status = if seen[i] || at == 0 {
                Status::Unsupported
            } else if let Some(values) = &called {
                if !values.contains(&at) {
                    Status::NotCalled
                } else if *filter != "PASS" {
                    Status::Filtered
                } else {
                    Status::Ok
                }
            } else {
                Status::Unsupported
            };
            seen[i] = true;
        }
    }
    Ok(result)
}

fn annotate(base: &Path, build: &str, from: &str, to: &str, rows: Vec<Row>) -> AppResult<Value> {
    if from.eq_ignore_ascii_case(to) {
        return Err(invalid());
    }
    let (a, _) = clinvar::batch::validate(base, from, build)?;
    let (b, _) = clinvar::batch::validate(base, to, build)?;
    let mut response = json!({"assembly":build,"from":from,"to":to,"rows":[]});
    let mut used = response.to_string().len();
    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        if row.status == Status::Ok {
            let s = &row.site;
            let lookup = |db: &Connection| clinvar::review_evidence(db, &s.chr, s.pos, &s.reference, &s.alt);
            if let (Some(before), Some(after)) = (lookup(&a)?, lookup(&b)?) {
                row.before = before;
                row.after = after;
            } else {
                row.status = Status::TooMany;
            }
        }
        let entry = serde_json::to_value(row).map_err(|_| invalid())?;
        used += entry.to_string().len() + usize::from(!out.is_empty());
        if used > MAX_RESPONSE {
            return Err(dense());
        }
        out.push(entry);
    }
    response["rows"] = Value::Array(out);
    Ok(response)
}

pub(super) async fn handle(
    app: &App,
    profile: String,
    b: Binding,
    src: Source,
    snapshot: HtsSnapshot,
    pair: Option<(String, String)>,
) -> AppResult<Value> {
    let id = profile.clone();
    let sites = app.db.call(move |db| favorites(db, &id)).await?;
    let result = if let Some((from, to)) = pair {
        let build = src.assembly.ok_or_else(mismatch)?;
        if sites.is_empty()
            || from == to
            || [&from, &to]
                .iter()
                .any(|s| s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
        {
            return Err(invalid());
        }
        let ranges = regions(&sites, &src, build);
        let base = app.cfg.private_dir();
        let (fa, vcf) = if ranges.is_empty() {
            (vec![], vec![])
        } else {
            let (regions, tsv) = lists(&base, &ranges)?;
            let sam = app
                .tools()
                .await?
                .sam()
                .args(["faidx", "-r"])
                .arg(regions.path())
                .arg(&src.fasta);
            let bc = ToolCommand::new(&src.engine)
                .args([
                    "query",
                    "--regions-overlap",
                    "0",
                    "-f",
                    "%CHROM\t%POS\t%REF\t%ALT\t%FILTER[\t%GT]\n",
                    "-R",
                ])
                .arg(tsv.path())
                .arg(&src.path);
            tokio::try_join!(capture(app, sam), capture(app, bc))?
        };
        let selected = sites.clone();
        let result = tokio::task::spawn_blocking(move || {
            let rows = recheck(selected, &ranges, &fa, &vcf)?;
            annotate(&base, build, &from, &to, rows)
        })
        .await
        .map_err(|_| invalid())??;
        let after = revalidate(app, &b, &snapshot).await?;
        if after.assembly != src.assembly || regions(&sites, &after, build) != regions(&sites, &src, build) {
            return Err(conflict());
        }
        result
    } else {
        json!({"favorite_count":sites.len(),"assembly":src.assembly})
    };
    app.db
        .call(move |db| {
            if binding(db, &profile)? != b || favorites(db, &profile)? != sites {
                return Err(conflict());
            }
            Ok(result)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use genome_core::fasta::ContigDigest;

    fn site(pos: u32, alt: &str) -> Favorite {
        Favorite {
            chr: "1".into(),
            pos,
            reference: "A".into(),
            alt: alt.into(),
        }
    }

    fn input() -> Source {
        Source {
            path: PathBuf::new(),
            fasta: PathBuf::new(),
            engine: PathBuf::new(),
            fingerprint: String::new(),
            locus_format: String::new(),
            sequences: vec![ContigDigest {
                name: "1".into(),
                length: 249250621,
                md5: "1b22b98cdeb4a9304cb5d48026a85128".into(),
            }],
            assembly: Some("GRCh37"),
        }
    }

    #[test]
    fn verify_call_filter_and_reference_before_lookup() {
        use Status::*;
        let sites = vec![
            site(1, "G"),
            site(1, "T"),
            site(2, "G"),
            site(3, "G"),
            site(4, "G"),
            site(5, "G"),
            site(6, "G"),
            site(7, "G"),
            site(8, "G"),
            site(9, "G"),
            site(10, "G"),
            site(11, "G"),
            site(12, "G"),
            site(300_000_000, "G"),
        ];
        let src = input();
        let ranges = regions(&sites, &src, "GRCh37");
        assert_eq!(ranges.len(), 12);
        assert!(regions(&sites, &src, "GRCh38").is_empty());
        let fa = (1..=12)
            .map(|i| format!(">1:{i}-{i}\n{}\n", if i == 5 { "C" } else { "a" }))
            .collect::<String>();
        let vcf=b"1\t1\tA\tG,T\tPASS\t1|2\n1\t2\tA\tG\tq10\t0/1\n1\t3\tA\tG\tPASS\t./1\n1\t4\tA\tG\tPASS\t0/0\n1\t5\tA\tG\tPASS\t0/1\n1\t6\tA\tG\tPASS\t0/1\n1\t6\tA\tG\tPASS\t0/1\n1\t7\tA\tG\tPASS\t0/0/1\n1\t8\tA\tG,G\tPASS\t1/2\n1\t9\tA\tG\t.\t1\n1\t10\tA\tG,T\tPASS\t0/2\n1\t11\tA\tG\tPASS\t1\n";
        let rows = recheck(sites.clone(), &ranges, fa.as_bytes(), vcf).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.status).collect::<Vec<_>>(),
            [
                Ok,
                Ok,
                Filtered,
                Unsupported,
                NotCalled,
                Unverified,
                Unsupported,
                Unsupported,
                Unsupported,
                Filtered,
                NotCalled,
                Ok,
                NotCalled,
                Unverified
            ]
        );
        assert!(recheck(sites.clone(), &ranges, fa.as_bytes(), b"2\t2\tA\tG\tPASS\t0/1\n").is_err());
        assert!(recheck(sites.clone(), &ranges, fa.as_bytes(), b"1\t1\tA\tG\tPASS\t0/2\n").is_err());
        assert!(recheck(sites, &ranges, b"", vcf).is_err());
    }

    #[test]
    fn deduplicate_positions_but_verify_each_ref() {
        let mut long = site(1, "T");
        long.reference = "A".repeat(100);
        let sites = vec![site(1, "G"), long];
        let ranges = regions(&sites, &input(), "GRCh37");
        let dir = tempfile::tempdir().unwrap();
        {
            let (fa, vcf) = lists(dir.path(), &ranges).unwrap();
            assert_eq!(std::fs::read_to_string(fa.path()).unwrap(), "1:1-100\n");
            assert_eq!(std::fs::read_to_string(vcf.path()).unwrap(), "1\t1\t1\n");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let fa = format!(">1:1-100\n{}\n{}C\n", "A".repeat(60), "A".repeat(39));
        let rows = recheck(sites, &ranges, fa.as_bytes(), b"1\t1\tA\tG\tPASS\t1\n").unwrap();
        assert_eq!(rows[0].status, Status::Ok);
        assert_eq!(rows[1].status, Status::Unverified);
    }

    #[test]
    fn bookmarks_are_scoped_and_body_free() {
        let db = genome_storage::Db::open_in_memory().unwrap();
        db.with(|c| {
            for id in ["a", "b"] {
                c.execute(
                    "INSERT INTO personal_profiles VALUES (?1,?1,?1,'r','f','yes','today')",
                    [id],
                )
                .unwrap();
                for (target, favorite) in [
                    (Target::Journal, true),
                    (
                        Target::Variant {
                            chr: "1".into(),
                            pos: if id == "a" { 1 } else { 2 },
                            reference: "A".into(),
                            alt: "G".into(),
                        },
                        true,
                    ),
                    (
                        Target::Variant {
                            chr: "1".into(),
                            pos: 3,
                            reference: "A".into(),
                            alt: "C".into(),
                        },
                        false,
                    ),
                ] {
                    mutate(
                        c,
                        Request::Save {
                            id: id.into(),
                            body: "never-return".into(),
                            favorite,
                            target,
                        },
                    )?;
                }
            }
            assert_eq!(favorites(c, "a")?, [site(1, "G")]);
            assert_eq!(favorites(c, "b")?, [site(2, "G")]);
            mutate(
                c,
                Request::Consent {
                    id: "a".into(),
                    allow: false,
                },
            )?;
            assert_eq!(favorites(c, "a").unwrap_err().code, ErrorCode::Forbidden);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn two_databases_or_no_evidence_and_no_partial_output() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        for (sha, n) in [(&a, 1), (&b, 51)] {
            let db = Connection::open(dir.path().join(format!("clinvar-{sha}.sqlite"))).unwrap();
            db.execute_batch("CREATE TABLE meta(data TEXT); CREATE TABLE evidence(chrom TEXT,pos INTEGER,ref TEXT,alt TEXT,variation INTEGER,classification TEXT,review TEXT,conflicts TEXT,condition TEXT);").unwrap();
            db.execute(
                "INSERT INTO meta VALUES(?)",
                [json!({"source":"ClinVar","assembly":"GRCh37","sha256":sha}).to_string()],
            )
            .unwrap();
            for _ in 0..n {
                db.execute(
                    "INSERT INTO evidence VALUES('1',1,'A','G',1,'first',null,null,null)",
                    [],
                )
                .unwrap();
            }
            db.execute(
                "INSERT INTO evidence VALUES('1',2,'A','G',2,?,null,null,null)",
                [if n == 1 { "one" } else { "two" }],
            )
            .unwrap();
        }
        let sample = || {
            vec![1, 2, 3]
                .into_iter()
                .map(|pos| Row {
                    site: site(pos, "G"),
                    status: if pos == 3 { Status::Filtered } else { Status::Ok },
                    before: vec![],
                    after: vec![],
                })
                .collect()
        };
        let out = annotate(dir.path(), "GRCh37", &a, &b, sample()).unwrap();
        let rows = &out["rows"];
        assert_eq!(rows[0]["status"], "too_many");
        assert_eq!(rows[0]["before"], json!([]));
        assert_eq!(rows[0]["after"], json!([]));
        assert_eq!(rows[1]["before"][0]["classification"], "one");
        assert_eq!(rows[1]["after"][0]["classification"], "two");
        assert_eq!(rows[2]["before"], json!([]));
        assert!(annotate(dir.path(), "GRCh38", &a, &b, sample()).is_err());
        assert!(annotate(dir.path(), "GRCh37", &a, &a, sample()).is_err());
        assert!(annotate(dir.path(), "GRCh37", &a, &"c".repeat(64), sample()).is_err());
    }
}
