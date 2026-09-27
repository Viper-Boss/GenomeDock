// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Anonymous usage statistics on the NKN blockchain.
//!
//! How it works
//! ------------
//! * On first start every installation generates a random ed25519 key
//!   locally. Its NKN wallet address (`NKN…`) is shown in the UI. The key
//!   holds no funds and is not linked to any personal data.
//! * Unless the user switched it off, once every 24 hours the app signs three zero-fee
//!   `SUBSCRIBE` transactions, one per topic, whose on-chain expiry differs:
//!
//!   | topic                    | expiry        | blocks (20 s) |
//!   |--------------------------|---------------|---------------|
//!   | `genomedock.usage.24h`   | 2 days        | 8 640         |
//!   | `genomedock.usage.30d`   | 31 days       | 133 920       |
//!   | `genomedock.usage.90d`   | 91 days       | 393 120       |
//!
//!   Re-subscribing refreshes the expiry, so a subscriber stays counted
//!   until it has been silent for longer than the window.
//! * `getsubscriberscount` on each topic then yields the number of distinct
//!   installations seen in roughly the last 24 h / 30 d / 90 d.
//!
//! Only the public key, topic and duration are published — no genome data,
//! file names, IP-derived data or hardware identifiers. NKN's maximum
//! subscription duration is 400 000 blocks, so the 91-day window fits.
//! Block time is ~20 s on average; windows are therefore approximate.
//!
//! Transaction format (verified against nknorg/nkn `transaction.go`,
//! `signature.go`, `program.go`, `common/uint160.go`):
//! * signed bytes = sha256( u32le(payload.type) ‖ varbytes(payload.data) ‖
//!   u64le(nonce) ‖ u64le(fee) ‖ varbytes(attributes) ), ed25519
//! * program.code = 0x20 ‖ pubkey ‖ 0xAC, program.parameter = 0x40 ‖ sig
//! * address = base58( 0x02b825 ‖ ripemd160(sha256(code)) ‖ checksum4 )

use ed25519_dalek::{Signer, SigningKey};
use rand::RngCore;
use ripemd::Ripemd160;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

pub const SUBSCRIBE_TYPE: u64 = 6;
/// Seconds per NKN block used to convert days → blocks.
pub const BLOCK_SECONDS: u32 = 20;
pub const MAX_SUBSCRIBE_DURATION: u32 = 400_000;

/// Default public seed RPC endpoints (as used by nkn-sdk-go).
pub const DEFAULT_RPC: &[&str] = &[
    "https://mainnet-rpc-node-0001.nkn.org/mainnet/api/wallet",
    "http://seed.nkn.org:30003",
    "http://mainnet-seed-0001.nkn.org:30003",
    "http://mainnet-seed-0002.nkn.org:30003",
    "http://mainnet-seed-0003.nkn.org:30003",
    "http://mainnet-seed-0004.nkn.org:30003",
];

#[derive(Debug, Clone, Copy, Serialize)]
pub struct UsageTopic {
    pub key: &'static str,
    pub topic: &'static str,
    pub expiry_days: u32,
}

impl UsageTopic {
    pub fn duration_blocks(&self) -> u32 {
        (self.expiry_days * 86_400 / BLOCK_SECONDS).min(MAX_SUBSCRIBE_DURATION)
    }
}

pub const TOPICS: [UsageTopic; 3] = [
    UsageTopic {
        key: "day",
        topic: "genomedock.usage.24h",
        expiry_days: 2,
    },
    UsageTopic {
        key: "month",
        topic: "genomedock.usage.30d",
        expiry_days: 31,
    },
    UsageTopic {
        key: "quarter",
        topic: "genomedock.usage.90d",
        expiry_days: 91,
    },
];

/// Interval between heartbeats ("24 小时一签").
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug)]
pub struct NknError(pub String);

impl std::fmt::Display for NknError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NknError {}

type R<T> = Result<T, NknError>;

// ---------------------------------------------------------------- identity

pub struct Identity {
    key: SigningKey,
}

#[derive(Serialize, Deserialize)]
struct IdentityFile {
    /// 32-byte ed25519 seed, hex
    seed: String,
    created_at: String,
}

