// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Opt-in planning over a closed vocabulary. No model ever receives the
//! conversation, file context or tools, and this module cannot execute a plan.

use crate::App;
use genome_core::{AppError, AppResult, ErrorCode};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Client, Request, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

pub const MAX_INPUT: usize = 4096;
const MAX_RESPONSE: usize = 64 * 1024;
const DEADLINE: Duration = Duration::from_secs(25);
const SIGNALS: &[&str] = &[
    "overview",
    "files",
    "jobs",
    "sha256",
    "quickcheck",
    "reads_zip",
    "reads_cram",
    "instrument_zip",
    "qc_report",
    "run_qc",
    "chart",
    "pdf",
    "help",
    "unknown",
];
const INSTRUCTIONS: &str = "Select and order the supplied intent codes for a local workspace. \
Prefer checks before processing and reports before export. Keep the input order when independent. \
Omit unknown or ambiguous intents. Return only JSON with an actions array: a unique subset of the \
supplied strings. If unsure return {\"actions\":[]}. Never add a code or any other field.";

// A recommendation is advisory only. Its goal and menu are fixed locally,
// not inferred from file metadata, the user profile or the conversation.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Goal {
    FirstSteps,
    PreserveFiles,
    SaveSpace,
    InspectQuality,
    PresentResults,
}

impl Goal {
    fn menu(self) -> &'static [&'static str] {
        match self {
            Self::FirstSteps => &["files", "sha256", "quickcheck", "overview", "run_qc"],
            Self::PreserveFiles => &["sha256", "reads_zip", "instrument_zip", "files"],
            Self::SaveSpace => &["overview", "reads_cram", "reads_zip", "files"],
            Self::InspectQuality => &["quickcheck", "run_qc", "qc_report", "chart"],
            Self::PresentResults => &["qc_report", "chart", "pdf", "jobs"],
        }
    }
}

const ADVICE: &str = "You suggest possible next steps to a beginner using a local file workspace. \
Return JSON with only an actions array of 1 to 3 different strings from options, most helpful first \
for the supplied goal. These are alternatives, not a sequence. Never add fields. No sample data is available. \
overview shows free space and counts. files lists registered inputs. jobs shows task progress. \
sha256 calculates an integrity digest. quickcheck screens the structure of an alignment. \
reads_zip and instrument_zip preserve bytes of supported inputs. reads_cram uses a verified reference \
for short reads, but changes ordering and metadata. run_qc checks alignment quality. \
qc_report views measured results. chart plots coverage. pdf previews a report.";

#[derive(Serialize)]
struct Provider {
    id: &'static str,
    models: &'static [&'static str],
    requires_key: bool,
    endpoint: &'static str,
}

const PROVIDERS: &[Provider] = &[
    Provider {
        id: "openai",
        models: &["gpt-5.4-mini"],
        requires_key: true,
        endpoint: "https://api.openai.com/v1/responses",
    },
    Provider {
        id: "deepseek",
        models: &["deepseek-flash"],
        requires_key: true,
        endpoint: "https://api.deepseek.com/chat/completions",
    },
    Provider {
        id: "ollama",
        models: &["qwen3:4b", "qwen3:8b", "llama3.2:3b"],
        requires_key: false,
        endpoint: "http://127.0.0.1:11434/api/chat",
    },
];

// No default destination or model for the opt-in compatibility adapter.
const CUSTOM: Provider = Provider {
    id: "custom",
    models: &[],
    requires_key: true,
    endpoint: "",
};

pub fn providers(app: &App) -> Value {
    json!({"providers": PROVIDERS, "custom_available":true, "offline": app.offline()})
}

// Deliberately no Debug or Serialize for the credential-bearing request.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    provider: String,
    model: String,
    api_key: Option<String>,
    #[serde(default, deserialize_with = "explicit_url")]
    base_url: Option<String>,
    signals: Vec<String>,
    #[serde(default, deserialize_with = "explicit_goal")]
    goal: Option<Goal>,
}

fn explicit_goal<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Goal>, D::Error> {
    Goal::deserialize(d).map(Some)
}

fn explicit_url<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    actions: Vec<String>,
}

fn invalid() -> AppError {
    AppError::invalid(
        "请检查供应商、API 地址、模型、密钥和操作选项",
        "Check the provider, API address, model, key and selected actions.",
    )
}

fn failed() -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_messages(
        "未能获取有效计划，请检查模型和连接后重试",
        "Could not obtain a valid plan. Check the model and connection, then retry.",
    )
}

fn is_object(bytes: &[u8]) -> bool {
    // Serde also accepts a struct's fields as an ordered JSON array.
    bytes.iter().find(|v| !v.is_ascii_whitespace()) == Some(&b'{')
}

// URL paths and model names are visible in the review screen and at the
// provider. Reject common pasted token shapes before any DNS lookup.
fn looks_like_key(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.char_indices().any(|(i, _)| {
        if i > 0 {
            let prev = lower.as_bytes()[i - 1];
            if prev.is_ascii_alphanumeric() || prev == b'_' {
                return false;
            }
        }
        ["sk-", "sk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"]
            .iter()
            .any(|p| {
                lower[i..].strip_prefix(p).is_some_and(|tail| {
                    tail.as_bytes()
                        .get(..8)
                        .is_some_and(|s| s.iter().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(b)))
                })
            })
    })
}

