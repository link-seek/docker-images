#!/usr/bin/env bash
# 离线运维入口：读取 cognee 插件 outbox（status/doctor/export/import）。
# 在线检查（Cognee 可达性/凭证）走插件 memory_status 工具，不在这里发网络请求。
set -euo pipefail
exec node /usr/local/lib/opencode-cognee/memory-cli.mjs "$@"
