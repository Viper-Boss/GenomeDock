// SPDX-License-Identifier: AGPL-3.0-only
//! A user-provided comparison record, not a signature or a ZIP manifest.
//! Never open the archive, or resolve any filename supplied by this record.
use super::*;
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

const SAFE: u64 = (1 << 53) - 1;
const VERSION: &str = "GenomeDock-extracted-v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    entry: String,
    bytes: u64,
    sha256: String,
}

// Serde's default struct decoder can also accept positional arrays. A v1
// entry must be an object with the three explicitly named fields.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct NamedEntry(#[serde(deserialize_with = "entry")] Entry);

fn entry<'de, D: Deserializer<'de>>(d: D) -> Result<Entry, D::Error> {
    struct Named;
    impl<'de> Visitor<'de> for Named {
        type Value = Entry;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a named read entry")
        }
        fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
            Entry::deserialize(serde::de::value::MapAccessDeserializer::new(map))
        }
    }
    d.deserialize_map(Named)
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Receipt {
    ReadsZip {
        format: String,
        archive_sha256: String,
        archive_bytes: u64,
        input_bytes: u64,
        files: Vec<NamedEntry>,
    },
    InstrumentZip {
        format: String,
        archive_sha256: String,
        archive_bytes: u64,
        input_bytes: u64,
        inventory_sha256: String,
        file_count: u64,
        #[serde(deserialize_with = "formats")]
        formats: BTreeMap<String, u64>,
        skipped: u64,
    },
}

// A normal map would silently accept repeated keys. The seven public keys
// are the only values that can be persisted in a format breakdown.
fn formats<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<String, u64>, D::Error> {
    struct Formats;
    impl<'de> Visitor<'de> for Formats {
        type Value = BTreeMap<String, u64>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an instrument format breakdown")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut counts = BTreeMap::new();
            while let Some((key, n)) = map.next_entry::<String, u64>()? {
                if !matches!(
                    key.as_str(),
                    "bcl" | "bcl.gz" | "cbcl" | "fast5" | "pod5" | "blow5" | "slow5"
                ) || !(1..=40_000).contains(&n)
                    || counts.insert(key, n).is_some()
                {
                    return Err(M::Error::custom("invalid instrument format breakdown"));
                }
            }
            Ok(counts)
        }
    }
    deserializer.deserialize_map(Formats)
}

fn digest(s: &str) -> bool {
    valid_digest(s) && !s.bytes().any(|b| b.is_ascii_uppercase())
}

impl Receipt {
    fn valid(&self) -> bool {
        match self {
            Self::ReadsZip {
                format,
                archive_sha256,
                archive_bytes,
                input_bytes,
                files,
            } => {
                format == VERSION
                    && digest(archive_sha256)
                    && (1..=SAFE).contains(archive_bytes)
                    && (1..=SAFE).contains(input_bytes)
                    && (1..=2).contains(&files.len())
                    && files.iter().enumerate().all(|(i, NamedEntry(f))| {
                        recovered::fixed_name(i, &f.entry).is_some()
                            && (1..=SAFE).contains(&f.bytes)
                            && digest(&f.sha256)
                    })
                    && files.iter().map(|NamedEntry(f)| f.bytes).sum::<u64>() == *input_bytes
            }
            Self::InstrumentZip {
                format,
                archive_sha256,
                archive_bytes,
                input_bytes,
                inventory_sha256,
                file_count,
                formats,
                skipped,
            } => {
                format == VERSION
                    && digest(archive_sha256)
                    && (1..=SAFE).contains(archive_bytes)
                    && *input_bytes <= 8 << 40
                    && digest(inventory_sha256)
                    && (1..=40_000).contains(file_count)
                    && *skipped <= 100_000 - file_count
                    && formats.values().sum::<u64>() == *file_count
            }
        }
    }
}

// Use typed deserialization before constructing a Value so duplicate fields
// cannot be folded into the last one. Explicit null is not a legacy request.
pub(crate) fn parse<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    let receipt = Receipt::deserialize(d).map_err(|_| D::Error::custom("invalid extraction receipt"))?;
    if !receipt.valid() {
        return Err(D::Error::custom("invalid extraction receipt"));
    }
    Ok(Some(json!(receipt)))
}

pub(super) async fn bind(app: &App, id: &str, receipt: &Value) -> AppResult<JobKind> {
    // Revalidate even for programmatic service callers that bypass HTTP.
    let kind = match Receipt::deserialize(receipt).map_err(|_| invalid())? {
        r if !r.valid() => return Err(invalid()),
        Receipt::ReadsZip { .. } => JobKind::ReadsZip,
        Receipt::InstrumentZip { .. } => JobKind::InstrumentZip,
    };
    let source = jobs::get(app, id).await?;
    let p = &source.params;
    let request = &p["request"];
    let result = source.result.as_ref().ok_or_else(invalid)?;
    let portable = &request["portable"];
    let hash = portable["sha256"].as_str().filter(|s| digest(s)).ok_or_else(invalid)?;
    if source.kind != JobKind::PackVerify
        || source.state != JobState::Completed
        || p["portable"] != true
        || p.get("recovered").is_some()
        || p.get("from_receipt").is_some()
        || p.get("source_job_id").is_some()
        || p.get("copy").is_some()
        || request["kind"] != "pack_verify"
        || request.get("recovered").is_some()
        || request.get("verification").is_some()
        || !portable["index_sha256"].is_null()
        || result["portable"] != true
        || result["verified"] != true
        || result.get("recovered").is_some()
        || result.get("from_receipt").is_some()
        || result.get("source_job_id").is_some()
        || result["index_bytes"] != 0
    {
        return Err(invalid());
    }
    // Consult only the private stored path. No disk access to the old ZIP
    // is necessary, even if it was moved after verifying its bytes.
    let selected = folder::source(app, id).await?;
    if !Path::new(&selected)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        return Err(invalid());
    }
    if receipt["archive_sha256"] != hash || receipt["archive_bytes"] != result["bytes"] {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "解包清单与本机已复查 ZIP 的字节数或 SHA-256 不符",
            "The receipt does not match the size or SHA-256 of the ZIP verified here.",
        ));
    }
    Ok(kind)
}