impl Identity {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Identity {
            key: SigningKey::from_bytes(&seed),
        }
    }

    pub fn generate() -> Self {
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        Self::from_seed(seed)
    }

    /// Load the identity file or create it (first start). Returns
    /// `(identity, created_now)`.
    pub fn load_or_create(path: &Path, now_rfc3339: &str) -> std::io::Result<(Self, bool)> {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(f) = serde_json::from_str::<IdentityFile>(&text) {
                if let Ok(bytes) = hex::decode(f.seed.trim()) {
                    if let Ok(seed) = <[u8; 32]>::try_from(bytes.as_slice()) {
                        return Ok((Self::from_seed(seed), false));
                    }
                }
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "corrupt NKN identity file",
            ));
        }
        let id = Self::generate();
        let f = IdentityFile {
            seed: hex::encode(id.key.to_bytes()),
            created_at: now_rfc3339.to_string(),
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&f)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok((id, true))
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.public_key())
    }

    pub fn program_code(&self) -> Vec<u8> {
        program_code(&self.public_key())
    }

    pub fn address(&self) -> String {
        address_from_pubkey(&self.public_key())
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        self.key.sign(msg).to_bytes()
    }
}

pub fn program_code(pubkey: &[u8; 32]) -> Vec<u8> {
    let mut c = Vec::with_capacity(34);
    c.push(32);
    c.extend_from_slice(pubkey);
    c.push(0xAC); // CHECKSIG
    c
}

pub fn program_hash(code: &[u8]) -> [u8; 20] {
    let sha = Sha256::digest(code);
    Ripemd160::digest(sha).into()
}

pub fn address_from_pubkey(pubkey: &[u8; 32]) -> String {
    let mut data = vec![0x02, 0xb8, 0x25];
    data.extend_from_slice(&program_hash(&program_code(pubkey)));
    let check = Sha256::digest(Sha256::digest(&data));
    data.extend_from_slice(&check[..4]);
    bs58::encode(data).into_string()
}

pub fn is_valid_address(addr: &str) -> bool {
    let Ok(data) = bs58::decode(addr).into_vec() else {
        return false;
    };
    if data.len() != 27 || data[..3] != [0x02, 0xb8, 0x25] {
        return false;
    }
    let check = Sha256::digest(Sha256::digest(&data[..23]));
    check[..4] == data[23..]
}

