#!/bin/bash
set -euo pipefail
: "${DIGEST:?DIGEST required}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MOCK_PORT="${MOCK_PORT:-18001}"
GW_PORT="${GW_PORT:-14002}"
CONTAINER="opg-redact-$$"
MOCK_PID=""
TMPD="$(mktemp -d)"
CAPTURE="$TMPD/capture"
mkdir -p "$CAPTURE"
cleanup() {
  [ -n "${MOCK_PID:-}" ] && { kill "$MOCK_PID" 2>/dev/null || true; wait "$MOCK_PID" 2>/dev/null || true; }
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$TMPD"
}
trap cleanup EXIT

PORT="$MOCK_PORT" CAPTURE_DIR="$CAPTURE" python3 "$SCRIPT_DIR/mock-upstream.py" >/tmp/mock-upstream.log 2>&1 &
MOCK_PID=$!
for i in $(seq 1 30); do
  curl -sf -o /dev/null "http://127.0.0.1:${MOCK_PORT}/v1/models" && break
  [ "$i" = "30" ] && { echo "FAIL: mock upstream not ready"; cat /tmp/mock-upstream.log; exit 1; }
  sleep 1
done

docker run -d --name "$CONTAINER" --network host \
  -e LISTEN="0.0.0.0:${GW_PORT}" \
  -e UPSTREAM_BASE="http://127.0.0.1:${MOCK_PORT}/v1" \
  -e RULES_FILE=/app/rules.json \
  -e RULES_URL= \
  -e SESSION_HEADER=x-opencode-session \
  -e RUST_LOG=info \
  "ghcr.io/link-seek/opencode-go-policy@${DIGEST}" >/dev/null

GW_URL="http://127.0.0.1:${GW_PORT}"
for i in $(seq 1 15); do
  curl -sf -o /dev/null "$GW_URL/health/liveliness" && break
  [ "$i" = "15" ] && { echo "FAIL: test gateway not ready"; echo "--- ps ---"; docker ps -a --filter name=$CONTAINER; echo "--- logs ---"; docker logs "$CONTAINER" 2>&1 | tail -60; exit 1; }
  sleep 2
done

python3 - "$GW_URL" "$CAPTURE" <<'PY'
import json, sys, urllib.request, time
gw, capture = sys.argv[1], sys.argv[2]
req = urllib.request.Request(gw + "/v1/models", headers={"Authorization": "Bearer test"})
with urllib.request.urlopen(req, timeout=30) as r:
    assert r.status == 200, r.status
    body = json.loads(r.read().decode())
assert body["data"][0]["id"] == "test-chat", body
for _ in range(10):
    try:
        headers = json.load(open(capture + "/models_headers.json")); break
    except (FileNotFoundError, json.JSONDecodeError):
        time.sleep(0.5)
else:
    raise AssertionError("models headers capture missing")
assert headers.get("Authorization") == "Bearer test", headers
assert headers.get("X-Opencode-Session") == "gateway-default-v1", headers
print("MODELS OK: auth + session header forwarded")
PY

python3 - "$GW_URL" "$CAPTURE" <<'PY'
import json, sys, urllib.request, time
gw, capture = sys.argv[1], sys.argv[2]
secret = "sk-" + "Q" * 20
original = "prefix " + secret + " suffix"
plain = "The quick brown fox jumps over the lazy dog"

def post(content):
    req = urllib.request.Request(gw + "/v1/chat/completions", data=json.dumps({
        "model": "x", "messages": [{"role": "user", "content": content}], "max_tokens": 16
    }).encode(), headers={"Authorization": "Bearer test", "Content-Type": "application/json"}, method="POST")
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.status, json.loads(r.read().decode())

status, resp = post(original)
assert status == 200, status
reply = (resp.get("choices") or [{}])[0].get("message", {}).get("content", "")
assert original in reply, "restore failed: " + reply
for _ in range(10):
    try:
        up = json.load(open(capture + "/req.json")); break
    except (FileNotFoundError, json.JSONDecodeError):
        time.sleep(0.5)
else:
    raise AssertionError("capture missing")
up_text = json.dumps(up)
assert secret not in up_text, "not masked"
assert len(up.get("messages", [{}])[-1].get("content", "")) == len(original), "shape not preserved"
print("REDACT OK: 1 secret masked+restored")

status2, resp2 = post(plain)
assert status2 == 200
assert plain in (resp2.get("choices") or [{}])[0].get("message", {}).get("content", "")
up2 = json.load(open(capture + "/req.json"))
assert plain in json.dumps(up2), "negative control masked"
print("REDACT OK: negative control")
PY

echo "REDACT PASS"
