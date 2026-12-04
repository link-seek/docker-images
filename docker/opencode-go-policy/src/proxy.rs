use crate::auth;
use crate::config::Config;
use crate::redact::Redactor;
use crate::server::AppState;
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST, USER_AGENT};
use hyper::{Method, Request, Response, StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use std::sync::OnceLock;
use serde_json::Value;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

pub type BoxBody = http_body_util::combinators::BoxBody<Bytes, Box<dyn std::error::Error + Send + Sync>>;

fn hop_by_hop(name: &hyper::header::HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection" | "keep-alive" | "proxy-authenticate" | "proxy-authorization" |
        "te" | "trailers" | "transfer-encoding" | "upgrade" | "content-length" | "host"
    )
}

// Global singleton client with connection pooling, keepalive, and proxy support.
// Creating a new Client per request discards the connection pool entirely.
static GLOBAL_CLIENT: OnceLock<ClientWrapper> = OnceLock::new();

enum ClientWrapper {
    Direct(Client<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::HttpConnector>, Full<Bytes>>),
    Proxied(Client<hyper_rustls::HttpsConnector<hyper_util::client::legacy::connect::proxy::Tunnel<hyper_util::client::legacy::connect::HttpConnector>>, Full<Bytes>>),
}

impl ClientWrapper {
    async fn request(&self, req: Request<Full<Bytes>>) -> Result<Response<Incoming>, hyper_util::client::legacy::Error> {
        match self {
            ClientWrapper::Direct(c) => c.request(req).await,
            ClientWrapper::Proxied(c) => c.request(req).await,
        }
    }
}

/// Warm up the connection pool by making a request to the upstream.
/// This pre-establishes TCP + TLS so the first real request doesn't pay the handshake cost.
pub async fn warmup() {
    let c = client();
    let url = std::env::var("UPSTREAM_BASE").unwrap_or_else(|_| "https://opencode.ai/zen/go/v1".into());
    let warmup_url = format!("{}/models", url.trim_end_matches('/'));
    if let Ok(uri) = warmup_url.parse::<Uri>() {
        let req = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header("accept", "application/json")
            .header(USER_AGENT, "curl/8.0.0")
            .body(Full::new(Bytes::new()))
            .ok();
        if let Some(req) = req {
            let _ = tokio::time::timeout(Duration::from_secs(15), c.request(req)).await;
        }
    }
}

pub fn client() -> &'static ClientWrapper {
    GLOBAL_CLIENT.get_or_init(|| {
        let mut http = hyper_util::client::legacy::connect::HttpConnector::new();
        http.enforce_http(false);
        http.set_nodelay(true);
        http.set_keepalive(Some(Duration::from_secs(60)));
        http.set_connect_timeout(Some(Duration::from_secs(10)));

        // HTTPS_PROXY support for egress squid
        let proxy_url = std::env::var("HTTPS_PROXY")
            .or_else(|_| std::env::var("https_proxy"))
            .ok()
            .filter(|s| !s.is_empty());

        if let Some(proxy) = proxy_url {
            if let Ok(proxy_uri) = proxy.parse::<Uri>() {
                let tunnel = hyper_util::client::legacy::connect::proxy::Tunnel::new(proxy_uri, http);
                let connector = hyper_rustls::HttpsConnectorBuilder::new()
                    .with_webpki_roots()
                    .https_or_http()
                    .enable_http1()
                    .enable_http2()
                    .wrap_connector(tunnel);
                let c = Client::builder(TokioExecutor::new())
                    .pool_idle_timeout(Duration::from_secs(30))
                    .pool_timer(TokioTimer::new())
                    .http2_max_send_buf_size(16384)
                    .build(connector);
                return ClientWrapper::Proxied(c);
            }
        }

        // Direct connection
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .wrap_connector(http);
        let c = Client::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_timer(TokioTimer::new())
                    .http2_max_send_buf_size(16384)
            .build(connector);
        ClientWrapper::Direct(c)
    })
}