// ------------------------------------------------------------- serialization

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn pb_bytes(out: &mut Vec<u8>, field: u64, data: &[u8]) {
    if data.is_empty() {
        return; // proto3 omits defaults
    }
    put_varint(out, (field << 3) | 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

fn pb_varint(out: &mut Vec<u8>, field: u64, v: u64) {
    if v == 0 {
        return;
    }
    put_varint(out, field << 3);
    put_varint(out, v);
}

/// NKN `serialization.WriteVarBytes`.
fn nkn_var_bytes(out: &mut Vec<u8>, data: &[u8]) {
    let n = data.len() as u64;
    if n < 0xFD {
        out.push(n as u8);
    } else if n <= 0xFFFF {
        out.push(0xFD);
        out.extend_from_slice(&(n as u16).to_le_bytes());
    } else if n <= 0xFFFF_FFFF {
        out.push(0xFE);
        out.extend_from_slice(&(n as u32).to_le_bytes());
    } else {
        out.push(0xFF);
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(data);
}

#[derive(Debug, Clone)]
pub struct SubscribeParams<'a> {
    pub topic: &'a str,
    pub identifier: &'a str,
    pub duration: u32,
    pub meta: &'a [u8],
    pub nonce: u64,
    pub fee: i64,
    /// 32 random bytes in the official SDK (makes every tx hash unique).
    pub attributes: &'a [u8],
}

pub fn subscribe_payload(pubkey: &[u8; 32], p: &SubscribeParams) -> Vec<u8> {
    let mut s = Vec::new();
    pb_bytes(&mut s, 1, pubkey);
    pb_bytes(&mut s, 2, p.identifier.as_bytes());
    pb_bytes(&mut s, 3, p.topic.as_bytes());
    pb_varint(&mut s, 5, p.duration as u64);
    pb_bytes(&mut s, 6, p.meta);
    s
}

/// Bytes whose sha256 is signed (`Transaction.SerializeUnsigned`).
pub fn unsigned_bytes(payload_type: u64, payload_data: &[u8], nonce: u64, fee: i64, attributes: &[u8]) -> Vec<u8> {
    let mut w = Vec::new();
    w.extend_from_slice(&(payload_type as u32).to_le_bytes());
    nkn_var_bytes(&mut w, payload_data);
    w.extend_from_slice(&nonce.to_le_bytes());
    w.extend_from_slice(&(fee as u64).to_le_bytes());
    nkn_var_bytes(&mut w, attributes);
    w
}

/// Build and sign a SUBSCRIBE transaction; returns the protobuf encoded
/// `pb.Transaction` ready for `sendrawtransaction`.
pub fn build_subscribe_tx(id: &Identity, p: &SubscribeParams) -> Vec<u8> {
    let pubkey = id.public_key();
    let data = subscribe_payload(&pubkey, p);
    let attributes = p.attributes;
    let to_sign = Sha256::digest(unsigned_bytes(SUBSCRIBE_TYPE, &data, p.nonce, p.fee, attributes));
    let sig = id.sign(&to_sign);

    let mut payload = Vec::new();
    pb_varint(&mut payload, 1, SUBSCRIBE_TYPE);
    pb_bytes(&mut payload, 2, &data);

    let mut unsigned = Vec::new();
    pb_bytes(&mut unsigned, 1, &payload);
    pb_varint(&mut unsigned, 2, p.nonce);
    pb_varint(&mut unsigned, 3, p.fee as u64);
    pb_bytes(&mut unsigned, 4, attributes);

    let mut parameter = Vec::with_capacity(65);
    parameter.push(64);
    parameter.extend_from_slice(&sig);
    let mut program = Vec::new();
    pb_bytes(&mut program, 1, &id.program_code());
    pb_bytes(&mut program, 2, &parameter);

    let mut tx = Vec::new();
    pb_bytes(&mut tx, 1, &unsigned);
    pb_bytes(&mut tx, 2, &program);
    tx
}

// ----------------------------------------------------------------------- RPC

#[derive(Clone)]
pub struct Rpc {
    endpoints: Vec<String>,
    http: reqwest::Client,
}

#[derive(Debug, Deserialize)]
struct NonceResp {
    #[serde(default)]
    nonce: u64,
    #[serde(default, rename = "nonceInTxPool")]
    nonce_in_tx_pool: u64,
}

impl Rpc {
    pub fn new(endpoints: Vec<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("GenomeDock/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client");
        Rpc { endpoints, http }
    }

    pub fn default_endpoints() -> Self {
        Self::new(DEFAULT_RPC.iter().map(|s| s.to_string()).collect())
    }

    pub async fn call(&self, method: &str, params: serde_json::Value) -> R<serde_json::Value> {
        let body = serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params, "id": "genomedock"});
        let mut last = String::from("no RPC endpoint configured");
        for ep in &self.endpoints {
            let resp = match self.http.post(ep).json(&body).send().await {
                Ok(r) => r,
                Err(e) => {
                    last = format!("{ep}: {e}");
                    continue;
                }
            };
            let v: serde_json::Value = match resp.json().await {
                Ok(v) => v,
                Err(e) => {
                    last = format!("{ep}: {e}");
                    continue;
                }
            };
            if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
                // Application level error: do not try other nodes.
                let msg = err.get("message").and_then(|m| m.as_str()).unwrap_or("error");
                let data = err.get("data").and_then(|m| m.as_str()).unwrap_or("");
                return Err(NknError(format!("{method}: {msg} {data}").trim().to_string()));
            }
            return Ok(v.get("result").cloned().unwrap_or(serde_json::Value::Null));
        }
        Err(NknError(format!("{method}: all NKN RPC endpoints failed ({last})")))
    }

    pub async fn nonce(&self, address: &str) -> R<u64> {
        let v = self
            .call("getnoncebyaddr", serde_json::json!({"address": address}))
            .await?;
        let n: NonceResp = serde_json::from_value(v).map_err(|e| NknError(e.to_string()))?;
        Ok(n.nonce.max(n.nonce_in_tx_pool))
    }

    pub async fn send_raw_tx(&self, tx: &[u8]) -> R<String> {
        let v = self
            .call("sendrawtransaction", serde_json::json!({"tx": hex::encode(tx)}))
            .await?;
        Ok(v.as_str().unwrap_or_default().to_string())
    }

    pub async fn subscribers_count(&self, topic: &str) -> R<u64> {
        let v = self
            .call(
                "getsubscriberscount",
                serde_json::json!({"topic": topic, "subscriberHashPrefix": ""}),
            )
            .await?;
        v.as_u64().ok_or_else(|| NknError(format!("unexpected count: {v}")))
    }

    pub async fn latest_block_height(&self) -> R<u64> {
        let v = self.call("getlatestblockheight", serde_json::json!({})).await?;
        v.as_u64().ok_or_else(|| NknError(format!("unexpected height: {v}")))
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub day: Option<u64>,
    pub month: Option<u64>,
    pub quarter: Option<u64>,
}

/// Fetch the three counters.
pub async fn fetch_counts(rpc: &Rpc) -> R<Counts> {
    let mut c = Counts::default();
    for t in TOPICS {
        let n = rpc.subscribers_count(t.topic).await?;
        match t.key {
            "day" => c.day = Some(n),
            "month" => c.month = Some(n),
            _ => c.quarter = Some(n),
        }
    }
    Ok(c)
}

