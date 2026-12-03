#!/bin/bash
# opencode-go-policy 细测：身份 + 密钥拦截端到端（mock 上游，零真模型）。
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[ -n "${DIGEST:-}" ] || { echo "FAIL: DIGEST 为空"; exit 1; }

if [ "${E2E_CASES:-}" = "skip" ]; then
  echo "E2E SKIP"
  echo "FINE PASS: skip"
  exit 0
fi

DIGEST="$DIGEST" bash "$HERE/e2e-cases/case-redact.sh"
echo "FINE PASS: opencode-go-policy (digest=$DIGEST)"