pub async fn fetch_json(state: &AppState, url: &str) -> Option<Value> {
    let req = Request::builder()
        .method(Method::GET)
        .uri(url)
        .header("accept", "application/json")
        .header(USER_AGENT, "curl/8.0.0")
        .body(Full::new(Bytes::new()))
        .ok()?;
    let resp = tokio::time::timeout(Duration::from_secs(10), client().request(req)).await.ok()?.ok()?;
    if !resp.status().is_success() { return None; }
    let body = resp.into_body().collect().await.ok()?.to_bytes();
    serde_json::from_slice(&body).ok()
}

pub async fn handle(req: Request<Incoming>, state: Arc<AppState>) -> Result<Response<BoxBody>, Infallible> {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let path = uri.path().to_string();
    let headers = req.headers().clone();

    let body_bytes = match req.into_body().collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => Bytes::new(),
    };
    if body_bytes.len() > state.config.max_body { return Ok(err_json(StatusCode::PAYLOAD_TOO_LARGE, "body too large")); }

    let mut json_body: Option<Value> = if headers.get(CONTENT_TYPE).map(|v| v.to_str().unwrap_or("").contains("json")).unwrap_or(false) {
        serde_json::from_slice(&body_bytes).ok()
    } else { None };

    state.redactor.refresh(&state.config).await;

    // refresh denied list on mtime change
    if let Ok(mt) = std::fs::metadata(&state.config.denied_file).and_then(|m| m.modified()) {
        // store last mtime in denied? We just reload every request cheaply? File small; reload.
        if let Ok(raw) = std::fs::read_to_string(&state.config.denied_file) {
            let mut v = Vec::new();
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(arr) = j.as_array() { v = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect(); }
                else if let Some(arr) = j.get("denied").and_then(|x| x.as_array()) { v = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect(); }
            }
            *state.denied.write() = v;
        }
    }

    // denylist
    if path == "/v1/chat/completions" && !state.denied.read().is_empty() {
        if let Some(v) = &json_body {
            if let Some(m) = v.get("model").and_then(|x| x.as_str()) {
                if state.denied.read().contains(&m.to_lowercase()) {
                    return Ok(err_json(StatusCode::BAD_REQUEST, &format!("ModelBlocked: {} is denied by gateway policy (cost control). Ask the user to pick a cheaper model.", m)));
                }
            }
        }
    }

    if let Some(v) = &mut json_body {
        state.redactor.mask_json(v);
    }

    let stream = json_body.as_ref().and_then(|v| v.get("stream").and_then(|x| x.as_bool())).unwrap_or(false)
        || headers.get(hyper::header::ACCEPT).map(|v| v.to_str().unwrap_or("").contains("text/event-stream")).unwrap_or(false);

    let suffix = path.strip_prefix("/v1").unwrap_or(&path);
    let mut upstream_url = format!("{}{}", state.config.upstream_base.trim_end_matches('/'), suffix);
    if let Some(q) = uri.query() { upstream_url = format!("{}?{}", upstream_url, q); }

    let mut up_headers = hyper::HeaderMap::new();
    for (k, v) in headers.iter() {
        if !hop_by_hop(k) { let _ = up_headers.insert(k.clone(), v.clone()); }
    }
    // session header ensure
    auth::ensure_session_header(&mut up_headers, &headers, &state.config.default_session);
    // Cloudflare blocks unknown/bot User-Agents; always send a friendly one
    up_headers.insert(USER_AGENT, "curl/8.0.0".parse().unwrap());
    // host
    if let Ok(u) = upstream_url.parse::<Uri>() {
        if let Some(h) = u.host() {
            let hv = if let Some(p) = u.port_u16() { format!("{}:{}", h, p) } else { h.to_string() };
            if let Ok(val) = hv.parse() { up_headers.insert(HOST, val); }
        }
    }

    let body_for_upstream = if let Some(v) = &json_body {
        serde_json::to_vec(v).unwrap_or_else(|_| body_bytes.to_vec())
    } else {
        body_bytes.to_vec()
    };

    if stream {
        // single attempt
        let req = match Request::builder().method(method).uri(&upstream_url)
            .body(Full::new(Bytes::from(body_for_upstream))) {
            Ok(mut r) => { *r.headers_mut() = up_headers; r },
            Err(_) => return Ok(err_json(StatusCode::BAD_REQUEST, "bad request")),
        };
        let resp = match tokio::time::timeout(state.config.upstream_timeout, client().request(req)).await {
            Ok(Ok(r)) => r,
            _ => return Ok(err_json(StatusCode::BAD_GATEWAY, "upstream unavailable")),
        };
        tracing::info!("upstream stream response version: {:?}", resp.version());
        let status = resp.status();
        let headers_out = resp.headers().clone();
        let body = resp.into_body();
        let redactor = Arc::clone(&state.redactor);
        let stream = crate::sse::transform(body, redactor);
        let stream = stream.map(|r| r.map(|b| hyper::body::Frame::data(b)).map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(e) }));
        let body = http_body_util::StreamBody::new(stream);
        let mut r = Response::new(BoxBody::new(body));
        *r.status_mut() = status;
        // copy headers
        for (k, v) in headers_out.iter() {
            if !hop_by_hop(k) { r.headers_mut().insert(k.clone(), v.clone()); }
        }
        return Ok(r);
    }

    // non-stream with retry
    for attempt in 0..=2 {
        let req = match Request::builder().method(method.clone()).uri(&upstream_url)
            .body(Full::new(Bytes::from(body_for_upstream.clone()))) {
            Ok(mut r) => { *r.headers_mut() = up_headers.clone(); r },
            Err(_) => return Ok(err_json(StatusCode::BAD_REQUEST, "bad request")),
        };
        match tokio::time::timeout(state.config.upstream_timeout, client().request(req)).await {
            Ok(Ok(resp)) => {
                let version = resp.version();
                tracing::info!("upstream http version: {:?}", version);
                let status = resp.status();
                let headers_out = resp.headers().clone();
                let body = match resp.into_body().collect().await { Ok(c) => c.to_bytes(), Err(_) => Bytes::new() };
                let mut out_body = body.clone();
                let mut is_json = headers_out.get(CONTENT_TYPE).map(|v| v.to_str().unwrap_or("").contains("json")).unwrap_or(false);
                if is_json {
                    if let Ok(mut v) = serde_json::from_slice::<Value>(&body) {
                        state.redactor.restore_json(&mut v);
                        out_body = Bytes::from(serde_json::to_vec(&v).unwrap_or_else(|_| body.to_vec()));
                    }
                }
                // error wrapping for 401/403
                if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
                    let s = String::from_utf8_lossy(&out_body);
                    if !s.contains("upstream request failed") {
                        let wrapped = serde_json::json!({"error":{"message": format!("upstream request failed: {}", s), "type":"upstream_error"}});
                        out_body = Bytes::from(serde_json::to_vec(&wrapped).unwrap_or_else(|_| out_body.to_vec()));
                    }
                }
                let mut r = Response::new(BoxBody::new(Full::new(out_body).map_err(|e: std::convert::Infallible| -> Box<dyn std::error::Error + Send + Sync> { match e {} })));
                *r.status_mut() = status;
                for (k, v) in headers_out.iter() {
                    if !hop_by_hop(k) { r.headers_mut().insert(k.clone(), v.clone()); }
                }
                return Ok(r);
            }
            Ok(Err(_)) | Err(_) => {
                if attempt < 2 { tokio::time::sleep(Duration::from_millis(200)).await; continue; }
                return Ok(err_json(StatusCode::BAD_GATEWAY, "upstream unavailable"));
            }
        }
    }
    Ok(err_json(StatusCode::BAD_GATEWAY, "upstream unavailable"))
}

fn err_json(status: StatusCode, msg: &str) -> Response<BoxBody> {
    let body = serde_json::to_vec(&serde_json::json!({"error":{"message":msg}})).unwrap_or_default();
    let mut r = Response::new(BoxBody::new(Full::new(Bytes::from(body)).map_err(|e: std::convert::Infallible| -> Box<dyn std::error::Error + Send + Sync> { match e {} })));
    *r.status_mut() = status;
    r.headers_mut().insert(CONTENT_TYPE, "application/json".parse().unwrap());
    r
}
