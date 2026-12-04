use crate::redact::Redactor;
use async_stream::stream;
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
struct ToolBuf {
    id: Option<String>,
    name: Option<String>,
    args: String,
}

pub fn transform(
    upstream: Incoming,
    redactor: Arc<Redactor>,
) -> impl futures_util::Stream<Item = Result<Bytes, hyper::Error>> {
    stream! {
        let mut upstream = upstream.into_data_stream();
        let mut buf: Vec<u8> = Vec::new();
        let mut carry = String::new();
        let mut tools: HashMap<(usize, usize), ToolBuf> = HashMap::new();
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(c) => buf.extend_from_slice(&c),
                Err(e) => { yield Err(e); return; }
            }
            // process complete events
            while let Some(pos) = find_double_newline(&buf) {
                let mut event: Vec<u8> = buf.drain(..=pos).collect();
                let out = transform_event(&event, &redactor, &mut carry, &mut tools, false);
                if !out.is_empty() { yield Ok(Bytes::from(out)); }
            }
        }
        if !buf.is_empty() {
            let out = transform_event(&buf, &redactor, &mut carry, &mut tools, true);
            if !out.is_empty() { yield Ok(Bytes::from(out)); }
        }
        // release buffered tool calls
        for ((choice_idx, tool_idx), tb) in tools.iter() {
            let restored = redactor.restore_text(&tb.args);
            let ev = serde_json::json!({
                "choices": [{
                    "index": choice_idx,
                    "delta": {
                        "content": null,
                        "tool_calls": [{
                            "index": tool_idx,
                            "id": tb.id.clone(),
                            "type": "function",
                            "function": {
                                "name": tb.name.clone(),
                                "arguments": restored
                            }
                        }]
                    },
                    "finish_reason": null
                }]
            });
            let mut out = Vec::new();
            out.extend_from_slice(b"data: ");
            out.extend_from_slice(serde_json::to_string(&ev).unwrap_or_default().as_bytes());
            out.extend_from_slice(b"\n\n");
            yield Ok(Bytes::from(out));
        }
        // flush carry
        if !carry.is_empty() {
            let fixed = redactor.restore_text(&carry);
            yield Ok(Bytes::from(fixed.into_bytes()));
        }
    }
}

fn find_double_newline(buf: &[u8]) -> Option<usize> {
    for i in 0..buf.len().saturating_sub(1) {
        if buf[i] == b'\n' && buf[i+1] == b'\n' { return Some(i+1); }
    }
    None
}

fn transform_event(
    event: &[u8],
    redactor: &Redactor,
    carry: &mut String,
    tools: &mut HashMap<(usize, usize), ToolBuf>,
    is_last: bool,
) -> Vec<u8> {
    let text = match std::str::from_utf8(event) { Ok(s) => s, Err(_) => return event.to_vec() };
    // split into lines; find data: line
    let mut lines: Vec<&str> = text.split('\n').collect();
    // find data line index
    let mut data_idx = None;
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        if t.starts_with("data:") { data_idx = Some(i); break; }
    }
    let di = match data_idx { Some(i) => i, None => return event.to_vec() };
    let raw_data = lines[di].trim_start()[5..].trim_start();
    if raw_data == "[DONE]" { return event.to_vec(); }
    let mut val: Value = match serde_json::from_str(raw_data) { Ok(v) => v, Err(_) => return event.to_vec() };

    let has_finish = val.get("choices").and_then(|c| c.as_array()).map(|arr| {
        arr.iter().any(|ch| ch.get("finish_reason").map(|f| !f.is_null()).unwrap_or(false))
    }).unwrap_or(false);

    if let Some(choices) = val.get_mut("choices").and_then(|c| c.as_array_mut()) {
        for (ci, choice) in choices.iter_mut().enumerate() {
            let delta = match choice.get_mut("delta") { Some(d) => d, None => continue };
            // content
            if let Some(c) = delta.get("content").cloned() {
                if let Some(s) = c.as_str() {
                    if !s.is_empty() {
                        let mut blob = carry.clone();
                        blob.push_str(s);
                        if has_finish || is_last {
                            let fixed = redactor.restore_text(&blob);
                            carry.clear();
                            delta["content"] = serde_json::Value::String(fixed);
                        } else {
                            let cut = if blob.len() > 128 { blob.len() - 128 } else { 0 };
                            let head = redactor.restore_text(&blob[..cut]);
                            let tail = blob[cut..].to_string();
                            *carry = tail;
                            delta["content"] = serde_json::Value::String(head);
                        }
                    }
                }
            }
            // reasoning_content
            if let Some(rc) = delta.get("reasoning_content").cloned() {
                if let Some(s) = rc.as_str() {
                    if !s.is_empty() {
                        delta["reasoning_content"] = serde_json::Value::String(redactor.restore_text(s));
                    }
                }
            }
            // tool_calls
            if let Some(tcs) = delta.get("tool_calls").cloned() {
                if let Some(arr) = tcs.as_array() {
                    for (pos, tc) in arr.iter().enumerate() {
                        let idx = tc.get("index").and_then(|x| x.as_u64()).unwrap_or(pos as u64) as usize;
                        let key = (ci, idx);
                        let entry = tools.entry(key).or_default();
                        if entry.id.is_none() {
                            entry.id = tc.get("id").and_then(|x| x.as_str()).map(|s| s.to_string());
                        }
                        if entry.name.is_none() {
                            entry.name = tc.get("function").and_then(|f| f.get("name")).and_then(|x| x.as_str()).map(|s| s.to_string());
                        }
                        if let Some(frag) = tc.get("function").and_then(|f| f.get("arguments")).and_then(|x| x.as_str()) {
                            if !frag.is_empty() { entry.args.push_str(frag); }
                        }
                    }
                    // suppress in this event
                    delta["tool_calls"] = serde_json::Value::Array(vec![]);
                }
            }
            // flush carry on finish
            if has_finish && !carry.is_empty() {
                let tail = redactor.restore_text(&carry);
                carry.clear();
                let prev = delta.get("content").and_then(|x| x.as_str()).unwrap_or("");
                let merged = if prev.is_empty() { tail } else { format!("{}{}", prev, tail) };
                delta["content"] = serde_json::Value::String(merged);
            }
        }
    }

    // rebuild data line
    lines[di] = ""; // placeholder; we'll replace whole text
    // reconstruct event with new data
    let new_json = serde_json::to_string(&val).unwrap_or_else(|_| raw_data.to_string());
    // rebuild lines
    let mut out_lines: Vec<String> = text.split('\n').map(|l| l.to_string()).collect();
    // find data line again
    for l in out_lines.iter_mut() {
        let t = l.trim_start();
        if t.starts_with("data:") {
            // preserve leading spaces
            let leading = &l[..l.len() - t.len()];
            *l = format!("{}data: {}", leading, new_json);
            break;
        }
    }
    let mut out = out_lines.join("\n");
    if !out.ends_with('\n') { out.push('\n'); }
    // ensure double newline
    if !out.ends_with("\n\n") { out.push('\n'); }
    out.into_bytes()
}
