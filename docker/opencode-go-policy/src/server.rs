use crate::auth;
use crate::config::Config;
use crate::proxy;
use crate::redact::Redactor;
use arc_swap::ArcSwap;
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use crate::proxy::BoxBody;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use parking_lot::RwLock;
use serde_json::Value;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

pub struct AppState {
    pub config: Config,
    pub redactor: Arc<Redactor>,
    pub models_cache: RwLock<(Instant, Option<Value>)>,
    pub denied: RwLock<Vec<String>>,
}

pub async fn run(state: Arc<AppState>) {
    let addr: SocketAddr = state.config.listen.parse().expect("bad LISTEN");
    let listener = TcpListener::bind(addr).await.expect("bind failed");
    tracing::info!("listening on {}", addr);

    loop {
        let (stream, _) = match listener.accept().await {
            Ok(x) => x,
            Err(_) => continue,
        };
        let state = Arc::clone(&state);
        tokio::task::spawn_local(async move {
            let io = TokioIo::new(stream);
            let svc = service_fn(move |req| {
                let state = Arc::clone(&state);
                async move { handle(req, state).await }
            });
            let _ = http1::Builder::new().serve_connection(io, svc).await;
        });
    }
}

async fn handle(req: Request<hyper::body::Incoming>, state: Arc<AppState>) -> Result<Response<BoxBody>, Infallible> {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let headers = req.headers().clone();

    if path == "/health/liveliness" || path == "/health/readiness" {
        return Ok(json_response(StatusCode::OK, serde_json::json!({"status":"ok"})));
    }

    if path == "/v1/models" && method == Method::GET {
        let v = models_handler(&state).await;
        return Ok(json_response(StatusCode::OK, v));
    }

    // denylist (optional)
    if path == "/v1/chat/completions" && !state.denied.read().is_empty() {
        // peek model without full parse cost: read body
    }

    proxy::handle(req, state).await
}

async fn models_handler(state: &AppState) -> Value {
    let ttl = std::time::Duration::from_secs(60);
    {
        let cache = state.models_cache.read();
        if cache.1.is_some() && cache.0.elapsed() < ttl {
            return cache.1.clone().unwrap();
        }
    }
    // try upstream
    let url = format!("{}/models", state.config.upstream_base.trim_end_matches('/'));
    if let Some(v) = proxy::fetch_json(&state, &url).await {
        let mut c = state.models_cache.write();
        *c = (Instant::now(), Some(v.clone()));
        return v;
    }
    // fallback baked
    if let Ok(raw) = std::fs::read_to_string("/app/models.json") {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            return v;
        }
    }
    serde_json::json!({"object":"list","data":[{"id":"test-chat","object":"model"}]})
}

fn json_response(status: StatusCode, v: Value) -> Response<BoxBody> {
    let body = serde_json::to_vec(&v).unwrap_or_default();
    let mut r = Response::new(BoxBody::new(Full::new(Bytes::from(body)).map_err(|e: std::convert::Infallible| -> Box<dyn std::error::Error + Send + Sync> { match e {} })));
    *r.status_mut() = status;
    r.headers_mut().insert(hyper::header::CONTENT_TYPE, "application/json".parse().unwrap());
    r
}
