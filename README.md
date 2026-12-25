# docker-images

自用派生镜像的构建与发布（opencode tools/team/bin 线、browserless、erpnext、omnara）。

## opencode-tools（glibc 线）

第一条流水线：`docker/opencode-tools/Dockerfile` + `bake-tools.yml`。

```text
opencode.ai/files/bin/<tag>/opencode-linux-<arch>.tar.gz（官方 v2 二进制，glibc）
  → ubuntu:24.04 底座 → 云 CLI/运行时 → 烘焙配置 → RUN plugin add（记忆插件）
  → ghcr.io/link-seek/opencode-tools:<tag> + :latest
  → SWR north-9 xieyucheng123（同名，直推）
```

为什么不用官方镜像（Alpine/musl）：官方镜像是 musl 底座，而官方 v2 二进制及云 CLI/原生依赖按 glibc 构建（2026-10 实证：opencode-mem 的 onnxruntime/turso 缺 `fcntl64`，启动即死且静默）。opencode-mem 插件已退役（现为 opencode-cognee 插件），glibc 底座仍是运行前提。

* 版本：dispatch 必填 `opencode_tag`（可选 `image_tag` 指定变体 tag，如 `2.4.3-corouter-gw`），CI 不读 Dockerfile 默认值；Dockerfile 默认值只给本地构建兜底。
* 跟随：周一巡检已关，上游更新靠人发现后手点 dispatch 传版。
* 审计：bake run 日志记 tag/digest（90 天）；仓里不记版本（无 sync-back）。
* 测试：dgoss 成品自检＋双 runner 预检＋细测全绿才转正式版。
* 部署：chart 同在本仓 `charts/opencode` + 三份 values，集群 Flux HelmRelease 对账上线（k8s/opencode-* 已删）。

## 手动触发

Actions → bake-tools → Run workflow，必填 `opencode_tag`（变体用 `image_tag`）。

## 布局约定（2026-11-16 起，2026-11-23 规整）

* Dockerfile 进各自目录：`docker/<名>/Dockerfile`（构建上下文仍是仓根，`docker build -f docker/<名>/Dockerfile .`）。
* `docker/<名>/` 放 hook 与配置（`fine-test.sh`、`goss-bake.yaml`、`preflight-env.conf` 等）。
* `bake-stack.yml` 的 `dockerfile:` 传分目录路径；push 触发 `paths:` 同步改。
* **`docker/_shared/`**：多条镜像线共用的文件（`fetch-mail.py`、`md2html.py`、`send-mail.sh`、`staticServer.ts`）。Dockerfile 里 `COPY docker/_shared/x`；各线专属文件仍留 `docker/<名>/`。
* **`k8s/<app>/`** 是烘焙预检夹具，不是线上真源（线上清单在 `link-seek/k8s-platform` 或独立应用仓，见 `k8s/README.md`）；预检 overlay 路径由 `bake-stack.yml` 的 `k8s_preflight_manifest_path` 指定（`_` 前缀目录不被 Flux 部署）。
* 入口文件统一命名 `ingressroute-tls.yaml`（证书用 `le-prod`；旧名 `ingressroute-staging-tls.yaml` 已废弃）。
* `.opencode/opencode.json` 是本仓 reviewer bot 的 agent 配置，不是任何镜像的运行时配置。
* **workflow 文件名是跨仓契约，不要改**；名字与镜像目录不一致的对照：`bake-team`→`docker/opencode-team`、`bake-tools`→`docker/opencode-tools`；其余 workflow 与目录同名。

## opencode-team（部门共用精简线）

第二条流水线：`docker/opencode-team/Dockerfile` + `bake-team.yml` + `charts/opencode/values-team.yaml`。

```text
opencode 官方 v2 二进制（glibc）→ ubuntu:24.04 → gh + agent-browser + opencode-cognee 插件 + 邮件三件套 + obsutil + CloudRobo + 字体（fontconfig / wqy-zenhei / dejavu）+ 本地渲染（Pillow / reportlab）
  → ghcr.io/link-seek/opencode-team:<tag> + :latest
  → SWR north-9 link-seek（同名，直推）
```

* 与 tools 的区别：不要 aliyun/hcloud/oci/wrangler/tailscale；其余同——浏览器均走各实例独立的 browserless Pod，镜像内无本地 chrome（team / tools / xieyucheng / yingxin 已统一 browserless）。
* 预检（k3d+chart）：`k8s_app: opencode`，chart 同仓 `charts/opencode`；team digest 经 YAML 感知注入，
  browserless 取 manifest tag。
