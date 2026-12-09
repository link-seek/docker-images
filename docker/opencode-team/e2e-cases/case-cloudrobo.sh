#!/bin/bash
# CASE-ID: case-cloudrobo
# CASE-DESC: CloudRobo 控制面 CLI 冒烟（--help/--version/SDK import 离线可跑；有真 AK 才跑 workspace list 只读探针）
# CASE-COST: low
# CASE-SUGGEST: auto
# 约定：跑在 $K8S_EXEC 之后；无 HUAWEI_CLOUD_AK（或预检 dummy）只跑离线冒烟，live 探针 SKIP，不红。
# 生产 values-team 已把 HUAWEI_CLOUD_AK/SK 映射到 OBS_AK/SK（同一华为云 AK/SK）。
set -euo pipefail
[ -n "${K8S_EXEC:-}" ] || { echo "FAIL: K8S_EXEC 为空（fine-test.sh 未导出）"; exit 1; }

$K8S_EXEC cloudrobo --version
$K8S_EXEC cloudrobo --help | grep -q workspace
$K8S_EXEC python3 -c "from cloudrobo_core.sdk import Config, HttpClient; Config(); print('sdk-ok')"

AK_V="$($K8S_EXEC printenv HUAWEI_CLOUD_AK 2>/dev/null || true)"
# 预检 Secret 的 OBS_AK=dummy-preflight（HUAWEI_CLOUD_AK 由它映射），dummy 当无凭据处理，
# 避免把 401 误报成镜像回归；生产 Secret 是真值，会跑 live。
if [ -z "$AK_V" ] || [ "$AK_V" = "dummy-preflight" ]; then
  echo "E2E SKIP: case-cloudrobo live（无真 HUAWEI_CLOUD_AK，只跑离线冒烟）"
  echo "E2E PASS: case-cloudrobo"
  exit 0
fi
timeout 90 $K8S_EXEC cloudrobo workspace list
echo "E2E PASS: case-cloudrobo"
