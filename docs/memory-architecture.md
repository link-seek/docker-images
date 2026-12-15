# 记忆架构：固定 AGENTS.md + Cognee + 仓 README/docs

> 状态：定稿（2026-12-15）· 决策 issue：link-seek/docker-images#517 · 关联：link-seek/opencode-cognee RFC #2

## 决策一句话

**不再有 L1 文件记忆。** 可检索记忆只放 Cognee；稳定法则只放镜像内 `AGENTS.md`；项目知识只放各仓 `README`/`docs`。

## 三载体与边界

| 内容 | 载体 | 变更方式 | 说明 |
|---|---|---|---|
| 通用法则、红线、工具用法、回复规范 | 镜像 `AGENTS.md` | 改本仓 → PR → 重打镜像 pin digest | 对所有实例成立的才进来；变一次要发一次版 |
| 个人偏好、历史决策、踩坑、项目临时上下文 | **Cognee**（`u_<id>` 私有数据集） | 插件自动 recall/capture；必要时显式 `cognee_memory_*` | 唯一可检索记忆；身份由 `auth.user_id` 注入 |
| 项目架构、长期决策、runbook、接口约定 | 各仓 `README` / `docs` | PR 评审，随代码版本化 | 能被 clone 的人看到，不依赖某个实例 |

## 废除的内容

- `memory/GLOBAL.md`（个人偏好）
- `memory/PROJECTS/<名>.md`（项目架构决策踩坑）
- `memory/DAILY/`（临时沉淀）
- 任何把可检索记忆写进工作区文件的做法

## 例外：任务摘要

`memory/tasks/<id>.md` 保留，但**只作为历史压缩的冻结摘要**：本地文本、不参与召回、不注入上下文、不算「记忆」。压缩机制若下线，该目录一并删除。

## 为什么（12-13 事故教训）

2026-12-13 重建 `cognee-trial` 命名空间时删掉了 Cognee 的旧 PVC，Longhorn 又没有配置 `BackupTarget`（`available=false`），Cognee 用户库/向量库全部丢失；事后只能按 `COGNEE_USERS` 重建账号，历史记忆无法恢复。

事故同时暴露：可检索记忆散落在 L1 文件、Cognee、各实例工作区三处，互不同步；ops 工作区实际只有 `memory/tasks/`，和 `AGENTS.md` 写的不一致。三处并存时，没有任何一处可以被信任为真源。

## 操作规则

1. **写记忆**：默认让插件自动捕获；明确的长期事实用 `cognee_memory_remember`。
2. **写项目知识**：进对应仓的 `README`/`docs` 并开 PR，不写本地文件。
3. **改法则**：改 `docker/opencode-*/AGENTS.md`，走 PR + 重打镜像；不要在容器内改 `/root/.config/opencode/`。
4. **晋升评审**（每月）：稳定的结论 → `AGENTS.md`（法则）或仓 `docs`（项目知识）；错的从 Cognee 删除；矛盾记忆多到评审失效时再考虑 L3 图存储。
5. **无 `COGNEE_*` 的实例**（如 ops-oc，按选择不启用记忆）：只有 `AGENTS.md` + 仓文档可用；`fail-closed`，不报错、不伪造记忆。

## 前提条件

Cognee 现在是单 PVC、单副本，Longhorn `BackupTarget` 为空。全押 Cognee 前必须补备份（Longhorn backup target 或定时导出），否则同样的丢库会重演。备份跟踪见单独 issue。
