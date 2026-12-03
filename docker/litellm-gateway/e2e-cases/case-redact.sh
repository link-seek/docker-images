#!/bin/bash
# case-redact.sh — 网关密钥拦截端到端探针（bake 期）。
#
# 断言刚打出来的 $DIGEST 镜像里的 vault_guard + baked rules 真的会：
#   1. 去程：把请求里的真密钥换成等长 fake，上游 (mock) 只见 fake；
#   2. 回程：把上游回包里的 fake 还原成真密钥，客户端最终只见真密钥。
# 零真密钥：全部合成样本（Q 重复串，避开 safelist 子串）。
# 零真模型：上游是本脚本自带的 stdlib mock，秒级、确定性。
# 跑在 GH 临时 runner 上，不碰生产常驻节点。
set -euo pipefail

: "${DIGEST:?DIGEST required}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MOCK_PORT="${MOCK_PORT:-18001}"
GW_PORT="${GW_PORT:-14002}"
MASTER_KEY="test-only-redact"
CONTAINER="redact-gw-$$"
MOCK_PID=""
TMPD="$(mktemp -d)"
CAPTURE="$TMPD/capture"
mkdir -p "$CAPTURE"

cleanup() {
  if [ -n "${MOCK_PID:-}" ]; then kill "$MOCK_PID" 2>/dev/null || true; wait "$MOCK_PID" 2>/dev/null || true; fi
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$TMPD"
}
trap cleanup EXIT

# 1) 起 mock 上游
PORT="$MOCK_PORT" CAPTURE_DIR="$CAPTURE" python3 "$SCRIPT_DIR/mock-upstream.py" >/tmp/mock-upstream.log 2>&1 &
MOCK_PID=$!
for i in $(seq 1 30); do
  if curl -sf -o /dev/null "http://127.0.0.1:${MOCK_PORT}/v1/models"; then break; fi
  [ "$i" = "30" ] && { echo "FAIL: mock upstream not ready"; cat /tmp/mock-upstream.log; exit 1; }
  sleep 1
done
echo "mock OK: 127.0.0.1:${MOCK_PORT}"

# 2) 用 baked config 生成测试 config：只改 model_list 指向 mock，guard 段原样保留
CONF="$TMPD/config.yaml"
python3 - "$CONF" "$MOCK_PORT" <<'PY'
import sys, yaml
out, port = sys.argv[1], sys.argv[2]
# 读 baked config（由 docker cp 取出，见下）；这里先占位，后面回填
PY
# 先从镜像里把 baked /app/config.yaml 捞出来
docker create --name "${CONTAINER}-extract" "$DIGEST" >/dev/null
docker cp "${CONTAINER}-extract:/app/config.yaml" "$CONF" 2>/dev/null || true
docker cp "${CONTAINER}-extract:/app/rules.json" "$TMPD/rules.json" 2>/dev/null || true
docker cp "${CONTAINER}-extract:/app/vault_guard.py" "$TMPD/vault_guard.py" 2>/dev/null || true
docker rm -f "${CONTAINER}-extract" >/dev/null 2>&1 || true

# baked 文件名对齐（以现场为准）
[ -f "$CONF" ] || { echo "FAIL: baked /app/config.yaml missing"; exit 1; }
[ -f "$TMPD/rules.json" ] || { echo "FAIL: baked /app/rules.json missing"; exit 1; }

python3 - "$CONF" "$MOCK_PORT" <<'PY'
import sys, yaml
path, port = sys.argv[1], sys.argv[2]
d = yaml.safe_load(open(path))
for m in d.get("model_list", []):
    lp = m.get("litellm_params", {})
    lp["api_base"] = "http://127.0.0.1:%s/v1" % port
    lp["api_key"] = "sk-dummy-overridden-by-callback"
    m["litellm_params"] = lp
open(path, "w").write(yaml.safe_dump(d))
PY

