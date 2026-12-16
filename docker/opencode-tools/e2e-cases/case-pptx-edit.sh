#!/bin/bash
# CASE-ID: case-pptx-edit
# CASE-DESC: pptx 编辑链可用（pptxgenjs 造页 → add_slide 复制页 → python-pptx 读回 → validate.py 全量校验 → slide_text 抽取）
# CASE-COST: low
# CASE-SUGGEST: skill 脚本、python 依赖层动了就跑；容器内自包含，无网络、无模型。
set -euo pipefail
[ -n "${K8S_EXEC:-}" ] || { echo "FAIL: K8S_EXEC 为空（fine-test.sh 未导出）"; exit 1; }
SKILL_DIR=/root/.agents/skills/pptx

# 1) 造一份 2 页 deck（pptxgenjs）
cat > /tmp/case-edit-gen.js <<'JS'
const PptxGenJS = require("pptxgenjs");
const p = new PptxGenJS();
p.layout = "LAYOUT_WIDE";
const a = p.addSlide(); a.addText("第一页", { x: 0.6, y: 0.6, w: 8, h: 1 });
const b = p.addSlide(); b.addText("第二页", { x: 0.6, y: 0.6, w: 8, h: 1 });
p.writeFile({ fileName: "/tmp/case-edit.pptx" }).then(() => console.log("gen-ok"));
JS
$K8S_EXEC sh -c 'cat > /tmp/case-edit-gen.js' < /tmp/case-edit-gen.js
timeout 120 $K8S_EXEC node /tmp/case-edit-gen.js | grep -q 'gen-ok' \
  || { echo "FAIL: 初始 deck 生成失败"; exit 1; }

# 2) 复制第 1 页（add_slide.py 做包级登记：Content_Types/presentation.rels/sldIdLst/app.xml）
timeout 120 $K8S_EXEC python3 "$SKILL_DIR/scripts/add_slide.py" /tmp/case-edit.pptx slide1.xml -o /tmp/case-edit3.pptx \
  || { echo "FAIL: add_slide.py 复制页失败"; exit 1; }

# 3) python-pptx 读回页数（真 OOXML 结构，不是图片壳）
timeout 60 $K8S_EXEC python3 -c "
from pptx import Presentation
d = Presentation('/tmp/case-edit3.pptx')
print('slides', len(d.slides))
" | tee /tmp/case-edit-py.out | grep -q 'slides 3' \
  || { echo "FAIL: 复制后不是 3 页（add_slide 包登记坏了）"; cat /tmp/case-edit-py.out 2>/dev/null || true; exit 1; }

# 4) validate.py 全量校验（schema/relationship/content-type/chart）
timeout 180 $K8S_EXEC python3 "$SKILL_DIR/scripts/office/validate.py" /tmp/case-edit3.pptx \
  | tee /tmp/case-edit-validate.out | grep -q 'All validations PASSED!' \
  || { echo "FAIL: validate.py 未通过（编辑后包结构不合法）"; cat /tmp/case-edit-validate.out 2>/dev/null | tail -20 || true; exit 1; }

# 5) slide_text.py 抽取（读回链路）
timeout 60 $K8S_EXEC python3 "$SKILL_DIR/scripts/slide_text.py" /tmp/case-edit3.pptx \
  | tee /tmp/case-edit-text.out | grep -q 'Slide number: 1' \
  || { echo "FAIL: slide_text.py 抽不到页标记"; cat /tmp/case-edit-text.out 2>/dev/null | head -10 || true; exit 1; }

$K8S_EXEC rm -f /tmp/case-edit-gen.js /tmp/case-edit.pptx /tmp/case-edit3.pptx
echo "CASE OK: case-pptx-edit（复制页 + 读回 + 全量校验 + 文字抽取 全通）"
