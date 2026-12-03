use crate::config::Config;
use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use hmac::{Hmac, Mac};
use regex_lite::Regex;
use serde_json::Value;
use sha2::Sha256;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime};

type HmacSha256 = Hmac<Sha256>;

const SAFELIST: &[&str] = &[
    "example", "test", "xxx", "1234", "your-", "your_", "***", "fake", "demo", "sample",
    "placeholder", "changeme",
];

#[derive(Clone)]
pub struct CompiledRule {
    pub name: String,
    pub re: Regex,
    pub tag: String,
}

#[derive(Clone)]
pub struct VaultEntry {
    pub original: String,
    pub ts: Instant,
}

pub struct Vault {
    pub map: HashMap<String, VaultEntry>,
    pub version: u64,
    pub salt: String,
    pub salt_ts: Instant,
}

pub struct Redactor {
    pub rules: RwLock<Vec<CompiledRule>>,
    pub vault: RwLock<Vault>,
    pub restore_ac: RwLock<(u64, Option<AhoCorasick>)>,
    pub file_mtime: RwLock<Option<SystemTime>>,
    pub last_fetch: RwLock<Instant>,
    pub config: Config,
}

impl Redactor {
    pub fn new(config: &Config) -> Self {
        let salt = uuid_like();
        let r = Self {
            rules: RwLock::new(Vec::new()),
            vault: RwLock::new(Vault {
                map: HashMap::new(),
                version: 0,
                salt,
                salt_ts: Instant::now(),
            }),
            restore_ac: RwLock::new((u64::MAX, None)),
            file_mtime: RwLock::new(None),
            last_fetch: RwLock::new(Instant::now() - Duration::from_secs(3600)),
            config: config.clone(),
        };
        r.load_file_sync(config);
        r
    }

