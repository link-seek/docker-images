use serde::Deserialize;
use std::env;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: String,
    pub upstream_base: String,
    pub rules_file: PathBuf,
    pub rules_url: String,
    pub denied_file: PathBuf,
    pub models_url: String,
    pub rules_refresh: Duration,
    pub upstream_timeout: Duration,
    pub max_body: usize,
    pub relay_key: Option<String>,
    pub default_session: String,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            listen: env::var("LISTEN").unwrap_or_else(|_| "0.0.0.0:4000".into()),
            upstream_base: env::var("UPSTREAM_BASE")
                .unwrap_or_else(|_| "https://opencode.ai/zen/go/v1".into()),
            rules_file: PathBuf::from(env::var("RULES_FILE").unwrap_or_else(|_| "/app/rules.json".into())),
            rules_url: env::var("RULES_URL").unwrap_or_default(),
            denied_file: PathBuf::from(env::var("MODELS_DENIED_FILE").unwrap_or_else(|_| "/app/models-denied.json".into())),
            models_url: env::var("MODELS_URL").unwrap_or_default(),
            rules_refresh: Duration::from_secs(env::var("RULES_REFRESH_SEC").ok().and_then(|v| v.parse().ok()).unwrap_or(60)),
            upstream_timeout: Duration::from_secs(env::var("UPSTREAM_TIMEOUT_SEC").ok().and_then(|v| v.parse().ok()).unwrap_or(300)),
            max_body: env::var("MAX_BODY_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(20 * 1024 * 1024),
            relay_key: env::var("RELAY_KEY").ok().filter(|s| !s.is_empty()),
            default_session: env::var("GATEWAY_DEFAULT_SESSION").unwrap_or_else(|_| "gateway-default-v1".into()),
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Rule {
    pub name: String,
    pub pattern: String,
    pub tag: String,
}
