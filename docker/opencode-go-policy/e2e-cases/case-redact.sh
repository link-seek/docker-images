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
  -e MODELS_FILE=/app/models.json \
  -e MODELS_DENIED_FILE=/app/models-denied.json \
  -e RUST_LOG=info \
  "ghcr.io/link-seek/opencode-go-policy@${DIGEST}" >/dev/null

GW_URL="http://127.0.0.1:${GW_PORT}"
echo "--- container started ---"; docker ps --filter name=$CONTAINER; sleep 1; docker logs "$CONTAINER" 2>&1 | tail -20
for i in $(seq 1 15); do
  curl -sf -o /dev/null "$GW_URL/health/liveliness" && break
  [ "$i" = "15" ] && { echo "FAIL: test gateway not ready"; echo "--- ps ---"; docker ps -a --filter name=$CONTAINER; echo "--- logs ---"; docker logs "$CONTAINER" 2>&1 | tail -60; exit 1; }
  sleep 2
done

python3 - "$GW_URL" "$CAPTURE" <<'PY'
import json, sys, urllib.request, time
gw, capture = sys.argv[1], sys.argv[2]
Q = "Q"
secrets = [
    ("github-pat", "ghp_" + Q * 36),
    ("generic-sk", "sk-" + Q * 20),
    ("aws-ak", "AKIA" + Q * 16),
    ("aliyun-ak", "LTAI" + Q * 12),
    ("tailscale-auth", "tskey-auth-" + Q * 10),
    ("tailscale-api", "tskey-api-" + Q * 10),
    ("tailscale-tskls", "tskls-" + Q * 10),
    ("opencode-oc-sk", "oc_sk_" + Q * 10),
    ("huggingface", "hf_" + Q * 20),
    ("github-fine-grained", "github_pat_" + Q * 20),
    ("hex48-secret", "AB" * 24),
    ("pem-block", "-----BEGIN PRIVATE KEY-----\n" + Q * 10 + "\n-----END PRIVATE KEY-----"),
    ("oci-fingerprint", ":".join(["ab"] * 15 + ["cd"])),
    ("oci-resource", "ocid1.compartment.oc1..ab" + "cd" * 9),
    ("cloud-keys", "cli-access-key = ABCD0987WXYZ"),
]
original = "prefix " + " | ".join(s for _, s in secrets) + " suffix"

def post(payload):
    req = urllib.request.Request(gw + "/v1/chat/completions", data=json.dumps(payload).encode(),
        headers={"Authorization": "Bearer test", "Content-Type": "application/json"}, method="POST")
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.status, json.loads(r.read().decode())

status, resp = post({"model": "x", "messages": [{"role": "user", "content": original}], "max_tokens": 16})
assert status == 200
reply = (resp.get("choices") or [{}])[0].get("message", {}).get("content", "")
assert original in reply, "restore failed"
for _ in range(10):
    try:
        up = json.load(open(capture + "/req.json")); break
    except (FileNotFoundError, json.JSONDecodeError):
        time.sleep(0.5)
else:
    raise AssertionError("capture missing")
up_text = json.dumps(up)
for name, s in secrets:
    assert s not in up_text, "not masked: " + name
assert len(up.get("messages", [{}])[-1].get("content", "")) == len(original), "shape not preserved"
print("REDACT OK: %d secrets masked+restored" % len(secrets))

plain = "The quick brown fox jumps over the lazy dog"
status2, resp2 = post({"model": "x", "messages": [{"role": "user", "content": plain}], "max_tokens": 16})
assert status2 == 200
assert plain in (resp2.get("choices") or [{}])[0].get("message", {}).get("content", "")
up2 = json.load(open(capture + "/req.json"))
assert plain in json.dumps(up2), "negative control masked"
print("REDACT OK: negative control")
PY

echo "REDACT PASS"
