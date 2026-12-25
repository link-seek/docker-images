# opencode-tools-bin：静态 CLI 工具层，与 opencode-tools 分开发版。
# 产物只有 /tools/*；chart 的 initContainer 把它拷进 emptyDir，
# 主容器把 /opt/opencode-tools 前置到 PATH。
#
# 为什么单独一个镜像：工具升版不重建 opencode，opencode 升版不重建工具；
# 两边各自 pin、各自回滚。
#
# 约束：这里只能放自包含的东西（Go 静态二进制 / shell 脚本）。
# 依赖 node 或 python 运行时的工具（wrangler、agent-browser、oci、markitdown、
# pptx 工具链（LibreOffice/pptxgenjs）、send-mail、fetch-mail）留在主镜像，不要搬过来。
#
# 版本 pin：全部 ARG，bump 只改这里；主镜像不用重建。
# CI 传参优先，默认值只给本地构建兜底。
# 底座 digest 必须字面量（policy_check 只认 FROM 行里的 @sha256:，不接受变量）。
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09 AS builder

ARG GH_VERSION=2.106.0
ARG ALIYUN_VERSION=3.5.4
ARG TAILSCALE_VERSION=1.104.7
ARG KUBECTL_VERSION=1.37.3
ARG FLUX_VERSION=2.10.1
# hcloud 的 OBS 仓库只有“按版本”的路径（cli/<ver>/…）和一个浮动 latest；
# 钉版本 + 校验 sha256，否则每次重打 digest 都会变（构建不可复现）。
ARG HCLOUD_VERSION=7.3.12
ARG HCLOUD_SHA256=cf0a4ffc75b62ebb6691a449855ef27281456e3879f8ff6510afb878ce4b1734
# talosctl 与集群 Talos 版本对齐（A/B 均为 v1.14.7）；集群升版时同步 bump。
ARG TALOSCTL_VERSION=1.14.7

RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl tar gzip \
 && rm -rf /var/lib/apt/lists/*

RUN mkdir -p /out

# gh：官方 tarball（Go 静态二进制）
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /tmp/gh.tar.gz "https://github.com/cli/cli/releases/download/v${GH_VERSION}/gh_${GH_VERSION}_linux_${A}.tar.gz"; \
    tar -xzf /tmp/gh.tar.gz -C /tmp; \
    install -m 0755 "/tmp/gh_${GH_VERSION}_linux_${A}/bin/gh" /out/gh; \
    rm -rf /tmp/gh.tar.gz "/tmp/gh_${GH_VERSION}_linux_${A}"

# aliyun CLI v3：官方 tarball
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /tmp/aliyun.tgz "https://github.com/aliyun/aliyun-cli/releases/download/v${ALIYUN_VERSION}/aliyun-cli-linux-${ALIYUN_VERSION}-${A}.tgz"; \
    tar -xzf /tmp/aliyun.tgz -C /tmp; \
    install -m 0755 /tmp/aliyun /out/aliyun; \
    rm -f /tmp/aliyun.tgz

# hcloud（华为云 KooCLI）：官方 OBS，按版本路径取并校验 sha256（不跟随 latest）
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /tmp/hcloud.tgz "https://ap-southeast-3-hwcloudcli.obs.ap-southeast-3.myhuaweicloud.com/cli/${HCLOUD_VERSION}/huaweicloud-cli-linux-${A}.tar.gz"; \
    echo "${HCLOUD_SHA256}  /tmp/hcloud.tgz" | sha256sum -c -; \
    tar -xzf /tmp/hcloud.tgz -C /tmp; \
    install -m 0755 /tmp/hcloud /out/hcloud; \
    rm -f /tmp/hcloud.tgz

# tailscale + tailscaled：官方静态二进制（userspace 模式无需 /dev/net/tun / NET_ADMIN）
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /tmp/tailscale.tgz "https://pkgs.tailscale.com/stable/tailscale_${TAILSCALE_VERSION}_${A}.tgz"; \
    tar -xzf /tmp/tailscale.tgz -C /tmp; \
    install -m 0755 "/tmp/tailscale_${TAILSCALE_VERSION}_${A}/tailscale" /out/tailscale; \
    install -m 0755 "/tmp/tailscale_${TAILSCALE_VERSION}_${A}/tailscaled" /out/tailscaled; \
    rm -rf /tmp/tailscale.tgz "/tmp/tailscale_${TAILSCALE_VERSION}_${A}"

# kubectl：官方 release 二进制
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSLo /out/kubectl "https://dl.k8s.io/release/v${KUBECTL_VERSION}/bin/linux/${A}/kubectl"; \
    chmod 0755 /out/kubectl

# flux：官方 GitHub release 二进制（与控制器同版）
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /tmp/flux.tar.gz "https://github.com/fluxcd/flux2/releases/download/v${FLUX_VERSION}/flux_${FLUX_VERSION}_linux_${A}.tar.gz"; \
    tar -xzf /tmp/flux.tar.gz -C /tmp; \
    install -m 0755 /tmp/flux /out/flux; \
    rm -f /tmp/flux.tar.gz

# talosctl：官方静态二进制（Talos 层运维：etcd/节点/apply-config）
# 与 kubectl/flux 同属集群运维工具；API 证书校验依赖最终层的 ca-certificates。
RUN set -eux; ARCH="$(uname -m)"; case "$ARCH" in x86_64) A=amd64;; aarch64) A=arm64;; *) echo "unsupported arch $ARCH"; exit 1;; esac; \
    curl -fsSL -o /out/talosctl "https://github.com/siderolabs/talos/releases/download/v${TALOSCTL_VERSION}/talosctl-linux-${A}"; \
    chmod 0755 /out/talosctl

# tssh：仓内脚本（key-only SSH 包装；依赖主镜像的 /bin/sh 与 ssh）
COPY docker/opencode-tools/tssh.sh /out/tssh
RUN chmod 0755 /out/tssh

# 构建期冒烟：每个二进制都要能跑（scratch 里没法跑，所以在 builder 里验）
RUN set -eux; \
    /out/gh --version; \
    /out/aliyun --version; \
    /out/kubectl version --client; \
    /out/flux --version; \
    /out/talosctl version --client; \
    /out/tailscale version; \
    /out/tssh --help >/dev/null; \
    printf 'y\n' | /out/hcloud version

# 最终层用 ubuntu（与主镜像同底座，带 /bin/sh + cp 供 initContainer 拷贝）。
# 不做 scratch：initContainer 需要 shell 才能把 /tools 复制进 emptyDir。
FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

# 与主镜像同一条安全基线（否则 Trivy 会在旧 apt 上报 CVE，和主镜像不一致）。
# ca-certificates 必须有：工具可能在裸镜像里被直接执行（CI 探针），没有根证书 TLS 会失败。
# glibc CVE-2026-136270 修在 2.39-0ubuntu8.13，与主镜像一致。
# shadow-utils CVE-2026-150246（login/passwd）修在 1:4.13+dfsg1-4ubuntu3.4，同样定向升级。
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && apt-get install -y --no-install-recommends --only-upgrade apt libapt-pkg6.0t64 libc6 libc-bin passwd login \
 && rm -rf /var/lib/apt/lists/*
RUN test -s /etc/ssl/certs/ca-certificates.crt

COPY --from=builder /out/ /tools/
