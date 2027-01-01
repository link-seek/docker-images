# opencode-tools（glibc 线）：opencode 运行时（基础 OS + node/python + 官方二进制）+ 记忆插件烘焙。
# 静态 CLI（gh/aliyun/hcloud/kubectl/flux/tailscale/tssh）不在这里：它们由
# docker/opencode-tools-bin 单独发版，chart 的 initContainer 拷进 /opt/opencode-tools 并前置 PATH。
# 这样工具升版不重建本镜像，opencode 升版不重建工具。
# 用法：docker build --build-arg OPENCODE_TAG=<版本> -f docker/opencode-tools/Dockerfile -t <镜像> .
# 背景：官方 ghcr.io/anomalyco/opencode 镜像是 Alpine/musl，原生件兼容性差。
# 此文件改走 ubuntu:24.04 + 官方 release 二进制（opencode.ai/files/bin，非 GHCR）。
# 二进制版本线：v2 tag 有 release 资产（x64/arm64，x64 取 baseline 最大兼容，随 brew 配方）。
# 版本 pin：OPENCODE_TAG（dispatch 传参）+ opencode-cognee（只 Dockerfile 的 ARG 一处定义，构建时注入 jsonc，见下）。
# 注意：CI 全按 dispatch 必填参数构建，从不读这里的默认值；默认值只给本地 docker build 兜底。
# 审计靠 bake run 日志（tag/digest），不在仓里记版本。
ARG OPENCODE_TAG=2.4.3

# 底座 digest pin（2026-10-18，ubuntu 24.04 当日最新 manifest list，不断 arm 兼容）。
# 行为=digest：重打即刷新底座；bump=改这行发 PR。
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

USER root
SHELL ["/bin/bash", "-c"]