fn model_id(model: &str) -> bool {
    model.len() <= 128
        && model.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        && model.split('/').all(|s| !matches!(s, "" | "." | ".."))
        && !looks_like_key(model)
}

fn chat_url(raw: &str) -> AppResult<Url> {
    // Inspect the original bytes before URL parsing can remove dot segments,
    // normalize backslashes, interpret numeric hosts or strip control bytes.
    let rest = raw.strip_prefix("https://").ok_or_else(invalid)?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.strip_suffix(":443").unwrap_or(authority).to_ascii_lowercase();
    let (_, tld) = host.rsplit_once('.').ok_or_else(invalid)?;
    let prefix = path.strip_suffix('/').unwrap_or(path);
    if raw.len() > 512
        || host.len() > 253
        || tld.len() < 2
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
        || matches!(
            tld,
            "localhost"
                | "local"
                | "localdomain"
                | "internal"
                | "intranet"
                | "lan"
                | "home"
                | "arpa"
                | "onion"
                | "invalid"
                | "test"
        )
        || host.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || path.starts_with('/')
        || !prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~/-".contains(&b))
        || (!prefix.is_empty() && prefix.split('/').any(|p| matches!(p, "" | "." | "..")))
        || looks_like_key(raw)
    {
        return Err(invalid());
    }
    let mut url = Url::parse(raw).map_err(|_| invalid())?;
    if url.domain() != Some(&host) || url.port_or_known_default() != Some(443) {
        return Err(invalid());
    }
    let base = url.path().trim_end_matches('/');
    let final_path = if base.ends_with("/chat/completions") {
        base.to_owned()
    } else {
        format!("{base}/chat/completions")
    };
    url.set_path(&final_path);
    Ok(url)
}

// Narrower than the public-download policy. Exclude IANA special-purpose
// blocks (including anycast and transition addresses) and Azure platform IP.
fn public_destination(ip: IpAddr) -> bool {
    if genome_download::url_guard::is_forbidden_ip(ip) {
        return false;
    }
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [192, 0, 0, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [168, 63, 129, 16]
        ),
        IpAddr::V6(v6) => {
            let [a, b, c, ..] = v6.segments();
            // Allocated global unicast only. This also excludes mapped IPv4,
            // NAT64, loopback and local networks, regardless of embedded IP.
            match a {
                0x2001 => matches!(b,0x200..=0xfff | 0x1200..=0x4dff | 0x5000..=0x5fff | 0x8000..=0xbfff) && b != 0xdb8,
                0x2003 => b < 0x4000,
                0x2610 | 0x2620 => b < 0x200 && (a, b, c) != (0x2620, 0x4f, 0x8000),
                0x2400..=0x241f
                | 0x2600..=0x260f
                | 0x2630..=0x263f
                | 0x2800..=0x280f
                | 0x2a00..=0x2a1f
                | 0x2c00..=0x2c0f => true,
                _ => false,
            }
        }
    }
}

fn on_link(ip: IpAddr, subnet: &sysinfo::IpNetwork) -> bool {
    let common = match (ip, subnet.addr) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
        (IpAddr::V6(a), IpAddr::V6(b)) => (a.to_bits() ^ b.to_bits()).leading_zeros(),
        _ => return false,
    };
    ip == subnet.addr || common >= u32::from(subnet.prefix)
}

struct Pinned {
    domain: String,
    addresses: Vec<SocketAddr>,
}

impl Pinned {
    fn checked(domain: String, addresses: Vec<SocketAddr>, interfaces: &[sysinfo::IpNetwork]) -> AppResult<Self> {
        if addresses.is_empty()
            || addresses.len() > 32
            || interfaces.is_empty()
            || addresses.iter().any(|a| {
                a.port() != 443
                    || !public_destination(a.ip())
                    || matches!(a, SocketAddr::V6(v) if v.scope_id() != 0)
                    || interfaces.iter().any(|net| on_link(a.ip(), net))
            })
        {
            return Err(invalid());
        }
        Ok(Self { domain, addresses })
    }

    fn lookup(domain: String) -> AppResult<Self> {
        // Absolute DNS name: do not try LAN search suffixes. Keep the
        // undotted domain in the original URL for SNI and TLS verification.
        let addresses = (format!("{domain}."), 443)
            .to_socket_addrs()
            .map_err(|_| failed())?
            .take(33)
            .collect();
        let networks = sysinfo::Networks::new_with_refreshed_list();
        let local: Vec<_> = networks
            .list()
            .values()
            .flat_map(|net| net.ip_networks())
            .copied()
            .collect();
        Self::checked(domain, addresses, &local)
    }
}

// Per-client resolver with no fallback, even if the connector asks twice.
impl Resolve for Pinned {
    fn resolve(&self, name: Name) -> Resolving {
        if name.as_str() == self.domain {
            let addrs: Addrs = Box::new(self.addresses.clone().into_iter());
            Box::pin(std::future::ready(Ok(addrs)))
        } else {
            Box::pin(async { Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into()) })
        }
    }
}

struct Selection {
    provider: &'static Provider,
    model: String,
    custom: Option<Url>,
    signals: Vec<&'static str>,
    goal: Option<Goal>,
    api_key: Option<String>,
}

