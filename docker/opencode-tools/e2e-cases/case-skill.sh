#!/bin/bash
# CASE-ID: case-skill
# CASE-DESC: Anthropic 官方 pptx skill 随镜像可用（SKILL.md frontmatter + 脚本齐全）
# CASE-COST: low
# CASE-SUGGEST: Dockerfile skill 安装链、AGENTS.md 动了就跑；纯文件断言，无模型。
set -euo pipefail
[ -n "${K8S_EXEC:-}" ] || { echo "FAIL: K8S_EXEC 为空（fine-test.sh 未导出）"; exit 1; }
$K8S_EXEC test -f /root/.agents/skills/pptx/SKILL.md
$K8S_EXEC grep -q '^name: pptx' /root/.agents/skills/pptx/SKILL.md
for s in slide_text.py thumbnail.py add_slide.py clean.py; do
  $K8S_EXEC test -f "/root/.agents/skills/pptx/scripts/$s"
done
$K8S_EXEC test -f /root/.agents/skills/pptx/scripts/office/validate.py
$K8S_EXEC test -f /root/.agents/skills/pptx/scripts/office/soffice.py
echo "CASE OK: case-skill（SKILL.md + 5 个脚本俱在）"