    pub fn load_file_sync(&self, config: &Config) {
        if let Ok(mt) = std::fs::metadata(&config.rules_file).and_then(|m| m.modified()) {
            if let Ok(raw) = std::fs::read_to_string(&config.rules_file) {
                if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                    let compiled = compile_rules(&v);
                    if !compiled.is_empty() {
                        *self.rules.write().unwrap() = compiled;
                    }
                }
            }
            *self.file_mtime.write().unwrap() = Some(mt);
        }
    }

    pub async fn refresh(&self, config: &Config) {
        // file
        if let Ok(mt) = fs::metadata(&config.rules_file).and_then(|m| m.modified()) {
            let should = {
                let fm = self.file_mtime.read().unwrap();
                fm.map(|t| t != mt).unwrap_or(true)
            };
            if should {
                if let Ok(raw) = fs::read_to_string(&config.rules_file) {
                    if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                        let compiled = compile_rules(&v);
                        if !compiled.is_empty() {
                            *self.rules.write().unwrap() = compiled;
                        }
                    }
                }
                *self.file_mtime.write().unwrap() = Some(mt);
            }
        }
        // url
        if !config.rules_url.is_empty() {
            let due = {
                let mut lf = self.last_fetch.write().unwrap();
                let due = lf.elapsed() >= config.rules_refresh;
                if due { *lf = Instant::now(); }
                due
            };
            if due {
                if let Some(resp) = fetch_url(&config.rules_url, Duration::from_secs(5)).await {
                    if let Ok(v) = serde_json::from_str::<Vec<serde_json::Value>>(&resp) {
                        let compiled = compile_rules(&v);
                        if !compiled.is_empty() {
                            *self.rules.write().unwrap() = compiled;
                        }
                    }
                }
            }
        }
        // salt rotate
        {
            let mut v = self.vault.write().unwrap();
            if v.salt_ts.elapsed() >= Duration::from_secs(86400) {
                v.salt = uuid_like();
                v.salt_ts = Instant::now();
            }
            // prune
            if v.map.len() > 20000 {
                let now = Instant::now();
                v.map.retain(|_, e| now.duration_since(e.ts).as_secs() < 6 * 3600);
                v.version += 1;
            }
        }
    }

    fn rules(&self) -> Vec<CompiledRule> {
        self.rules.read().unwrap().clone()
    }

    pub fn mask_text(&self, text: &str) -> String {
        if text.is_empty() { return text.to_string(); }
        let rules = self.rules();
        let mut out = text.to_string();
        for r in &rules {
            let salt = self.vault.read().unwrap().salt.clone();
            let tag = r.tag.clone();
            let vault = Arc::clone(&Arc::new(())); // placeholder not used
            let _ = vault;
            let re = r.re.clone();
            out = re.replace_all(&out, |caps: &regex_lite::Captures| {
                let orig = caps.get(0).unwrap().as_str();
                if safelisted(orig) { return orig.to_string(); }
                let fake = fake_for(&salt, &tag, orig);
                // store
                let mut v = self.vault.write().unwrap();
                v.map.insert(fake.clone(), VaultEntry { original: orig.to_string(), ts: Instant::now() });
                v.version += 1;
                fake
            }).to_string();
        }
        out
    }

    pub fn restore_text(&self, text: &str) -> String {
        if text.is_empty() { return text.to_string(); }
        // rebuild automaton if needed
        let (ver, ac_opt) = {
            let v = self.vault.read().unwrap();
            let mut guard = self.restore_ac.write().unwrap();
            if guard.0 != v.version {
                let mut keys: Vec<String> = v.map.keys().cloned().collect();
                if keys.len() > 2000 {
                    // most recent not tracked precisely; keep all but cap by length sort
                    keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
                    keys.truncate(2000);
                }
                keys.sort_by_key(|k| std::cmp::Reverse(k.len()));
                let ac = if keys.is_empty() {
                    None
                } else {
                    AhoCorasickBuilder::new().match_kind(MatchKind::LeftmostLongest).build(&keys).ok()
                };
                *guard = (v.version, ac);
            }
            (guard.0, guard.1.clone())
        };
        let _ = ver;
        let ac = match ac_opt { Some(a) => a, None => return text.to_string() };
        // map match -> original
        let vault = self.vault.read().unwrap();
        let mut result = String::with_capacity(text.len());
        let mut last = 0;
        for m in ac.find_iter(text) {
            result.push_str(&text[last..m.start()]);
            let hit = &text[m.start()..m.end()];
            if let Some(e) = vault.map.get(hit) {
                result.push_str(&e.original);
            } else {
                result.push_str(hit);
            }
            last = m.end();
        }
        result.push_str(&text[last..]);
        result
    }

    pub fn mask_json(&self, v: &mut Value) {
        match v {
            Value::String(s) => { let t = s.clone(); *s = self.mask_text(&t); }
            Value::Array(a) => { for x in a { self.mask_json(x); } }
            Value::Object(m) => { for (_, val) in m.iter_mut() { self.mask_json(val); } }
            _ => {}
        }
    }

    pub fn restore_json(&self, v: &mut Value) {
        match v {
            Value::String(s) => { let t = s.clone(); *s = self.restore_text(&t); }
            Value::Array(a) => { for x in a { self.restore_json(x); } }
            Value::Object(m) => { for (_, val) in m.iter_mut() { self.restore_json(val); } }
            _ => {}
        }
    }

}

fn compile_rules(raw: &[serde_json::Value]) -> Vec<CompiledRule> {
    let mut out = Vec::new();
    for r in raw {
        let name = r.get("name").and_then(|x| x.as_str()).unwrap_or("?").to_string();
        let pat = r.get("pattern").and_then(|x| x.as_str()).unwrap_or("(?!)");
        let tag = r.get("tag").and_then(|x| x.as_str()).unwrap_or("X").to_string();
        if let Ok(re) = Regex::new(pat) {
            out.push(CompiledRule { name, re, tag });
        }
    }
    out
}

fn safelisted(s: &str) -> bool {
    let low = s.to_lowercase();
    const SUBS: &[&str] = &["example", "test", "xxx", "1234", "your-", "your_", "***", "fake", "demo", "sample", "placeholder", "changeme"];
    SUBS.iter().any(|x| low.contains(x))
}

fn fake_for(salt: &str, tag: &str, orig: &str) -> String {
    use hmac::Mac;
    let mut mac = HmacSha256::new_from_slice(salt.as_bytes()).unwrap();
    mac.update(format!("{}:{}", tag, orig).as_bytes());
    let digest = mac.finalize().into_bytes();
    let mut out: String = orig.chars().take(3).collect();
    let mut ri = 0usize;
    for ch in orig.chars().skip(3) {
        if ch.is_ascii_lowercase() {
            out.push(char::from_u32(b'a' as u32 + (digest[ri % digest.len()] % 26) as u32).unwrap());
            ri += 1;
        } else if ch.is_ascii_uppercase() {
            out.push(char::from_u32(b'A' as u32 + (digest[ri % digest.len()] % 26) as u32).unwrap());
            ri += 1;
        } else if ch.is_ascii_digit() {
            out.push(char::from_u32(b'0' as u32 + (digest[ri % digest.len()] % 10) as u32).unwrap());
            ri += 1;
        } else {
            out.push(ch);
        }
    }
    out
}