impl Selection {
    fn parse(raw: &[u8]) -> AppResult<Self> {
        if raw.len() > MAX_INPUT || !is_object(raw) {
            return Err(invalid());
        }
        let input: Input = serde_json::from_slice(raw).map_err(|_| invalid())?;
        let (provider, custom) = match (input.provider.as_str(), input.base_url) {
            ("custom", Some(url)) if model_id(&input.model) => {
                let endpoint = chat_url(&url)?;
                let key = input.api_key.as_deref().ok_or_else(invalid)?;
                let contains_key = |s: &str| {
                    key.len() >= 8
                        && s.as_bytes()
                            .windows(key.len())
                            .any(|v| v.eq_ignore_ascii_case(key.as_bytes()))
                };
                if input.model.eq_ignore_ascii_case(key)
                    || url.split('/').skip(3).any(|part| part.eq_ignore_ascii_case(key))
                    || contains_key(&input.model)
                    || contains_key(&url)
                {
                    return Err(invalid());
                }
                (&CUSTOM, Some(endpoint))
            }
            (id, None) => {
                let provider = PROVIDERS
                    .iter()
                    .find(|p| p.id == id && p.models.contains(&input.model.as_str()))
                    .ok_or_else(invalid)?;
                (provider, None)
            }
            _ => return Err(invalid()),
        };
        match &input.api_key {
            Some(key)
                if provider.requires_key
                    && (1..=512).contains(&key.len())
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) => {}
            None if !provider.requires_key => {}
            _ => return Err(invalid()),
        }
        if !(1..=6).contains(&input.signals.len()) {
            return Err(invalid());
        }
        let mut signals = Vec::new();
        for id in input.signals {
            let code = SIGNALS.iter().copied().find(|s| *s == id).ok_or_else(invalid)?;
            if signals.contains(&code) {
                return Err(invalid());
            }
            signals.push(code);
        }
        if input.goal.is_some_and(|g| g.menu() != signals.as_slice()) {
            return Err(invalid());
        }
        Ok(Self {
            provider,
            goal: input.goal,
            model: input.model,
            custom,
            signals,
            api_key: input.api_key,
        })
    }

    fn request(&self, pin: Option<Pinned>) -> AppResult<(Client, Request)> {
        let builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .https_only(self.provider.requires_key)
            .connect_timeout(Duration::from_secs(5))
            .timeout(DEADLINE);
        let (builder, url) = match (&self.custom, pin) {
            (Some(url), Some(pin)) if url.domain() == Some(pin.domain.as_str()) => {
                (builder.dns_resolver(Arc::new(pin)), url.as_str())
            }
            (None, None) => (builder, self.provider.endpoint),
            _ => return Err(invalid()),
        };
        let client = builder.build().map_err(|_| failed())?;
        let (instructions, input) = match self.goal {
            Some(goal) => (
                ADVICE,
                serde_json::to_string(&json!({"goal":goal, "options":self.signals})),
            ),
            None => (INSTRUCTIONS, serde_json::to_string(&self.signals)),
        };
        let input = input.map_err(|_| failed())?;
        let schema = json!({
            "type":"object", "additionalProperties":false, "required":["actions"],
            "properties":{"actions":{"type":"array","items":{"type":"string","enum":self.signals}}}
        });
        let messages = json!([
            {"role":"system", "content": instructions},
            {"role":"user", "content": input}
        ]);
        let body = match self.provider.id {
            "openai" => json!({
                "model":self.model, "instructions":instructions, "input":input, "store":false,
                "max_output_tokens":256, "reasoning":{"effort":"none"},
                "text":{"format":{"type":"json_schema","name":"plan","strict":true,"schema":schema}}
            }),
            "deepseek" | "custom" => {
                let mut body = json!({
                    "model":self.model, "messages":messages, "stream":false, "max_tokens":256,
                    "response_format":{"type":"json_object"}
                });
                if self.provider.id == "deepseek" {
                    body["thinking"] = json!({"type":"disabled"});
                }
                body
            }
            "ollama" => json!({
                "model":self.model, "messages":messages, "stream":false, "format":schema,
                "think":false, "options":{"num_predict":256}
            }),
            _ => return Err(invalid()),
        };
        let mut request = client.post(url).json(&body);
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        Ok((client, request.build().map_err(|_| failed())?))
    }

    fn decode(&self, body: &[u8]) -> AppResult<Plan> {
        if body.len() > MAX_RESPONSE {
            return Err(failed());
        }
        let envelope: Value = serde_json::from_slice(body).map_err(|_| failed())?;
        let text = self.output_text(&envelope).ok_or_else(failed)?;
        if text.len() > 1024 || !is_object(text.as_bytes()) {
            return Err(failed());
        }
        let plan: Plan = serde_json::from_str(text).map_err(|_| failed())?;
        if self.goal.is_some() && !(1..=3).contains(&plan.actions.len()) {
            return Err(failed());
        }
        for (i, code) in plan.actions.iter().enumerate() {
            if !self.signals.contains(&code.as_str()) || plan.actions[..i].contains(code) {
                return Err(failed());
            }
        }
        Ok(plan)
    }

    // Accept normal provider metadata but never project it into the plan.
    // Reject refusals, partial generations, tool calls and multiple candidates.
    fn output_text<'a>(&self, v: &'a Value) -> Option<&'a str> {
        if !v["error"].is_null() || !plain(v) {
            return None;
        }
        let message = match self.provider.id {
            "openai" if v["status"] == "completed" && v["incomplete_details"].is_null() => {
                let msg = only(&v["output"])?;
                let part = only(&msg["content"])?;
                if msg["type"] != "message"
                    || msg["status"] != "completed"
                    || msg["role"] != "assistant"
                    || part["type"] != "output_text"
                    || !only_keys(msg, &["id", "type", "role", "status", "phase", "content"])
                    || !only_keys(part, &["type", "text", "annotations", "logprobs"])
                    || part
                        .get("annotations")
                        .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
                {
                    return None;
                }
                return part["text"].as_str();
            }
            "deepseek" | "custom" => {
                let choice = only(&v["choices"])?;
                if choice["finish_reason"] != "stop" || !plain(choice) {
                    return None;
                }
                &choice["message"]
            }
            "ollama"
                if v["done"] == true
                    && v["done_reason"] == "stop"
                    && v["model"] == self.model
                    && v.get("remote_model").is_none()
                    && v.get("remote_host").is_none() =>
            {
                &v["message"]
            }
            _ => return None,
        };
        if message["role"] != "assistant"
            || !only_keys(
                message,
                &[
                    "role",
                    "content",
                    "reasoning_content",
                    "thinking",
                    "refusal",
                    "annotations",
                ],
            )
            || message
                .get("annotations")
                .is_some_and(|v| !v.as_array().is_some_and(Vec::is_empty))
            || ["reasoning_content", "thinking"]
                .iter()
                .any(|k| !message[k].is_null() && message[k] != "")
        {
            return None;
        }
        message["content"].as_str()
    }
}

