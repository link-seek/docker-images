mod auth;
mod config;
mod proxy;
mod redact;
mod server;
mod sse;

use crate::config::Config;
use crate::redact::Redactor;
use crate::server::AppState;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    if std::env::args().any(|a| a == "--health-check") {
        let listen = std::env::var("LISTEN").unwrap_or_else(|_| "0.0.0.0:4000".into());
        let port: u16 = listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(4000);
        use std::io::{Read, Write};
        if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
            let _ = s.write_all(b"GET /health/liveliness HTTP/1.1
Host: 127.0.0.1
Connection: close

");
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            if buf.contains("200") { std::process::exit(0); }
        }
        std::process::exit(1);
    }

    let config = Config::from_env();
    let redactor = Arc::new(Redactor::new(&config));

    // background hot reload
    let redactor_bg = Arc::clone(&redactor);
    let config_bg = config.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(config_bg.rules_refresh).await;
            redactor_bg.refresh(&config_bg).await;
        }
    });

    let state = Arc::new(AppState {
        config: config.clone(),
        redactor,
        models_cache: parking_lot::RwLock::new((std::time::Instant::now(), None)),
        denied: parking_lot::RwLock::new(load_denied(&config)),
    });

    // Warm up the connection pool so the first real request doesn't pay TLS handshake
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        crate::proxy::warmup().await;
        tracing::info!("connection pool warmed up");
    });

    server::run(state).await;
}

fn load_denied(config: &Config) -> Vec<String> {
    if let Ok(raw) = std::fs::read_to_string(&config.denied_file) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(arr) = v.as_array() {
                return arr.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect();
            }
            if let Some(arr) = v.get("denied").and_then(|x| x.as_array()) {
                return arr.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect();
            }
        }
    }
    Vec::new()
}
