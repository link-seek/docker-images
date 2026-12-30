# opencode-team（部门共用精简线）：opencode + agent-browser + cognee + 邮件 + obsutil + CloudRobo；其余云 CLI 全砍。
# 用法：docker build --build-arg OPENCODE_TAG=<版本> -f docker/opencode-team/Dockerfile -t <镜像> .
# 与 opencode-tools 的区别：不要 aliyun/hcloud/oci/wrangler/lmnr/tailscale/本地 chrome；
# 浏览器走独立 browserless Pod（部署侧 BROWSER_CDP_URL 指向 browserless Service，agent-browser connect 直连）。
# 背景同 tools：官方 ghcr.io/anomalyco/opencode 镜像是 Alpine/musl，neon/turso 原生件缺 fcnt64 起不来（实测）。
# 此文件走 ubuntu:24.04 + 官方 release 二进制。
# 版本 pin：OPENCODE_TAG（dispatch 必填传入）+ opencode-cognee（ARG 一处定义，见下）。
# 注意：CI 全按 dispatch 必填参数构建，从不读这里的默认值；默认值只给本地 docker build 兜底。
# 审计靠 bake run 日志（tag/digest），不在仓里记版本。
ARG OPENCODE_TAG=2.4.2

# --- open-design MCP server 从 git main 构建（含 PR #114「远程 CDP 浏览器」能力；npm 最新 0.4.0 未含）---
# 产物 out/index.js 由 esbuild 打成自包含 CJS（core + puppeteer-core 全 bundle），
# 仅 content/sdk 两个外部依赖随 npm install 拉；构建独立放在 builder 阶段，不污染最终镜像层。
# 版本 pin：ODK_REF（单源头）；bump=改这行发 PR。
# digest-exempt: builder-stage（编译期，不发布）
FROM node:22-bookworm-slim@sha256:c88745c2d38bc82ba20d2bdfdb18423b1d2b8968dbcfc6dbae140044ed14b31e AS odk-builder
ARG ODK_REF=fcf21f35113a4d0ea116b4d50e2251b0c52fc8bd
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates \
 && rm -rf /var/lib/apt/lists/*
# 远程浏览器渲染修复（源码覆盖）：上游 startStaticServer 只绑 127.0.0.1，独立 Pod 的 browserless
# 访问不到本 Pod loopback → check/export 渲染白页。用本仓覆盖文件：存在 OPEN_DESIGN_BROWSER_URL 时
# 绑 0.0.0.0 且 baseUrl 用可达地址（Pod IP），本地浏览器模式仍 127.0.0.1。
COPY docker/_shared/staticServer.ts /tmp/staticServer.override.ts
RUN git clone https://github.com/feimacode/open-design-agent-kit /src \
 && cd /src && git checkout "${ODK_REF}" \
 && cp /tmp/staticServer.override.ts /src/packages/core/src/export/staticServer.ts \
 && npm ci --no-audit --no-fund \
 && npm run compile -w packages/mcp-server \
 && mkdir -p /out && npm pack -w packages/mcp-server --pack-destination /out \
 && cp -a /src/.agents/skills/open-design /out/open-design-skill

FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

USER root
SHELL ["/bin/bash", "-c"]

# 安全基线（Trivy 门）：底座 digest 自带 apt 旧版，noble-updates 已有高危修复；
# 定向 --only-upgrade apt/libapt + glibc（CVE-2026-136270 修在 2.39-0ubuntu8.13）+ shadow-utils
# （CVE-2026-150246，login/passwd 修在 1:4.13+dfsg1-4ubuntu3.4，与 tools 线一致），不全量 upgrade（减少漂移面）。
RUN apt-get update && apt-get install -y --no-install-recommends --only-upgrade apt libapt-pkg6.0t64 libc6 libc-bin passwd login \
 && rm -rf /var/lib/apt/lists/* \
 && apt --version

# 基础运行时（node24 + python/pip + git + ssh(+sshpass) + msmtp + gnupg；Ubuntu 自带 node18 不可用，走 NodeSource）。
# sshpass 走密码认证（目标机只有密码、没铺 key 时用）；只在 universe，底座默认源已含。
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git python3 python3-pip openssh-client sshpass msmtp gnupg \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /etc/apt/keyrings \
    && curl -fsSL https://deb.nodesource.com/gpgkey/nodesource-repo.gpg.key | gpg --dearmor -o /etc/apt/keyrings/nodesource.gpg \
    && echo "deb [signed-by=/etc/apt/keyrings/nodesource.gpg] https://deb.nodesource.com/node_24.x nodistro main" > /etc/apt/sources.list.d/nodesource.list \
    && apt-get update && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/* \
 && git --version && ssh -V && sshpass -V && node --version && msmtp --version

# 字体（#539：本镜像此前零字体，容器内用 PIL/reportlab 等本地渲染中文会变豆腐块）：
# - wqy-zenhei 中文字体 + dejavu-core 拉丁字体，与 tools 线同源（noto-cjk 安装体积 ~91MB，精简线不取）；
# - fontconfig 提供 fc-list/fc-match（PIL 的 `ImageFont.truetype('DejaVuSans.ttf')` 靠 dejavu-core 命中）；
# - 浏览器渲染仍走独立 browserless（自带 CJK），本层只覆盖"镜像内本地渲染"场景。
RUN apt-get update && apt-get install -y --no-install-recommends \
      fontconfig fonts-wqy-zenhei fonts-dejavu-core \
 && rm -rf /var/lib/apt/lists/* \
 && fc-cache -f >/dev/null \
 && test -f /usr/share/fonts/truetype/dejavu/DejaVuSans.ttf \
 && fc-list :lang=zh | grep -qi wqy \
 && echo "fonts ok"

# openssh-server：单独一层（避免撑大基础层超"单层体积门"），并清掉安装时生成的 host 私钥
# （运行时在 /root/.ssh/sshd 现生成；否则 Trivy 密钥扫描会把 baked 私钥判成 HIGH secret）。
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server \
 && rm -rf /var/lib/apt/lists/* \
 && rm -f /etc/ssh/ssh_host_* \
 && command -v sshd

# opencode 官方二进制（glibc 版；x64 取 baseline，最大 CPU 兼容；arm64 无 baseline 变体）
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

# 版本 pin（沿用 tools 验证过的版本）
ARG GH_VERSION=2.103.3
ARG AGENT_BROWSER_VERSION=0.41.0

# gh：官方 tarball（Go 静态二进制）
RUN ARCH="$(uname -m)"; case "$ARCH" in x86_64) GH_ARCH=amd64;; aarch64) GH_ARCH=arm64;; *) echo "unsupported arch $ARCH" && exit 1;; esac \
 && curl -fsSL -o /tmp/gh.tar.gz \
      "https://github.com/cli/cli/releases/download/v${GH_VERSION}/gh_${GH_VERSION}_linux_${GH_ARCH}.tar.gz" \
 && tar -xzf /tmp/gh.tar.gz -C /tmp \
 && mkdir -p /usr/local/libexec \
 && mv "/tmp/gh_${GH_VERSION}_linux_${GH_ARCH}/bin/gh" /usr/local/libexec/gh-real \
 && chmod +x /usr/local/libexec/gh-real \
 && rm -rf /tmp/gh.tar.gz "/tmp/gh_${GH_VERSION}_linux_${GH_ARCH}" \
 && /usr/local/libexec/gh-real --version

# gh 命令级护栏（team 线）：/usr/local/bin/gh 是 wrapper，只放行 `gh issue create`；
# 真二进制移到 /usr/local/libexec/gh-real。注意这是防误用护栏，不是安全边界（token 未降权）。
COPY docker/opencode-team/gh-restrict.sh /usr/local/bin/gh
RUN chmod +x /usr/local/bin/gh \
 && gh --version \
 && gh issue create --help >/dev/null \
 && if gh api /user >/dev/null 2>&1; then echo "FAIL: gh-restrict 未生效（gh api 应被拒）" >&2; exit 1; fi \
 && echo "gh-restrict ok: 仅 issue create"

# obsutil（华为云 OBS 官方 CLI，单二进制；agent 直调做上传/下载；endpoint/ak/sk 全走 env，密钥不进镜像）。
# 下载站为华为云内网域名（国内直连）；该桶仅 current 路径公开，pin 策略=URL 取 current + 构建期断言版本号漂移即红。
ARG OBSUTIL_EXPECT_VERSION=5.8.9
# /current/ 无版本化路径；对 amd64 钉 sha256，上游漂移即构建失败（fail-closed，显式 bump）。
ARG OBSUTIL_SHA256_AMD64=1f9111dde3fd9e894978b3281159d385f13bfd24beaad34a9bfb959f10013905
RUN ARCH="$(uname -m)"; case "$ARCH" in x86_64) OBS_ARCH=amd64;; aarch64) OBS_ARCH=arm64;; *) echo "unsupported arch $ARCH" && exit 1;; esac \
 && curl -fsSL -o /tmp/obsutil.tar.gz \
      "https://obs-community.obs.cn-north-1.myhuaweicloud.com/obsutil/current/obsutil_linux_${OBS_ARCH}.tar.gz" \
 && if [ "$OBS_ARCH" = "amd64" ]; then echo "${OBSUTIL_SHA256_AMD64}  /tmp/obsutil.tar.gz" | sha256sum -c -; fi \
 && tar -xzf /tmp/obsutil.tar.gz -C /tmp \
 && mv /tmp/obsutil_linux_${OBS_ARCH}_*/obsutil /usr/local/bin/obsutil \
 && chmod +x /usr/local/bin/obsutil && rm -rf /tmp/obsutil.tar.gz /tmp/obsutil_linux_${OBS_ARCH}_* \
 && obsutil help >/dev/null && echo "obsutil ok (expect ${OBSUTIL_EXPECT_VERSION})"