* 细测：pod 内 `agent-browser connect ws://browserless:3000/chromium?token=…` → open → snapshot → screenshot → close。

## browserless-chrome-cjk（远程浏览器，独立 Pod）

第三条流水线：`docker/browserless-cjk/Dockerfile` + `bake-browserless-cjk.yml`。

```text
ghcr.io/browserless/chromium:<tag> + fonts-noto-cjk/emoji → ghcr.io/link-seek/browserless-chrome-cjk:<tag>
  → SWR north-9 link-seek（同名，直推）
```

* 仓库名带 chrome：bake-stack 新预检按镜像名含 chrome 抓 sidecar 行做 k3d import，改骨架影响全线，故命名适配。
* 预检归属 chart，由 bake-team 的 k3d 预检连带验证；本线细测只验单镜像（pressure + CJK + 截图）。

## bootstrap 顺序（首发）

1. dispatch `bake-browserless-cjk`（`browserless_tag=2.63.1`）→ 转正出 `:2.63.1`/`:latest`。
2. dispatch `bake-team`（`opencode_tag=2.3.0`）→ 预检拉 browserless `:latest`，细测连通后转正。
3. `charts/opencode/values-team.yaml` 的 `image.digest` 跟随版本（**仅 chart 渲染兜底**：bake 预检会用当次构建 digest 覆盖；**生产 pin 不在本仓**）。
4. 生产清单：opencode 抽取前在 `k8s-platform` 的 `clusters/prod/apps-staged/opencode/deployment-opencode-team.yaml`（主容器 + `root-home-seed` **两处** digest 同改）；已抽取的应用走各自仓 `deploy/`。Flux 单根对账 OCI 制品；`opencode-team-env` Secret 由 pipeline 播种。

## 发版握手（一个点：镜像 digest）

```
bake-* 转正 → SWR 真实 digest（releases/*.json 记录）
  → 在 k8s-platform（apps-staged）或应用仓 deploy/ 改清单 pin
  → push main → OCI 制品 → 集群 Flux 单根对账
本仓只产镜像 + 预检，不发生产清单、不发 HelmRelease。
```

## 分工：商家 vs 配送（2026-11-23 更新：应用配送已收归本仓 + Flux）

- **商家（本仓 `bake-*`）对镜像负责**：业务逻辑（guard、passthrough、auth、重试、默认配置、插件 bake）全部进镜像，digest 即行为版本号；应用 k8s 清单真源在 `link-seek/k8s-platform` 或独立应用仓，不在本仓 `k8s/`。
- **配送 = Flux 拉 OCI 制品**：集群 Flux 从 SWR 拉 `k8s-platform` / 各应用仓的 OCI 并按其路径对账；本仓 `flux-artifact.yml` 仍打整仓制品，仅历史 lifeboat 场景使用。**infra 只留底座**（旧 `deliver-*` 已退役）。
- **门（`secret-hygiene` / `render-check` 等）只验货**：核密钥卫生与键集合，不碰值。
- **测试对象是镜像**：CI 拉 digest pin 跑 e2e；**回滚 = 换 digest 发 PR**，git 历史即备份。

## 声明式镜像同步（`images/mirror.yaml` + `mirror-images.yml`）

把"哪些上游镜像必须复制进 SWR"变成**声明清单**，在 **GitHub runner**（有干净外网出口）上收敛，**不在集群内跑**（集群连上游不稳，只从 SWR 拉）。

```text
images/mirror.yaml（唯一真相：src → SWR dst）
  → push main / 手动 dispatch：runner 上 skopeo copy --all 复制缺失/不一致镜像进 SWR
  → 每日定时：verify 每个 dst 是否在 SWR（漂移检测，缺失即红）
  → PR（images/** 变更）：只 lint 清单形状（不连网）
```

- 增删镜像 = 改 `images/mirror.yaml` 合 PR。
- 规则：`src`/`dst` 必带 tag、禁 `:latest`（可审计/可复现）；`skopeo copy --all` 保多架构与摘要。
- 凭据：复用 `SWR_LOGIN_USER` / `SWR_LOGIN_PASS`（`skopeo login`，脚本不接触密码）。
- 典型用途：给 infra 的 k3s 组件（如 system-upgrade-controller）提供 SWR 镜像，集群无需外网。