fn only_keys(value: &Value, allowed: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}

fn plain(value: &Value) -> bool {
    value["refusal"].is_null() && ["tool_calls", "function_call"].iter().all(|k| value.get(k).is_none())
}

fn only(value: &Value) -> Option<&Value> {
    match value.as_array()?.as_slice() {
        [one] => Some(one),
        _ => None,
    }
}

fn check_response(status: StatusCode, size: Option<u64>) -> AppResult<()> {
    match status {
        StatusCode::OK if size.is_none_or(|n| n <= MAX_RESPONSE as u64) => Ok(()),
        StatusCode::TOO_MANY_REQUESTS => Err(AppError::new(ErrorCode::RateLimited)),
        _ => Err(failed()),
    }
}

async fn fetch(client: Client, request: Request) -> AppResult<Vec<u8>> {
    // Never log or return upstream errors, headers or bodies.
    let mut response = client.execute(request).await.map_err(|_| failed())?;
    check_response(response.status(), response.content_length())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        if chunk.len() > MAX_RESPONSE - bytes.len() {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn plan(app: &App, raw: &[u8]) -> AppResult<Plan> {
    plan_with(app, raw, Pinned::lookup, fetch).await
}

async fn plan_with<F, Fut>(
    app: &App,
    raw: &[u8],
    lookup: impl FnOnce(String) -> AppResult<Pinned> + Send + 'static,
    send: F,
) -> AppResult<Plan>
where
    F: FnOnce(Client, Request) -> Fut,
    Fut: std::future::Future<Output = AppResult<Vec<u8>>>,
{
    let selection = Selection::parse(raw)?;
    let slot = Arc::new(app.assistant_slot.clone().try_lock_owned().map_err(|_| {
        AppError::new(ErrorCode::InUse)
            .with_messages("已有计划正在生成，请稍后再试", "Planning in progress. Try again later.")
    })?);
    let work = async {
        let _online = app.online().await?;
        let pin = if let Some(url) = &selection.custom {
            let domain = url.domain().ok_or_else(invalid)?.to_owned();
            // A timed-out OS resolver may outlive its caller. Keep admission
            // and offline guards held until that blocking lookup really ends.
            let permit = app.network.clone().try_read_owned().map_err(|_| failed())?;
            let busy = slot.clone();
            let dns = tokio::task::spawn_blocking(move || {
                let _guards = (permit, busy);
                lookup(domain)
            });
            Some(
                tokio::time::timeout(Duration::from_secs(5), dns)
                    .await
                    .map_err(|_| failed())?
                    .map_err(|_| failed())??,
            )
        } else {
            None
        };
        let (client, request) = selection.request(pin)?;
        selection.decode(&send(client, request).await?)
    };
    tokio::select! {
        biased;
        _ = app.shutdown.cancelled() => Err(failed()),
        result = tokio::time::timeout(DEADLINE, work) => result.map_err(|_| failed())?,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, Mode};
    use std::sync::atomic::Ordering;

    const KEY: &str = "synthetic-key_not.a.token";

    fn no_lookup(_: String) -> AppResult<Pinned> {
        panic!("unexpected DNS lookup")
    }

    #[test]
    fn upstream_redirects_auth_failures_and_large_bodies_are_not_forwarded() {
        for code in [301, 302, 303, 307, 308, 401, 403, 500] {
            let error = check_response(StatusCode::from_u16(code).unwrap(), None).unwrap_err();
            assert_eq!(error.code, ErrorCode::EngineFailed);
            assert!(error.detail.is_none());
        }
        assert_eq!(
            check_response(StatusCode::TOO_MANY_REQUESTS, None).unwrap_err().code,
            ErrorCode::RateLimited
        );
        assert!(check_response(StatusCode::OK, Some(MAX_RESPONSE as u64 + 1)).is_err());
        assert!(check_response(StatusCode::OK, Some(MAX_RESPONSE as u64)).is_ok());
    }

    fn custom() -> Value {
        json!({"provider":"custom", "model":"vendor/model-2.1:free", "api_key":KEY,
            "base_url":"https://API.example.org:443/v1/", "signals":["run_qc","sha256"]})
    }

    #[test]
    fn custom_keeps_credentials_out_of_the_model_and_url() {
        let check = |model: &str, base: &str, key: &str| {
            let mut raw = custom();
            raw["api_key"] = json!(key);
            raw["model"] = json!(model);
            raw["base_url"] = json!(base);
            Selection::parse(raw.to_string().as_bytes())
        };
        let base = "https://api.example.org/v1";
        let model = "vendor/DeepSeek-V4.1-Flash";
        for (m, url, key) in [
            ("demo", base, "demo"),
            (model, "https://example.org/v1/demo/chat/completions", "demo"),
            ("org/xxDEMO1234yy", base, "demo1234"),
            (model, "https://example.org/v1/xxDEMO1234yy", "demo1234"),
            (model, "https://host-demo1234.example.org/v1", "DEMO1234"),
        ] {
            let error = check(m, url, key).err().unwrap();
            assert_eq!(error.code, ErrorCode::InvalidInput);
            assert!(error.detail.is_none());
            assert!(!json!(error).to_string().contains(key));
        }
        for prefix in ["sk-", "sk_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"] {
            let fake = format!("{prefix}Abc123_X");
            assert!(check(&fake, base, KEY).is_err());
            assert!(check(&format!("org/model-{}", fake.to_ascii_uppercase()), base, KEY).is_err());
            assert!(check(model, &format!("{base}/{fake}/chat/completions"), KEY).is_err());
        }
        assert!(check(model, base, KEY).is_ok());
        assert!(check("org/task-analysis", base, "task").is_ok());
        assert!(check("org/sk-mini", base, KEY).is_ok());
        assert!(check("org/ghp_short", base, KEY).is_ok());
    }

    fn subnet(addr: &str, prefix: u8) -> sysinfo::IpNetwork {
        sysinfo::IpNetwork {
            addr: addr.parse().unwrap(),
            prefix,
        }
    }

    fn mock_lookup(domain: String) -> AppResult<Pinned> {
        assert_eq!(domain, "api.example.org");
        Pinned::checked(
            domain,
            vec!["93.184.216.34:443".parse().unwrap()],
            &[subnet("192.168.0.5", 24)],
        )
    }

    #[test]
    fn custom_requires_an_explicit_https_domain_and_model() {
        for (base, endpoint) in [
            ("https://example.org", "https://example.org/chat/completions"),
            ("https://example.org/", "https://example.org/chat/completions"),
            ("https://Example.org:443/v1/", "https://example.org/v1/chat/completions"),
            (
                "https://example.org/api/openai/v1/chat/completions/",
                "https://example.org/api/openai/v1/chat/completions",
            ),
        ] {
            assert_eq!(chat_url(base).unwrap().as_str(), endpoint);
        }
        for raw in [
            "",
            "http://example.org/v1",
            "https://user:pass@example.org/",
            "https://@example.org",
            "https://example.org//",
            "https://example.org:80",
            "https://example.org:0443",
            "https://example.org:",
            "https://example.org/v1/../v2",
            "https://example.org/a/%2E%2E/b",
            "https://example.org/v1/./",
            "https://example.org//chat/completions",
            "https://example.org/\\abc",
            "https://example.org/a?key=sample",
            "https://example.org#key",
            "https://example.org/\nabc",
            "https://example.org./v1",
            "https://localhost",
            "https://machine.local",
            "https://x.internal",
            "https://example..org",
            "https://127.0.0.1",
            "https://127.1",
            "https://[::1]",
            "https://[::ffff:7f00:1]",
            "https://0x7f000001",
            "https://1.2.3.004",
            "https://100.100.100.200",
            "https://-bad.example.org",
        ] {
            assert!(chat_url(raw).is_err(), "{raw}");
        }
        for model in [
            "",
            "/model",
            "bad model",
            "a/../b",
            "a//b",
            "a/",
            "x\n",
            "a=2",
            "a?b",
            "a\\b",
        ] {
            assert!(!model_id(model));
        }
        assert!(!model_id(&"a".repeat(129)));
        let parse = |value: Value| Selection::parse(value.to_string().as_bytes());
        for field in ["api_key", "base_url", "model", "provider"] {
            let mut value = custom();
            value.as_object_mut().unwrap().remove(field);
            assert!(parse(value).is_err());
        }
        for p in PROVIDERS {
            for value in [Value::Null, json!("https://api.example.org/v1")] {
                let mut raw = input(p);
                raw["base_url"] = value;
                assert!(parse(raw).is_err());
            }
        }
    }

    #[test]
    fn custom_rejects_nonpublic_mixed_or_directly_connected_dns_answers() {
        let interfaces = [subnet("93.184.217.1", 24), subnet("2606:4700:abba::3", 64)];
        let global: SocketAddr = "93.184.216.34:443".parse().unwrap();
        let global_v6: SocketAddr = "[2606:4700:1234::1]:443".parse().unwrap();
        let check = |addresses| Pinned::checked("api.example.org".into(), addresses, &interfaces);
        assert!(check(vec![global, global_v6]).is_ok());
        assert!(check(vec![]).is_err());
        assert!(check(vec![global; 33]).is_err());
        assert!(check(vec!["93.184.216.34:80".parse().unwrap()]).is_err());
        assert!(Pinned::checked("api.example.org".into(), vec![global], &[]).is_err());
        for addr in [
            "0.0.0.0",
            "10.1.1.1",
            "172.31.20.1",
            "192.168.2.1",
            "100.100.100.200",
            "127.0.0.1",
            "168.63.129.16",
            "169.254.169.254",
            "192.0.0.9",
            "192.0.2.3",
            "192.31.196.2",
            "192.88.99.3",
            "198.18.2.1",
            "198.51.100.9",
            "203.0.113.22",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
            "::ffff:93.184.216.34",
            "::93.184.216.34",
            "64:ff9b::1",
            "100::1",
            "2001::1",
            "2001:2::1",
            "2001:db8::2",
            "2002::1",
            "2620:4f:8000::10",
            "3fff::1",
            "93.184.217.1",
            "93.184.217.170",
            "2606:4700:abba::3",
            "2606:4700:abba::2",
        ] {
            let rejected = SocketAddr::new(addr.parse().unwrap(), 443);
            assert!(check(vec![global, rejected]).is_err(), "{addr}");
        }
    }

    #[tokio::test]
    async fn custom_pin_has_no_fallback_and_preserves_the_tls_origin() {
        let selected = Selection::parse(custom().to_string().as_bytes()).unwrap();
        assert!(selected.request(None).is_err());
        let pin = mock_lookup("api.example.org".into()).unwrap();
        for _ in 0..2 {
            let result = pin
                .resolve("api.example.org".parse().unwrap())
                .await
                .unwrap()
                .collect::<Vec<_>>();
            assert_eq!(result, pin.addresses);
        }
        assert!(pin.resolve("other.example.org".parse().unwrap()).await.is_err());
        let req = selected.request(Some(pin)).unwrap().1;
        assert_eq!(req.url().as_str(), "https://api.example.org/v1/chat/completions");
        assert!(req.headers()["authorization"].is_sensitive());
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body["model"], "vendor/model-2.1:free");
        assert_eq!(body["messages"][1]["content"], r#"["run_qc","sha256"]"#);
        assert_eq!(body["response_format"]["type"], "json_object");
        assert_eq!(body["stream"], false);
        assert!(body.get("thinking").is_none() && body.get("tools").is_none());
        let text = body.to_string();
        assert!(!text.contains(KEY) && !text.contains("example.org") && !text.contains("192.168.0.5"));
        let mut r = reply(&PROVIDERS[1], r#"{"actions":["sha256"]}"#);
        let decode = |r: &Value| selected.decode(r.to_string().as_bytes());
        r["choices"][0]["message"]["refusal"] = Value::Null;
        r["choices"][0]["message"]["annotations"] = json!([]);
        assert_eq!(decode(&r).unwrap().actions, ["sha256"]);
        r["choices"][0]["message"]["content"] = json!(r#"{"actions":["files"]}"#);
        assert!(decode(&r).is_err());
        r["choices"][0]["message"]["content"] = json!(r#"{"actions":["run_qc"]}"#);
        r["choices"][0]["message"]["tool_calls"] = json!([]);
        assert!(decode(&r).is_err());
    }

    fn input(p: &Provider) -> Value {
        let mut v = json!({"provider":p.id,"model":p.models[0],"signals":["run_qc","sha256"]});
        if p.requires_key {
            v["api_key"] = json!(KEY);
        }
        v
    }

    fn selection(p: &Provider) -> Selection {
        Selection::parse(input(p).to_string().as_bytes()).unwrap()
    }

    fn reply(p: &Provider, text: &str) -> Value {
        match p.id {
            "openai" => json!({"status":"completed","output":[{
                "status":"completed","type":"message","role":"assistant",
                "content":[{"type":"output_text","text":text,"annotations":[]}]
            }]}),
            "deepseek" => json!({"choices":[{"index":0,"finish_reason":"stop",
                "message":{"role":"assistant","content":text}}]}),
            "ollama" => json!({"done":true,"done_reason":"stop","model":p.models[0],
                "message":{"role":"assistant","content":text}}),
            _ => unreachable!(),
        }
    }

    #[tokio::test]
    async fn fixed_destinations_and_codified_payloads() {
        for p in PROVIDERS {
            for model in p.models {
                let mut raw = input(p);
                raw["model"] = json!(model);
                let request = Selection::parse(raw.to_string().as_bytes())
                    .unwrap()
                    .request(None)
                    .unwrap()
                    .1;
                assert_eq!(request.url().as_str(), p.endpoint);
                assert_eq!(request.method(), reqwest::Method::POST);
                let auth = request.headers().get("authorization");
                if p.requires_key {
                    let auth = auth.unwrap();
                    assert_eq!(auth, &format!("Bearer {KEY}"));
                    assert!(auth.is_sensitive());
                    assert_eq!(request.url().scheme(), "https");
                } else {
                    assert!(auth.is_none());
                    assert_eq!(p.endpoint, "http://127.0.0.1:11434/api/chat");
                    assert!(!model.contains("cloud"));
                }
                let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
                assert_eq!(body["model"], *model);
                assert!(!body.to_string().contains(KEY));
                assert!(body.get("tools").is_none());
                let expected = raw["signals"].to_string();
                if p.id == "openai" {
                    assert_eq!(body["input"], expected);
                    assert_eq!(body["store"], false);
                    assert_eq!(
                        body["text"]["format"]["schema"]["properties"]["actions"]["items"]["enum"],
                        raw["signals"]
                    );
                } else {
                    assert_eq!(body["messages"][1]["content"], expected);
                    assert_eq!(body["stream"], false);
                }
            }
        }
    }

    #[test]
    fn refuses_free_text_unknown_models_and_cross_provider_credentials() {
        let reject = |raw: &str| {
            let err = Selection::parse(raw.as_bytes()).err().unwrap();
            assert_eq!(err.code, ErrorCode::InvalidInput);
            assert!(err.detail.is_none());
            assert!(!json!(err).to_string().contains(KEY));
        };
        for (idx, field, bad) in [
            (0, "api_key", Value::Null),
            (1, "api_key", json!("")),
            (0, "api_key", json!("x\r\nbad")),
            (0, "api_key", json!("a".repeat(513))),
            (2, "api_key", json!(KEY)),
            (0, "provider", json!("https://invalid.example")),
            (2, "model", json!("qwen3:cloud")),
            (0, "model", json!("deepseek-flash")),
            (1, "endpoint", json!("https://invalid.example")),
            (0, "prompt", json!(KEY)),
            (0, "signals", json!(["file_path"])),
            (0, "signals", json!([])),
            (0, "signals", json!(["jobs", "jobs"])),
            (0, "signals", json!(&SIGNALS[..7])),
        ] {
            let mut raw = input(&PROVIDERS[idx]);
            raw[field] = bad;
            reject(&raw.to_string());
        }
        reject(r#"["openai","gpt-5.4-mini","fake",["help"]]"#);
        reject(r#"{"provider":"ollama","model":"qwen3:4b","signals":["pdf"],"signals":["help"]}"#);
        for group in SIGNALS.chunks(6) {
            let mut raw = input(&PROVIDERS[2]);
            raw["signals"] = json!(group);
            assert_eq!(Selection::parse(raw.to_string().as_bytes()).unwrap().signals, group);
        }
    }

    #[tokio::test]
    async fn recommendations_use_only_a_fixed_menu_and_allow_no_other_text() {
        let parse = |v: &Value| Selection::parse(v.to_string().as_bytes());
        for goal in [
            Goal::FirstSteps,
            Goal::SaveSpace,
            Goal::PreserveFiles,
            Goal::InspectQuality,
            Goal::PresentResults,
        ] {
            for p in PROVIDERS {
                let mut raw = input(p);
                raw["goal"] = json!(goal);
                raw["signals"] = json!(goal.menu());
                let selected = parse(&raw).unwrap();
                let req = selected.request(None).unwrap().1;
                let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
                let task = if p.id == "openai" {
                    &body["input"]
                } else {
                    &body["messages"][1]["content"]
                };
                let payload: Value = serde_json::from_str(task.as_str().unwrap()).unwrap();
                assert_eq!(payload, json!({"goal":goal, "options":goal.menu()}));
                assert!(!body.to_string().contains(KEY));
                let decode = |actions: Value| {
                    let result = json!({"actions":actions}).to_string();
                    selected.decode(reply(p, &result).to_string().as_bytes())
                };
                assert!(decode(json!([goal.menu()[2], goal.menu()[0]])).is_ok());
                for bad in [
                    json!([]),
                    json!(goal.menu()),
                    json!(["unknown"]),
                    json!([goal.menu()[0], goal.menu()[0]]),
                ] {
                    assert!(decode(bad).is_err());
                }
                for bad in [Value::Null, json!(KEY), json!("run_anything"), json!({"text":KEY})] {
                    raw["goal"] = bad;
                    assert!(parse(&raw).is_err());
                }
                raw["goal"] = json!(goal);
                raw["signals"] = json!(["jobs"]);
                assert!(parse(&raw).is_err());
            }
        }
    }

    #[test]
    fn only_unique_subsets_of_the_supplied_signals_survive() {
        for p in PROVIDERS {
            let s = selection(p);
            let decode = |text: &str| s.decode(reply(p, text).to_string().as_bytes());
            for valid in [json!([]), json!(["run_qc"]), json!(["sha256", "run_qc"])] {
                let expected = json!({"actions":valid});
                assert_eq!(json!(decode(&expected.to_string()).unwrap()), expected);
            }
            for text in [
                KEY,
                "",
                "  ",
                r#"[["sha256"]]"#,
                r#"{"actions":["run_qc","run_qc"]}"#,
                r#"{"actions":["files"]}"#,
                r#"{"actions":["sha256"],"extra":true}"#,
                r#"{"actions":[],"actions":["run_qc"]}"#,
                r#"{"actions":[],"tool_calls":[]}"#,
                r#"{"actions":[{"name":"run_qc"}]}"#,
                r#"{"actions":[]} trailing"#,
            ] {
                let err = decode(text).unwrap_err();
                assert_eq!(err.code, ErrorCode::EngineFailed);
                assert!(err.detail.is_none());
                assert!(!json!(err).to_string().contains(KEY));
            }
            assert!(s.decode(&vec![b' '; MAX_RESPONSE + 1]).is_err());
            assert!(s.decode(b"not json").is_err());
        }
    }

    #[test]
    fn multiple_candidates_incomplete_messages_and_tools_are_rejected() {
        for (idx, path, value) in [
            (0, "/status", json!("incomplete")),
            (0, "/output/0/status", json!("in_progress")),
            (0, "/output/0/content/0/type", json!("refusal")),
            (0, "/output/0/type", json!("function_call")),
            (1, "/choices/0/finish_reason", json!("length")),
            (1, "/choices/0/message/role", json!("user")),
            (2, "/done", json!(false)),
            (2, "/done_reason", json!("length")),
            (2, "/model", json!("qwen3:cloud")),
        ] {
            let p = &PROVIDERS[idx];
            let mut v = reply(p, r#"{"actions":[]}"#);
            *v.pointer_mut(path).unwrap() = value;
            assert!(selection(p).decode(v.to_string().as_bytes()).is_err());
        }
        for (p, path) in PROVIDERS.iter().zip(["/output/0", "/choices/0/message", "/message"]) {
            for k in ["tool_calls", "function_call", "extra"] {
                let mut v = reply(p, r#"{"actions":["sha256"]}"#);
                v.pointer_mut(path).unwrap()[k] = json!([{"id":"synthetic"}]);
                assert!(selection(p).decode(v.to_string().as_bytes()).is_err());
            }
            let mut v = reply(p, r#"{"actions":[]}"#);
            match p.id {
                "openai" => v["output"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"type":"function_call"})),
                "deepseek" => v["choices"].as_array_mut().unwrap().push(json!({})),
                _ => v["remote_host"] = json!("https://invalid.example"),
            }
            assert!(selection(p).decode(v.to_string().as_bytes()).is_err());
        }
    }

    #[tokio::test]
    async fn planner_holds_one_slot_and_the_network_gate_until_completion_or_cancellation() {
        let tmp = tempfile::tempdir().unwrap();
        let app = App::start_offline_by_default(AppConfig {
            mode: Mode::Desktop,
            data_dir: tmp.path().join("data"),
            public_dir: tmp.path().join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        })
        .await
        .unwrap();
        let p = &PROVIDERS[0];
        let body = input(p).to_string();
        let raw = body.as_bytes();
        let blocked = |_, _| async { panic!("unexpected outbound request") };
        let chat = custom().to_string();
        assert_eq!(
            plan_with(&app, chat.as_bytes(), no_lookup, blocked)
                .await
                .unwrap_err()
                .code,
            ErrorCode::Forbidden
        );
        assert_eq!(
            plan_with(&app, raw, no_lookup, blocked).await.unwrap_err().code,
            ErrorCode::Forbidden
        );
        // Simulate online only for the mock, without starting network services.
        app.offline.store(false, Ordering::SeqCst);
        // The HTTP caller may disconnect before a blocking resolver returns.
        // Neither a second planner nor offline mode can pass that resolver.
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        {
            let mut pending = Box::pin(plan_with(
                &app,
                chat.as_bytes(),
                move |domain| {
                    entered.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    mock_lookup(domain)
                },
                blocked,
            ));
            tokio::select! {
                _ = &mut pending => panic!("lookup ended before release"),
                _ = started => {}
            }
        }
        assert!(app.assistant_slot.try_lock().is_err());
        assert!(app.network.try_write().is_err());
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            drop(app.assistant_slot.lock().await);
            drop(app.network.write().await);
        })
        .await
        .unwrap();
        let custom_reply = plan_with(&app, chat.as_bytes(), mock_lookup, |_, _| async {
            assert!(app.network.try_write().is_err());
            Ok(reply(&PROVIDERS[1], r#"{"actions":["run_qc"]}"#)
                .to_string()
                .into_bytes())
        })
        .await
        .unwrap();
        assert_eq!(custom_reply.actions, ["run_qc"]);
        assert_eq!(
            plan_with(&app, chat.as_bytes(), |_| Err(invalid()), blocked)
                .await
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );
        let first = plan_with(&app, raw, no_lookup, |_, _| async {
            assert_eq!(
                plan_with(&app, raw, no_lookup, blocked).await.unwrap_err().code,
                ErrorCode::InUse
            );
            assert_eq!(app.set_offline(true).await.err().unwrap().code, ErrorCode::Conflict);
            Ok(reply(p, r#"{"actions":["sha256"]}"#).to_string().into_bytes())
        });
        assert_eq!(first.await.unwrap().actions, ["sha256"]);
        {
            let mut pending = Box::pin(plan_with(&app, raw, no_lookup, |_, _| std::future::pending()));
            assert!(futures_util::poll!(&mut pending).is_pending());
            assert!(app.assistant_slot.try_lock().is_err());
            assert!(app.network.try_write().is_err());
        }
        assert!(app.assistant_slot.try_lock().is_ok());
        assert!(app.network.try_write().is_ok());
        app.offline.store(true, Ordering::SeqCst);
        app.stop().await;
        assert_eq!(
            plan_with(&app, raw, no_lookup, blocked).await.unwrap_err().code,
            ErrorCode::EngineFailed
        );
    }
}
