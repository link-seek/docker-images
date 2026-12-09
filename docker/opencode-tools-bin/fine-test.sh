#!/bin/bash
# docker/opencode-tools-bin/fine-test.sh — 静态工具镜像细测（商家实现，骨架按固定约定调用）。
# 调用约定（bake-stack.yml 写死）：env 传 DIGEST / TEMP_TAG / E2E_CASES；exit 0 + 打印 PASS 行即过。
#
# 镜像只有 /tools（底座仅用于 initContainer 的 sh/cp）；所以：
#   1) docker create + docker cp 抽出 /tools（这同时验证了镜像结构）
#   2) 用 ubuntu:24.04（与主镜像同 glibc）挂载后逐个跑 --version
#   3) tssh 是脚本，验证可执行 + --help 可用；talosctl 验证 --client 版本输出
# 主镜像的分工验证（PATH 注入、e2e）由 bake-tools 的 chart 预检负责，不在这里重复。
set -euo pipefail

[ -n "${DIGEST:-}" ] || { echo "FAIL: DIGEST 为空（temp 推送未出 digest）"; exit 1; }
IMG="${BIN_IMAGE:-ghcr.io/link-seek/opencode-tools-bin@${DIGEST}}"
NAME="od-tools-bin-check-$$"

cleanup() { docker rm -f "$NAME" >/dev/null 2>&1 || true; rm -rf /tmp/od-tools-bin; }
trap cleanup EXIT

echo "BIN IMAGE: $IMG"
docker create --name "$NAME" "$IMG" >/dev/null
rm -rf /tmp/od-tools-bin && mkdir -p /tmp/od-tools-bin
docker cp "$NAME:/tools/." /tmp/od-tools-bin/

[ -s /tmp/od-tools-bin/gh ] || { echo "FAIL: /tools/gh 缺失"; exit 1; }
[ -s /tmp/od-tools-bin/tssh ] || { echo "FAIL: /tools/tssh 缺失"; exit 1; }
[ -s /tmp/od-tools-bin/talosctl ] || { echo "FAIL: /tools/talosctl 缺失"; exit 1; }

docker run --rm -v /tmp/od-tools-bin:/tools:ro -w /tmp ubuntu:24.04 sh -c '
set -eu
export PATH=/tools:$PATH
gh --version | head -1
aliyun --version
kubectl version --client | head -1
flux --version | head -1
tailscale version | head -1
printf "y\n" | hcloud version >/dev/null
tssh --help >/dev/null
talosctl version --client | head -2
echo "TOOLS-OK: all binaries run"
'

echo "PASS: opencode-tools-bin ok ($DIGEST)"
