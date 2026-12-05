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
            while let Some(pos) = find_double_newline(&buf) {
                let event: Vec<u8> = buf.drain(..=pos).collect();
                let out = transform_event(&event, &redactor, &mut carry, &mut tools, false);
                // OpenAI 兼容客户端(AI SDK)要求 tool_calls 出现在 finish_reason 之前。
                // 旧的实现把 tool_calls 压到流末尾才补发，导致 finish_reason=tool_calls 时
                // 客户端拿不到 tool_calls（deepseek 等模型空跑）。此处改为：带 finish 的事件
                // 到达时，先把缓冲的 tool_calls 吐出去，再发 finish。
                if event_has_finish(&event) && !tools.is_empty() {
                    let t = release_tools(&mut tools, &redactor);
                    if !t.is_empty() { yield Ok(Bytes::from(t)); }
                }
                if !out.is_empty() { yield Ok(Bytes::from(out)); }
            }
        }
        if !buf.is_empty() {
            let event: Vec<u8> = std::mem::take(&mut buf);
            let out = transform_event(&event, &redactor, &mut carry, &mut tools, true);
            if event_has_finish(&event) && !tools.is_empty() {
                let t = release_tools(&mut tools, &redactor);
                if !t.is_empty() { yield Ok(Bytes::from(t)); }
            }
            if !out.is_empty() { yield Ok(Bytes::from(out)); }
        }
        // 兜底：若流结束仍无 finish 事件，仍释放缓冲的 tool_calls
        if !tools.is_empty() {
            let t = release_tools(&mut tools, &redactor);
            if !t.is_empty() { yield Ok(Bytes::from(t)); }
        }
        // flush carry
        if !carry.is_empty() {
            let fixed = redactor.restore_text(&carry);
            yield Ok(Bytes::from(fixed.into_bytes()));
        }
    }
}

fn event_has_finish(event: &[u8]) -> bool {
    let text = match std::str::from_utf8(event) { Ok(s) => s, Err(_) => return false };
    for line in text.split('\n') {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("data:") {
            let d = rest.trim();
            if d.is_empty() || d == "[DONE]" { continue; }
            if let Ok(v) = serde_json::from_str::<Value>(d) {
                if let Some(arr) = v.get("choices").and_then(|c| c.as_array()) {
                    for ch in arr {
                        if ch.get("finish_reason").map(|f| !f.is_null()).unwrap_or(false) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

fn release_tools(tools: &mut HashMap<(usize, usize), ToolBuf>, redactor: &Redactor) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut keys: Vec<(usize, usize)> = tools.keys().cloned().collect();
    keys.sort();
    for key in keys {
        if let Some(tb) = tools.get(&key) {
            let restored = redactor.restore_text(&tb.args);
            let ev = serde_json::json!({
                "choices": [{
                    "index": key.0,
                    "delta": {
                        "tool_calls": [{
                            "index": key.1,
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
            out.extend_from_slice(b"data: ");
            out.extend_from_slice(serde_json::to_string(&ev).unwrap_or_default().as_bytes());
            out.extend_from_slice(b"\n\n");
        }
    }
    tools.clear();
    out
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
                            let mut cut = if blob.len() > 128 { blob.len() - 128 } else { 0 };
                            // 切点必须落在 UTF-8 字符边界，否则多字节字符(中文等)被切断会 panic
                            while cut > 0 && !blob.is_char_boundary(cut) { cut -= 1; }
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