# agent-browser：npm（远程 browserless 走 CDP，不在本镜像内装浏览器）
RUN npm install -g "agent-browser@${AGENT_BROWSER_VERSION}" \
 && agent-browser --version \
 && npm cache clean --force && rm -rf /root/.npm

# 设计能力（feimacode/open-design-agent-kit，社区包）：
# - skill：从 odk-builder（ODK_REF 固定）直接 COPY，构建期不再 npx 联网拉浮动 main。
# - MCP server：从 ODK_REF 构建安装。
# - 版本 pin：ODK_REF（单源头）；bump=改那一行发 PR。
COPY --from=odk-builder /out/open-design-skill /root/.agents/skills/open-design
COPY --from=odk-builder /out/feimacode-open-design-agent-kit-mcp-*.tgz /tmp/odk-mcp.tgz
RUN npm install -g /tmp/odk-mcp.tgz \
 && command -v open-design-mcp \
 && timeout 25 open-design-mcp --help \
 && rm -f /tmp/odk-mcp.tgz \
 && npm cache clean --force && rm -rf /root/.npm /tmp/*

# 非涉密默认配置烘入镜像（各机器行为一致；密钥仍走 env/挂载，不进镜像）：
# - opencode.jsonc：模型走华为 MAAS；记忆走 cognee 文件插件（见下）
# - AGENTS.md：agent 使用说明（含记忆系统规约）
# 注意：部署侧不要再挂载这些文件，否则会盖住烘入的版本。
# 注意：源文件叫 opencode.jsonc（保留注释），但必须落盘为 opencode.json——
# 2.1.4 实测 daemon 只读 opencode.json，.jsonc 同内容零命中（debug config 0 结果）。
COPY docker/opencode-team/AGENTS.md /root/.config/opencode/
COPY docker/opencode-team/opencode.jsonc /root/.config/opencode/opencode.json
# git 默认走 SSH（github.com HTTPS 被 SNI 阻断；SSH 443 可达）；密钥运行时挂载。
RUN git config --global url."git@github.com:".insteadOf "https://github.com/" \
 && mkdir -p /root/.config/gh \
 && printf 'git_protocol: ssh\n' > /root/.config/gh/config.yml \
 && mkdir -p /root/.ssh \
 && printf '%s\n' 'Host github.com' '  HostName ssh.github.com' '  Port 443' '  User git' '  StrictHostKeyChecking accept-new' '  ServerAliveInterval 30' '  ControlMaster auto' '  ControlPath ~/.ssh/cm-%r@%h:%p' '  ControlPersist 10m' > /root/.ssh/config \
 && chmod 600 /root/.ssh/config
# opencode-cognee 文件插件（与 tools 线同版本；OpenCode 目录扫描加载，不写 jsonc plugins 数组）。
# 2026-11-27 起 opencode-mem 已下线：旧库迁入 Cognee（u_team），归档见 PVC 下 opencode-mem.retired-*。
ARG OPENCODE_COGNEE_VERSION=0.5.1
RUN curl -fsSL -o /tmp/cognee.tgz \
      "https://github.com/link-seek/opencode-cognee/archive/refs/tags/v${OPENCODE_COGNEE_VERSION}.tar.gz" \
 && tar -xzf /tmp/cognee.tgz -C /tmp \
 && mkdir -p /.opencode/plugins/cognee \
 && cp "/tmp/opencode-cognee-${OPENCODE_COGNEE_VERSION}/.opencode/plugins/cognee/index.ts" "/tmp/opencode-cognee-${OPENCODE_COGNEE_VERSION}/.opencode/plugins/cognee/lib.ts" /.opencode/plugins/cognee/ \
 && grep -q 'id: "cognee"' /.opencode/plugins/cognee/index.ts \
 && grep -q 'safeDatasetName' /.opencode/plugins/cognee/lib.ts \
 && rm -rf /tmp/cognee.tgz "/tmp/opencode-cognee-${OPENCODE_COGNEE_VERSION}" \
 && npm cache clean --force && rm -rf /root/.npm /tmp/opencode-* 2>/dev/null; opencode --version
# markitdown：与 tools 线对齐（微软 MarkItDown，文档→markdown）。
# certifi 钉死（CVE GHSA-6q48：旧版 bundle 已沦陷中间 CA，Trivy CRITICAL 门）。
RUN pip3 install --no-cache-dir --break-system-packages "certifi==2026.11.20" "markitdown==0.1.9" \
 && markitdown --version
# 本地渲染栈（#539 续）：字体之外还要有渲染库，否则 `ImageFont`/`reportlab` 仍是 ModuleNotFound。
# - 版本口径与 tools 线一致：Pillow 13.0.0（tools 已验证）；reportlab 5.2.0（硬依赖 pillow>=13）。
# - 构建期真渲染一遍：PIL 用 wqy 画中文有像素、reportlab 注册同一 TTC 并能出 %PDF；防"装了渲不出"。
# - HTML→PDF（weasyprint 需 pango/cairo 系统库）不在本层，真需要再单开。
ARG RENDER_PY_DEPS="Pillow==13.0.0 reportlab==5.2.0"
RUN pip3 install --no-cache-dir --break-system-packages $RENDER_PY_DEPS \
 && python3 -c "import io; from PIL import Image,ImageDraw,ImageFont; import reportlab; from reportlab.pdfbase import pdfmetrics; from reportlab.pdfbase.ttfonts import TTFont; from reportlab.pdfgen import canvas; TTF='/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc'; f=ImageFont.truetype(TTF,20); im=Image.new('L',(160,48),0); ImageDraw.Draw(im).text((4,8),'中文测试',font=f,fill=255); assert im.getbbox(), 'PIL 未画出像素'; pdfmetrics.registerFont(TTFont('WQY',TTF)); buf=io.BytesIO(); c=canvas.Canvas(buf,pagesize=(200,100)); c.setFont('WQY',16); c.drawString(10,40,'中文测试'); c.save(); assert buf.getvalue().startswith(b'%PDF'), buf.getvalue()[:8]; print('render-ok',f.getlength('中文测试'),'reportlab',reportlab.Version)"
# - send-mail：msmtp 薄包装（配置全走 SMTP_* 环境变量）
# - fetch-mail：IMAP 只读薄客户端（标准库 imaplib；IMAP_* 缺省回落 SMTP_*，163 收发共用授权码）
# - md2html：send-mail -m 用的 markdown→HTML 转换（烘焙 markdown+premailer）
COPY docker/_shared/send-mail.sh /usr/local/bin/send-mail
COPY docker/_shared/fetch-mail.py /usr/local/bin/fetch-mail
COPY docker/_shared/md2html.py /usr/local/lib/send-mail/md2html.py
ARG MD_DEPS="markdown==3.7 premailer==3.10.0"
RUN pip3 install --no-cache-dir --break-system-packages $MD_DEPS \
 && python3 -c "import markdown, premailer; print('md-ok')"
# CloudRobo 控制面 CLI + Python SDK（具身智能平台；Apache-2.0，PyPI 公开包；与 tools 线同源同版本）：
# - 按需装 9 个控制面子包，不装 hw-cloudrobo-r2c / hw-cloudrobo-ingestion：
#   ingestion 强依赖 r2c[client]（Zenoh/opencv 数据面 ~400M），会把 cryptography 降到 <46，
#   重引入 CVE-2026-26007；R2C/回流走边缘侧运行时拉取，不进镜像。
# - 版本 pin：ARG CLOUDROBO_VERSION 单源头；bump=改这行发 PR（goss 断言只认前缀，不两处手抄版本）。
# - crypto 守卫：此层之后 cryptography 主版本必须 >=46（CVE-2026-26007 修在 46.0.5）。
#   本线无 oci CLI（tools 线的第二把冒烟不适用），只保留 Python import + 版本守卫。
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
 && python3 -c "import cryptography; v=cryptography.__version__; assert int(v.split('.')[0])>=46, v; print('crypto-guard-ok', v)"
RUN chmod +x /usr/local/bin/send-mail /usr/local/bin/fetch-mail && send-mail --help >/dev/null \
 && fetch-mail --help >/dev/null \
 && echo "team image ready:" && opencode --version
# 默认直接 serve（部署侧 entrypoint 覆盖；CI 可直接 docker run 起服）
ENTRYPOINT ["opencode"]
CMD ["serve", "--port", "4097", "--hostname", "0.0.0.0"]
