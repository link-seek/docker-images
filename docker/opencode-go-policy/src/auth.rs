use hyper::HeaderMap;

pub fn ensure_session_header(up: &mut HeaderMap, incoming: &HeaderMap, default_session: &str) {
    let session_header = "x-opencode-session";
    if up.contains_key(session_header) { return; }
    // map X-Session-Id
    if let Some(v) = incoming.get("x-session-id") {
        if let Ok(val) = v.to_str() {
            if let Ok(hv) = val.parse() { up.insert(session_header, hv); return; }
        }
    }
    if let Ok(hv) = default_session.parse() {
        up.insert(session_header, hv);
    }
}