/// Sign and submit the three subscriptions ("check in"). Returns tx hashes.
pub async fn heartbeat(id: &Identity, rpc: &Rpc, meta: &[u8]) -> R<Vec<String>> {
    let mut nonce = rpc.nonce(&id.address()).await?;
    let mut hashes = Vec::new();
    for t in TOPICS {
        let mut attributes = [0u8; 32];
        rand::rng().fill_bytes(&mut attributes);
        let tx = build_subscribe_tx(
            id,
            &SubscribeParams {
                topic: t.topic,
                identifier: "",
                duration: t.duration_blocks(),
                meta,
                nonce,
                fee: 0,
                attributes: &attributes,
            },
        );
        match rpc.send_raw_tx(&tx).await {
            Ok(h) => hashes.push(h),
            // A renewal already pending in the pool counts as done.
            Err(e) if e.0.to_ascii_lowercase().contains("duplicate") => {}
            Err(e) => return Err(e),
        }
        nonce += 1;
    }
    Ok(hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GO_ADDR7: &str = "NKNWWokPmQdnqf12uvaHwQZ3ZJZW3zaG2Cw1";
    const GO_ADDR1: &str = "NKNYmsC2xFvjvdxBqgvgRqx88C3vhtecfqah";
    const GO_TX: &str = "0a650a3f0806123b0a208a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c1a1467656e6f6d65646f636b2e75736167652e32346828c04310052220090909090909090909090909090909090909090909090909090909090909090912670a22208a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5cac124140cebd67625db1c05cde12f15d1decef02d7d21d8c9c7cc4e9ea690c018ec45d515a910ade31344baa2e395cb34a7acb51ef23d344530ec6aff6f60935b1067903";

    #[test]
    fn durations_fit_chain_limit() {
        let d: Vec<u32> = TOPICS.iter().map(|t| t.duration_blocks()).collect();
        assert_eq!(d, vec![8_640, 133_920, 393_120]);
        assert!(d.iter().all(|&b| b <= MAX_SUBSCRIBE_DURATION));
        for t in TOPICS {
            // AllowSubscribeTopicRegex: ^[A-Za-z0-9][A-Za-z0-9-_.+]{2,254}$
            assert!(t.topic.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c)));
        }
    }

    /// Reference vectors produced by the official Go implementation
    /// (github.com/nknorg/nkn/v2 v2.2.5: vault.NewAccountWithSeed,
    /// transaction.NewSubscribeTransaction, signature.SignBySigner) with
    /// seed = [1u8; 32], nonce 5, fee 0, attributes = [9u8; 32].
    #[test]
    fn matches_official_go_implementation() {
        assert_eq!(Identity::from_seed([7u8; 32]).address(), GO_ADDR7);
        let id = Identity::from_seed([1u8; 32]);
        assert_eq!(id.address(), GO_ADDR1);
        let attrs = [9u8; 32];
        let tx = build_subscribe_tx(
            &id,
            &SubscribeParams {
                topic: "genomedock.usage.24h",
                identifier: "",
                duration: 8640,
                meta: b"",
                nonce: 5,
                fee: 0,
                attributes: &attrs,
            },
        );
        assert_eq!(hex::encode(tx), GO_TX);
    }

    #[test]
    fn address_format() {
        let id = Identity::from_seed([7u8; 32]);
        let a = id.address();
        assert!(a.starts_with("NKN"), "{a}");
        assert_eq!(a.len(), 36);
        assert!(is_valid_address(&a));
        let mut bad = a.clone();
        bad.pop();
        bad.push(if a.ends_with('1') { '2' } else { '1' });
        assert!(!is_valid_address(&bad));
    }

    #[test]
    fn identity_persists() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("nkn.json");
        let (a, created) = Identity::load_or_create(&p, "t").unwrap();
        assert!(created);
        let (b, created2) = Identity::load_or_create(&p, "t").unwrap();
        assert!(!created2);
        assert_eq!(a.address(), b.address());
    }

    #[test]
    fn tx_signature_verifies() {
        use ed25519_dalek::{Signature, Verifier};
        let id = Identity::from_seed([1u8; 32]);
        let attrs = [9u8; 32];
        let p = SubscribeParams {
            topic: "genomedock.usage.24h",
            identifier: "",
            duration: 8640,
            meta: b"",
            nonce: 5,
            fee: 0,
            attributes: &attrs,
        };
        let tx = build_subscribe_tx(&id, &p);
        let data = subscribe_payload(&id.public_key(), &p);
        let digest = Sha256::digest(unsigned_bytes(SUBSCRIBE_TYPE, &data, 5, 0, &attrs));
        // signature is the last 64 bytes of the encoded tx
        let sig = Signature::from_slice(&tx[tx.len() - 64..]).unwrap();
        id.key.verifying_key().verify(&digest, &sig).unwrap();
    }
}