# 安全基线（Trivy 门）：底座 digest 自带 apt 旧版，noble-updates 已有高危修复（CVE-2026-109518）；
# 定向 --only-upgrade apt/libapt + glibc（CVE-2026-136270 修在 2.39-0ubuntu8.13）+ shadow-utils
# （CVE-2026-150246，login/passwd 修在 1:4.13+dfsg1-4ubuntu3.4），不全量 upgrade（减少漂移面）。
RUN apt-get update && apt-get install -y --no-install-recommends --only-upgrade apt libapt-pkg6.0t64 libc6 libc-bin passwd login \
 && rm -rf /var/lib/apt/lists/* \
 && apt --version

# 基础运行时（放最前：裸 ubuntu 连 curl 都没有，后面所有下载都靠它）：
# node24（wrangler 要 >=22.12、agent-browser 要 >=22；Ubuntu 自带 node18 不可用，
# 走 NodeSource，与 Dockerfile.runner 同 pattern）+ python+pip + git + ssh(+sshpass) + msmtp + gnupg
# sshpass 走密码认证（目标机只有密码、没铺 key 时用）；只在 universe，底座默认源已含。
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git python3 python3-pip openssh-client sshpass msmtp gnupg jq \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /etc/apt/keyrings \
    && curl -fsSL https://deb.nodesource.com/gpgkey/nodesource-repo.gpg.key | gpg --dearmor -o /etc/apt/keyrings/nodesource.gpg \
    && echo "deb [signed-by=/etc/apt/keyrings/nodesource.gpg] https://deb.nodesource.com/node_24.x nodistro main" > /etc/apt/sources.list.d/nodesource.list \
    && apt-get update && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/* \
 && git --version && ssh -V && sshpass -V && node --version && msmtp --version

# openssh-server：单独一层（避免撑大基础层超"单层体积门"），并清掉安装时生成的 host 私钥
# （运行时在 /root/.ssh/sshd 现生成；否则 Trivy 密钥扫描会把 baked 私钥判成 HIGH secret）。
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server \
 && rm -rf /var/lib/apt/lists/* \
 && rm -f /etc/ssh/ssh_host_* \
 && command -v sshd

# opencode 官方二进制（glibc 版；musl 版另有 -musl 后缀，不要拿错）
# x64 取 baseline（随 brew 配方，最大 CPU 兼容）；arm64 无 baseline 变体
ARG OPENCODE_TAG
RUN ARCH="$(uname -m)"; case "$ARCH" in \
      x86_64) BIN_ARCH=x64-baseline;; \
      aarch64) BIN_ARCH=arm64;; \
      *) echo "unsupported arch $ARCH" && exit 1;; \
    esac \
 && curl -fsSL -o /tmp/opencode.tar.gz \
      "https://opencode.ai/files/bin/${OPENCODE_TAG}/opencode-linux-${BIN_ARCH}.tar.gz" \
 && tar -xzf /tmp/opencode.tar.gz -C /tmp \
 && mv /tmp/opencode /usr/local/bin/opencode \
 && chmod +x /usr/local/bin/opencode \
 && rm -f /tmp/opencode.tar.gz \
 && opencode --version

# （基础运行时已在上一步装好：curl/git/python/ssh/msmtp/node，供下面各工具下载校验）
# 静态 CLI 已拆到 opencode-tools-bin（initContainer 注入 /opt/opencode-tools），这里只留运行时型工具。

# 版本 pin（沿用 Dockerfile.tools 验证过的版本）
ARG OCI_SPEC=oci-cli==3.97.1
ARG AGENT_BROWSER_VERSION=0.45.0

# oci-cli + markitdown：pip（Oracle/微软官方 PyPI）
# certifi 钉死（CVE GHSA-6q48：旧版 bundle 已沦陷中间 CA，Trivy CRITICAL 门）
RUN pip3 install --no-cache-dir --break-system-packages "${OCI_SPEC}" "certifi==2026.11.20" \
 && oci --version
RUN pip3 install --no-cache-dir --break-system-packages markitdown==0.1.9 \
 && markitdown --version

# crypto 后升层（与 oci-cli 的上古 pin 解耦）：CVE-2026-26007 等要求新版；
# oci-cli 若 import 已删 API 会在这里冒烟失败，届时改白名单认，不硬升。
RUN pip3 install --no-cache-dir --break-system-packages --upgrade "cryptography==50.0.2" "pyOpenSSL==26.4.0" \
 && python3 -c "import cryptography, OpenSSL; print('crypto-ok', cryptography.__version__)" \
 && oci --version

# wrangler + agent-browser + lmnr-cli：npm 全局
RUN npm install -g wrangler@4.177.0 ws@8.23.4 \
 && rm -rf /usr/lib/node_modules/wrangler/node_modules/ws /usr/lib/node_modules/wrangler/node_modules/miniflare/node_modules/ws \
 && grep -q '"version": "8.23.4"' /usr/lib/node_modules/ws/package.json \
 && wrangler --version \
 && npm cache clean --force && rm -rf /root/.npm
RUN npm install -g "agent-browser@${AGENT_BROWSER_VERSION}" lmnr-cli@0.5.10 \
 && agent-browser --version \
 && npm cache clean --force && rm -rf /root/.npm

# 设计/Office 能力（Anthropic 官方 skills 的 pptx：SKILL.md + scripts，钉上游 commit）：
# - 取代原 feima-design（feimacode/open-design-agent-kit，MCP + skill）——后者不是 OpenDesign 官方产物；
# - 纯 skill 形态（无 MCP、无 daemon），读/写/改 .pptx/.potx，导出真可编辑文本框；
# - 版本 pin：ANTHROPIC_SKILLS_REF（单源头）；bump=改这行发 PR。
ARG ANTHROPIC_SKILLS_REF=c82f95bc9d46711013adb11f692bcd915f559ce0
RUN curl -fsSL --retry 3 -o /tmp/skills.tgz \
      "https://codeload.github.com/anthropics/skills/tar.gz/${ANTHROPIC_SKILLS_REF}" \
 && tar -xzf /tmp/skills.tgz -C /tmp \
 && mkdir -p /root/.agents/skills \
 && cp -a "/tmp/skills-${ANTHROPIC_SKILLS_REF}/skills/pptx" /root/.agents/skills/pptx \
 && test -f /root/.agents/skills/pptx/SKILL.md \
 && grep -q '^name: pptx' /root/.agents/skills/pptx/SKILL.md \
 && rm -rf /tmp/skills.tgz "/tmp/skills-${ANTHROPIC_SKILLS_REF}"

# pptx skill 的运行时依赖（SKILL.md 末尾 Environment 表）：
# - libreoffice-impress：soffice（缩略图/视觉 QA/老 .ppt 转换），--no-install-recommends 只取 impress 线（不带 java）；
# - poppler-utils：pdftoppm（PDF → PNG 评审）；
# - fonts-wqy-zenhei + fonts-dejavu-core：中文/拉丁渲染，避免 QA 截图掉字变豆腐块。
# 本层约 400MB，低于 1000MB 单层体积门（bake-stack LAYER_SIZE_LIMIT_MB）。
RUN apt-get update && apt-get install -y --no-install-recommends \
      libreoffice-impress poppler-utils fonts-wqy-zenhei fonts-dejavu-core \
 && rm -rf /var/lib/apt/lists/* \
 && soffice --version && pdftoppm -v

# Python 侧（slide_text/thumbnail/clean/validate 都是 python）：python-pptx + Pillow + lxml + defusedxml
ARG PPTX_PY_DEPS="python-pptx==1.0.2 Pillow==13.0.0 lxml==6.2.1 defusedxml==0.7.1"
RUN pip3 install --no-cache-dir --break-system-packages $PPTX_PY_DEPS \
 && python3 -c "import pptx, PIL, lxml, defusedxml; print('pptx-py-ok', pptx.__version__)"

# Node 侧：pptxgenjs 是生成 deck 的主力；sharp/react-icons/react 供 SKILL.md 的图标工作流（要求可直接 require）。
# NODE_PATH 指向全局 node_modules，agent 在任意 cwd 写脚本都能 require('pptxgenjs')；
# NodeSource 装的 node 前缀是 /usr（npm root -g = /usr/lib/node_modules），构建期断言防底座漂移。
# 版本 pin：三个 ARG（bump=改这里发 PR）。
ENV NODE_PATH=/usr/lib/node_modules
ARG PPTXGENJS_VERSION=4.0.1
ARG SHARP_VERSION=0.35.6
ARG REACT_ICONS_VERSION=5.7.0
ARG REACT_VERSION=19.3.1
RUN [ "$(npm root -g)" = "$NODE_PATH" ] || { echo "FAIL: npm root -g=$(npm root -g) 与 NODE_PATH=$NODE_PATH 不一致"; exit 1; } \
 && npm install -g "pptxgenjs@${PPTXGENJS_VERSION}" "sharp@${SHARP_VERSION}" \
      "react-icons@${REACT_ICONS_VERSION}" "react@${REACT_VERSION}" "react-dom@${REACT_VERSION}" \
 && node -e "require('pptxgenjs'); require('sharp'); require('react-icons'); console.log('pptx-node-ok')" \
 && npm cache clean --force && rm -rf /root/.npm /tmp/*

# 非涉密默认配置烘入镜像（各机器行为一致；密钥仍走 env/挂载，不进镜像）：
# - opencode.jsonc：模型走 LiteLLM 网关 + plugins pin 死 opencode-cognee
# - AGENTS.md：agent 使用说明（含记忆系统规约）
# 注意：部署侧不要再挂载这些文件，否则会盖住烘入的版本。
# 注意：源文件叫 opencode.jsonc（保留注释），但必须落盘为 opencode.json——
# 2.1.4 实测 daemon 只读 opencode.json，.jsonc 同内容零命中（debug config 0 结果）。
COPY docker/opencode-tools/AGENTS.md /root/.config/opencode/
COPY docker/opencode-tools/opencode.jsonc /root/.config/opencode/opencode.json
# git 默认走 SSH（github.com 被 SNI 阻断时 HTTPS 不可用；SSH 443 可达）：
# - 全局 insteadOf：任何 https://github.com/... 读写自动改写为 SSH
# - gh CLI 默认协议 ssh（gh repo clone / gh auth git-credential）
# - SSH 路由：github.com → ssh.github.com:443（22 可能被封，443 通用）
# 密钥本身不进镜像，运行时挂载到 ~/.ssh/id_ed25519 / id_rsa / id_github 等默认名；
# 没有 key 时这些配置只是 inert，不会阻塞启动。
RUN git config --global url."git@github.com:".insteadOf "https://github.com/" \
 && mkdir -p /root/.config/gh \
 && printf 'git_protocol: ssh\n' > /root/.config/gh/config.yml \
 && mkdir -p /root/.ssh \
 && printf '%s\n' 'Host github.com' '  HostName ssh.github.com' '  Port 443' '  User git' '  StrictHostKeyChecking accept-new' '  ServerAliveInterval 30' '  ControlMaster auto' '  ControlPath ~/.ssh/cm-%r@%h:%p' '  ControlPersist 10m' > /root/.ssh/config \
 && chmod 600 /root/.ssh/config
# opencode-cognee 插件烘入（纯 TS，零 runtime 依赖；每用户数据集 + REST）。
# OpenCode 只扫描 ~/.config/opencode/{plugin,plugins}/*.{ts,js} 作为文件插件；
# 插件从不可变提交 tarball 安装（含 index.ts + lib.ts； OpenCode/bun 解析相对导入）。
# pin 用提交 SHA 而非 tag：bump = 改这一行 + 重打镜像（0.6.3 tag 带 outbox 锁不回收的 bug，见 opencode-cognee#22）。
ARG OPENCODE_COGNEE_REF=3fce1725f32c9481f081aeccedd31bc3a590c450
RUN curl -fsSL -o /tmp/cognee.tgz \
      "https://github.com/link-seek/opencode-cognee/archive/${OPENCODE_COGNEE_REF}.tar.gz" \
 && tar -xzf /tmp/cognee.tgz -C /tmp \
 && mkdir -p /.opencode/plugins/cognee \
 && cp -a "/tmp/opencode-cognee-${OPENCODE_COGNEE_REF}/.opencode/plugins/cognee/." /.opencode/plugins/cognee/ \
 && grep -q 'id: "cognee"' /.opencode/plugins/cognee/index.ts \
 && grep -q 'safeDatasetName' /.opencode/plugins/cognee/lib.ts \
 && test -f /.opencode/plugins/cognee/outbox.ts \
 && test -f /.opencode/plugins/cognee/capture-policy.ts \
 && test -f /.opencode/plugins/cognee/recall-text.ts \
 && mkdir -p /usr/local/lib/opencode-cognee \
 && cp -a "/tmp/opencode-cognee-${OPENCODE_COGNEE_REF}/scripts/." /usr/local/lib/opencode-cognee/ \
 && test -f /usr/local/lib/opencode-cognee/memory-cli.mjs \
 && rm -rf /tmp/cognee.tgz "/tmp/opencode-cognee-${OPENCODE_COGNEE_REF}" \
 && npm cache clean --force && rm -rf /root/.npm /tmp/opencode-* 2>/dev/null; opencode --version
# - send-mail：msmtp 薄包装（配置全走 SMTP_* 环境变量）
# - fetch-mail：IMAP 只读薄客户端（标准库 imaplib；IMAP_* 缺省回落 SMTP_*，163 收发共用授权码）
# - md2html：send-mail -m 用的 markdown→HTML 转换（烘焙依赖 markdown+premailer，见下）
COPY docker/_shared/send-mail.sh /usr/local/bin/send-mail
COPY docker/_shared/cognee-memory.sh /usr/local/bin/cognee-memory
COPY docker/_shared/fetch-mail.py /usr/local/bin/fetch-mail
COPY docker/_shared/md2html.py /usr/local/lib/send-mail/md2html.py
# send-mail -m 烘焙依赖（社区标准配方；goss 转换冒烟不过则不发版）
ARG MD_DEPS="markdown==3.11.4 premailer==3.10.0"
RUN pip3 install --no-cache-dir --break-system-packages $MD_DEPS \
 && python3 -c "import markdown, premailer; print('md-ok')"
# CloudRobo 控制面 CLI + Python SDK（具身智能平台；Apache-2.0，PyPI 公开包）：
# - 按需装 9 个控制面子包，不装 hw-cloudrobo-r2c / hw-cloudrobo-ingestion：
#   ingestion 强依赖 r2c[client]（Zenoh/opencv 数据面 ~400M），会把 numpy 2.5.5
#   降到 <2.5、cryptography 50.0.2 降到 <46，重引入 CVE-2026-26007；
#   R2C/回流走边缘侧运行时拉取，不进镜像。
# - 版本 pin：ARG CLOUDROBO_VERSION 单源头；bump=改这行发 PR（goss 断言只认前缀，不两处手抄版本）。
# - crypto 守卫：此层之后 cryptography 主版本必须 >=46（CVE-2026-26007 修在 46.0.5），
#   防新增依赖静默降级；oci 必须可用（双冒烟）。
ARG CLOUDROBO_VERSION=0.3.0
RUN pip3 install --no-cache-dir --break-system-packages \
      "hw-cloudrobo-core==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-asset==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-dataset==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-train==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-infer==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-dispatch==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-workspace==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-resource==${CLOUDROBO_VERSION}" \
      "hw-cloudrobo-robot==${CLOUDROBO_VERSION}" \
 && cloudrobo --version \
 && python3 -c "from cloudrobo_core.sdk import Config, HttpClient; Config(); print('cloudrobo-sdk-ok')" \
 && python3 -c "import cryptography; v=cryptography.__version__; assert int(v.split('.')[0])>=46, v; print('crypto-guard-ok', v)" \
 && oci --version
RUN chmod +x /usr/local/bin/send-mail /usr/local/bin/fetch-mail && send-mail --help >/dev/null \
 && fetch-mail --help >/dev/null \
 && echo "tools image ready:" && opencode --version
# 默认直接 serve（compose 仍可用 entrypoint 覆盖；CI 可直接 docker run 起服）
ENTRYPOINT ["opencode"]
CMD ["serve", "--port", "4097", "--hostname", "0.0.0.0"]
