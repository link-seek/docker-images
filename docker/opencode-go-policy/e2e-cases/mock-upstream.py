#!/usr/bin/env python3
"""Minimal OpenAI-compatible upstream for gateway redact e2e.

Records the request body litellm actually sends upstream (so the test can
assert secrets were masked before they left the gateway) and echoes the last
user message back as the assistant reply (so the test can assert the gateway
restored the original secret on the way back to the client).

Zero third-party deps: stdlib only.
"""
import http.server
import json
import os
import sys

CAPTURE_DIR = os.environ.get("CAPTURE_DIR", "/tmp/redact-capture")
PORT = int(os.environ.get("PORT", "18001"))

os.makedirs(CAPTURE_DIR, exist_ok=True)


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.split("?")[0].rstrip("/") in ("/v1/models", "/models"):
            with open(os.path.join(CAPTURE_DIR, "models_headers.json"), "w", encoding="utf-8") as f:
                json.dump(dict(self.headers), f)
            self._reply(200, {"object": "list", "data": [{"id": "test-chat", "object": "model"}]})
        else:
            self._reply(404, {"error": {"message": "not found", "type": "not_found"}})

    def do_POST(self):
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            length = 0
        raw = self.rfile.read(length) if length > 0 else b""
        try:
            data = json.loads(raw.decode("utf-8")) if raw else {}
        except (json.JSONDecodeError, UnicodeDecodeError):
            data = {"_raw": raw.decode("utf-8", "replace")}

        # Record exactly what the gateway forwarded upstream.
        with open(os.path.join(CAPTURE_DIR, "req.json"), "w", encoding="utf-8") as f:
            json.dump(data, f)

        # Echo the last user message so post_call restoration is observable.
        echo = ""
        messages = data.get("messages") if isinstance(data, dict) else None
        if isinstance(messages, list) and messages:
            last = messages[-1]
            if isinstance(last, dict):
                c = last.get("content", "")
                echo = c if isinstance(c, str) else json.dumps(c)
        self._reply(200, {
            "id": "mock-chatcmpl",
            "object": "chat.completion",
            "created": 0,
            "model": data.get("model", "test-chat") if isinstance(data, dict) else "test-chat",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": echo}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
        })

    def _reply(self, code, body):
        raw = json.dumps(body).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def log_message(self, *args):
        return


if __name__ == "__main__":
    http.server.ThreadingHTTPServer.allow_reuse_address = True
    try:
        http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
    except KeyboardInterrupt:
        sys.exit(0)