fn uuid_like() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", t)
}
pub async fn fetch_url(url: &str, timeout: Duration) -> Option<String> {
    use http_body_util::BodyExt;
    use hyper::Request;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;
    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, http_body_util::Full<bytes::Bytes>> = Client::builder(TokioExecutor::new()).build(connector);
    let req = Request::builder().uri(url).header("accept", "application/json")
        .body(http_body_util::Full::new(bytes::Bytes::new())).ok()?;
    let resp = tokio::time::timeout(timeout, client.request(req)).await.ok()?.ok()?;
    if !resp.status().is_success() { return None; }
    let body = resp.into_body().collect().await.ok()?.to_bytes();
    String::from_utf8(body.to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use crate::config::Config;
    use super::*;
    use serde_json::json;

    fn make() -> Redactor {
        let cfg = Config {
            listen: "127.0.0.1:0".into(),
            upstream_base: "http://x".into(),
            rules_file: std::path::PathBuf::from("/dev/null"),
            rules_url: String::new(),
            denied_file: std::path::PathBuf::from("/dev/null"),
            models_url: String::new(),
            rules_refresh: Duration::from_secs(60),
            upstream_timeout: Duration::from_secs(10),
            max_body: 1024,
            relay_key: None,
            default_session: "s".into(),
        };
        let r = Redactor::new(&cfg);
        // load rules from repo file if present
        let path = std::path::PathBuf::from("guard/rules.json");
        if path.exists() {
            let raw = std::fs::read_to_string(&path).unwrap();
            let v: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
            *r.rules.write().unwrap() = compile_rules(&v);
            *r.file_mtime.write().unwrap() = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        }
        r
    }

    #[test]
    fn rules_compile() {
        let r = make();
        assert!(!r.rules.read().unwrap().is_empty());
    }

    #[test]
    fn mask_restore_roundtrip() {
        let r = make();
        let q = "Q";
        let samples = [
            ("github-pat", format!("ghp_{}", q.repeat(36))),
            ("generic-sk", format!("sk-{}", q.repeat(20))),
            ("aws-ak", format!("AKIA{}", q.repeat(16))),
        ];
        for (name, s) in &samples {
            let masked = r.mask_text(&format!("prefix {} suffix", s));
            assert!(!masked.contains(s), "{} not masked", name);
            let restored = r.restore_text(&masked);
            assert!(restored.contains(s), "{} not restored", name);
        }
        let plain = "The quick brown fox jumps over the lazy dog";
        assert_eq!(r.mask_text(plain), plain);
    }

    #[test]
    fn apply_guardrail_chat() {
        let r = make();
        let s = format!("sk-{}", "Q".repeat(20));
        let mut v = json!({"texts": [format!("my key {} here", s)]});
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            r.refresh(&Config {
                listen: "127.0.0.1:0".into(),
                upstream_base: "http://x".into(),
                rules_file: std::path::PathBuf::from("guard/rules.json"),
                rules_url: String::new(),
                denied_file: std::path::PathBuf::from("/dev/null"),
                models_url: String::new(),
                rules_refresh: Duration::from_secs(60),
                upstream_timeout: Duration::from_secs(10),
                max_body: 1024,
                relay_key: None,
                default_session: "s".into(),
            }).await;
        });
        // mask
        let mut req = json!({"texts": [format!("my key {} here", s)]});
        // call sync mask via redactor
        if let Some(arr) = req.get_mut("texts").and_then(|x| x.as_array_mut()) {
            for x in arr { if let Some(t)=x.as_str().map(|s|s.to_string()) { *x = json!(r.mask_text(&t)); } }
        }
        assert!(!serde_json::to_string(&req).unwrap().contains(&s));
        let mut resp = req.clone();
        if let Some(arr) = resp.get_mut("texts").and_then(|x| x.as_array_mut()) {
            for x in arr { if let Some(t)=x.as_str().map(|s|s.to_string()) { *x = json!(r.restore_text(&t)); } }
        }
        assert!(serde_json::to_string(&resp).unwrap().contains(&s));
    }
}