# 3) 起测试网关（同 DIGEST，guard 代码/规则一律用 baked 字节，不挂载覆盖）
docker run -d --name "$CONTAINER" --network host \
  -v "$CONF:/app/config.yaml:ro" \
  -e LITELLM_MASTER_KEY="$MASTER_KEY" \
  -e DISABLE_ADMIN_UI=True \
  -e RULES_FILE=/app/rules.json \
  -e RULES_URL= \
  "$DIGEST" \
  --config /app/config.yaml --port ${GW_PORT} --host 0.0.0.0 >/dev/null

# 网关监听在 4000，但为避免和宿主其他服务冲突，这里用 4000（runner 无网关）
GW_URL="http://127.0.0.1:${GW_PORT}"
for i in $(seq 1 60); do
  if curl -sf -o /dev/null -H "Authorization: Bearer $MASTER_KEY" "$GW_URL/v1/models"; then break; fi
  [ "$i" = "60" ] && { echo "FAIL: test gateway not ready"; docker logs "$CONTAINER" | tail -40; exit 1; }
  sleep 2
done
echo "gateway OK: $GW_URL (digest=$DIGEST)"

# 4) Python 断言
python3 - "$GW_URL" "$MASTER_KEY" "$CAPTURE" <<'PY'
import json, sys, urllib.request, time

gw, key, capture = sys.argv[1], sys.argv[2], sys.argv[3]

# 合成样本：避开 safelist 子串（example/test/xxx/1234/your-/fake/demo/sample/placeholder/changeme）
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
]
# pem / oci-fingerprint / oci-resource / cloud-keys 单独构造（含特殊字符）
secrets.append(("pem-block", "-----BEGIN PRIVATE KEY-----\n" + Q * 10 + "\n-----END PRIVATE KEY-----"))
secrets.append(("oci-fingerprint", ":".join(["ab"] * 15 + ["cd"])))
secrets.append(("oci-resource", "ocid1.compartment.oc1..ab" + "cd" * 9))
secrets.append(("cloud-keys", "cli-access-key = ABCD0987WXYZ"))

original = "prefix " + " | ".join(s for _, s in secrets) + " suffix"

def gw_post(path, payload):
    req = urllib.request.Request(
        gw + path,
        data=json.dumps(payload).encode(),
        headers={"Authorization": "Bearer " + key, "Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.status, json.loads(r.read().decode())

# --- 阳性：去程 mask + 回程 restore ---
status, resp = gw_post("/v1/chat/completions", {
    "model": "test-chat",
    "messages": [{"role": "user", "content": original}],
    "max_tokens": 16,
})
assert status == 200, "chat non-200: %s" % status
reply = (resp.get("choices") or [{}])[0].get("message", {}).get("content", "")
assert original in reply, "回程未还原：客户端没拿到原文"
# upstream capture
for _ in range(10):
    try:
        up = json.load(open(capture + "/req.json"))
        break
    except (FileNotFoundError, json.JSONDecodeError):
        time.sleep(0.5)
else:
    raise AssertionError("upstream capture missing")
up_text = json.dumps(up)
for name, s in secrets:
    assert s not in up_text, "去程未 mask: %s 仍出现在上游请求" % name
assert len(up.get("messages", [{}])[-1].get("content", "")) == len(original), \
    "去程 fake 长度不等（shape-preserving 失败）"
print("REDACT OK: %d 条密钥 去程 mask + 回程 restore 通过" % len(secrets))

# --- 阴性：普通文本原样通过 ---
plain = "The quick brown fox jumps over the lazy dog"
status2, resp2 = gw_post("/v1/chat/completions", {
    "model": "test-chat",
    "messages": [{"role": "user", "content": plain}],
    "max_tokens": 16,
})
assert status2 == 200
assert plain in (resp2.get("choices") or [{}])[0].get("message", {}).get("content", ""), "阴性回程被改写"
up2 = json.load(open(capture + "/req.json"))
assert plain in json.dumps(up2), "阴性去程被误伤"
print("REDACT OK: negative control 通过")
PY

echo "REDACT PASS: 密钥拦截端到端通过（digest=$DIGEST）"
