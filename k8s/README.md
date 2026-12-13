# k8s/ —— 镜像烘焙预检夹具（非线上真源）

**线上清单真源已迁至 `link-seek/k8s-platform`**（`clusters/prod/apps-staged/`，2026-12-11 完成）。
本目录只服务于 `bake-*.yml` 的 k3d 预检（镜像 tag/digest 与清单兼容性验证），**不要当部署源用**。

| 目录 | 状态 |
|---|---|
| `erpnext/` | 与线上已漂移（PVC storageClass/RWX 改动未回写）；线上以 k8s-platform 为准 |

审计依据：`k8s-platform/docs/runbooks/prod-docker-images-audit.md`。

## 后续

- 镜像本身继续由本仓构建发布到 SWR（`bake-*` 流水线不变）
- 若某应用抽出独立应用仓，其 `deploy/` 将成为真源，本目录对应夹具再删
