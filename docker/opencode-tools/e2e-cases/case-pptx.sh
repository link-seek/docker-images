#!/bin/bash
# CASE-ID: case-pptx
# CASE-DESC: pptx 工具链可用（pptxgenjs 生成 → python-pptx 读回 → LibreOffice 转 PDF → pdftoppm 出图）
# CASE-COST: low
# CASE-SUGGEST: Dockerfile 依赖层或 skill 安装链动了就跑；容器内自包含，无网络、无模型调用。
set -euo pipefail
[ -n "${K8S_EXEC:-}" ] || { echo "FAIL: K8S_EXEC 为空（fine-test.sh 未导出）"; exit 1; }

# 1) Node 侧：pptxgenjs 全局可 require（NODE_PATH），生成 2 页 deck
cat > /tmp/case-pptx-gen.js <<'JS'
const PptxGenJS = require("pptxgenjs");
const p = new PptxGenJS();
p.layout = "LAYOUT_WIDE";
const s1 = p.addSlide(); s1.addText("OpenCode tools · pptx", { x: 0.6, y: 0.6, w: 8, h: 1 });
const s2 = p.addSlide(); s2.addText("可编辑文本框", { x: 0.6, y: 0.6, w: 8, h: 1 });
p.writeFile({ fileName: "/tmp/case-pptx.pptx" }).then(() => console.log("gen-ok"));
JS
$K8S_EXEC sh -c 'cat > /tmp/case-pptx-gen.js' < /tmp/case-pptx-gen.js
timeout 120 $K8S_EXEC node /tmp/case-pptx-gen.js | tee /tmp/case-pptx-gen.out | grep -q 'gen-ok' \
  || { echo "FAIL: pptxgenjs 生成失败"; cat /tmp/case-pptx-gen.out 2>/dev/null || true; exit 1; }

# 2) Python 侧：python-pptx 读回页数与文字（证明是真 OOXML，不是图片壳）
timeout 60 $K8S_EXEC python3 -c "
from pptx import Presentation
d = Presentation('/tmp/case-pptx.pptx')
texts = ' '.join(sh.text_frame.text for s in d.slides for sh in s.shapes if sh.has_text_frame)
print('slides', len(d.slides), '| text', texts[:40])
" | tee /tmp/case-pptx-py.out | grep -q 'slides 2' \
  || { echo "FAIL: python-pptx 读回失败（deck 坏了或缺 python-pptx）"; cat /tmp/case-pptx-py.out 2>/dev/null || true; exit 1; }

# 3) 渲染侧：LibreOffice 转 PDF，pdftoppm 出 PNG（视觉 QA 链）
timeout 180 $K8S_EXEC python3 /root/.agents/skills/pptx/scripts/office/soffice.py --headless --convert-to pdf --outdir /tmp /tmp/case-pptx.pptx \
  || { echo "FAIL: soffice 转 PDF 失败"; exit 1; }
$K8S_EXEC test -s /tmp/case-pptx.pdf
timeout 60 $K8S_EXEC pdftoppm -png -r 72 -f 1 -l 1 /tmp/case-pptx.pdf /tmp/case-pptx-page
$K8S_EXEC sh -c 'ls /tmp/case-pptx-page*.png >/dev/null'
$K8S_EXEC rm -f /tmp/case-pptx-gen.js /tmp/case-pptx.pptx /tmp/case-pptx.pdf /tmp/case-pptx-page*.png
echo "CASE OK: case-pptx（生成 + 读回 + 转 PDF + 出图 全通）"
