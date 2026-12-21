# PolyOrch

[English](./README.md) | **简体中文**

> **A scalable build orchestrator for polyglot monorepos.**
>
> *Adapter-based integration for heterogeneous build systems, environments, and package managers.*
>
> **面向多语言 monorepo 的可扩展构建编排器。**

PolyOrch 面向多语言 monorepo：多种语言、多套构建系统、一张编排图，但不替代原生构建工具与包管理器。
原生 manifest 保持权威；PolyOrch 负责连接、顺序、环境解析、有界执行、lock/frozen 语义、诊断与 provenance。

## 状态

**目标架构已确定（D56-D62）；下一代实现尚未开始。** 替代方案是静态 TOML（`polyorch.toml`）驱动的
Rust workspace CLI（`polyorch`），在同一仓库的长期分支（工作名 `next`）上直接替换，不做兼容层。
当前分支源码树仍包含旧的 CMake 辅助面，按 D61/R1 处于**仅维护**状态，直到 v0.1.0 切换/归档；
旧线实现细节保留在 git 历史与决策记录中。

| | |
|---|---|
| 目标技术栈（v0.1.0） | Rust CLI + 静态 TOML schema；Linux x64 + Pixi；内置 Cargo/CMake/process 适配器；内置 `copy`/`link` 原子任务与内嵌 QuickJS JS 脚本 runner；四个正交扩展面；lock/frozen/provenance/诊断 |
| 决策记录 | `.agents/memorys/decisions.md` 的 D56-D62；架构基线 `docs/architecture.md`；详细契约 `docs/plans/next-gen-orchestrator/DESIGN.md` |
| 文档入口 | 从 [`docs/README.md`](./docs/README.md) 开始（英文为主，`README_zh.md` 为中文镜像） |
| 日常治理入口 | `./polyorch.sh`（`version`、`init`、`agents sync|check|status`、`mcp status|pins|setup|sync|index`、`check [--strict]`、`ci`、`gate`；其余任务在 `POLYORCH_TOOLCHAIN=auto|pixi|native` 下转发到 `.agents/pixi.toml`） |
| 门禁 | `bash scripts/check.sh --strict`（单一 census：`bash scripts/check.sh --list`）；当前旧线产品套件基线仍按环境条件记录在 `.agents/memorys/status.md` |

关键目标裁决：

- **原生工具负责构建，PolyOrch 负责编排。** `polyorch.toml` 只含静态连接/编排事实；跨 target 边用显式
  typed `needs`（`target:`、`task:`、`artifact:`），v1 不从原生 manifest 自动推断跨 target 边，也不引入
  TOML 条件/插值语言。
- **单一内嵌 QuickJS JS 脚本栈。** 固定版本 vendored QuickJS 静态链接进 `polyorch` 二进制，JS/ES
  模块任务（`runtime = "js"`）在同二进制隔离 runner 子进程中执行，带资源限制/日志/取消；不依赖外部
  Python/Node/Lua 编排运行时；拒绝 Boa；Starlark 仅保留为配置宏 backlog。
- **内置原子操作单一注册表。** `copy` 与文件系统 `link`（symlink/hardlink、工作区受限）只有一份 Rust
  实现，统一暴露为 TOML 任务、leaf CLI（`polyorch fs copy`/`fs link`）和生成的 JS 宿主绑定
  （`polyorch.fs.*` + `.d.ts`）。打包格式/编译链接仍归原生工具或图任务。
- **四个正交扩展面。** BuildAdapter、Toolchain/EnvironmentProvider、DependencyProvider、
  ExecutionProvider；v1 为内置 Rust trait，Phase 2 协议冻结后提供外部 JSON-RPC 2.0/stdio；工具发现
  host-first，Phase 2 仅有窄托管库 `pixi`/可选 `uv`。
- **平台与 Linux 二进制兼容。** 保留 `os-arch` canonical 平台 ID，并在 ID 之外增加可选结构化前提
  （libc/glibc/libstdc++/kernel/distro/macOS/MSVC）；执行/导入前按 PEP 600 glibc `(major,minor)`、
  `GLIBCXX_*` 符号版本、static/musl 规则校验并报稳定 PLATFORM 诊断；v1 仅验证 `linux-x64`；不打包
  glibc、不虚报未验证架构。
- **明确的 v1 边界。** 任务缓存、CAS、Bundle 导出/导入、CacheBackend/BundleStore、TUI/Web/IDE 不进入
  v1，属于需实测触发/新裁决的 Phase 2/3 候选。`polyorch.lock` 只记录 resolution/plan（不含产物内容
  摘要）；`--locked` 不改 lock 但可物化锁定环境；`--frozen` 再加无网络/无下载/无安装/无写入且仅
  hermetic。

## 仓库结构

```text
docs/                                 文档枢纽 —— 从 docs/README.md 开始
  README.md                           文档索引与阅读路径
  whitepaper.md                       冻结的 v1.0 记录（历史快照，非工作权威）
  architecture.md                     目标设计基线（D56-D62，含示意图）
  tutorials.md                        目标工作流教程（尚未可执行）
  derived/                            工作用产品面：adapters、cli、environment、naming、competitive-analysis、outline
  modules/                            目标内部参考：契约、工作流、错误、测试、surface 清单、第三方扩展面
  reference/                          外部来源的相关项目画像（研究区）
  governance/                         生成的上下文预算与 reuse-first 投影
  plans/agent-governance-port/        已跟踪的治理移植计划
  plans/next-gen-orchestrator/        下一代白皮书、架构、设计与计划
cmake/                                旧线 CMake 辅助面（仅维护；随 D16/D61 切换退役）
tests/                                旧线 CMake fixture 测试套件（仅维护）
examples/                             旧线示例族（仅维护）
pkg-deps/                             包源 fixture（旧线维护）
scripts/                              激活三件套、polyorch.sh 入口、门禁、治理脚本
.agents/                              治理源：rules、memorys、skills、roles、teams、templates
.opencode/                            opencode 配置
CMakeLists.txt                        旧线版本来源（切换前）
AGENTS.md / SKILL.md / CONSTRAINTS.md 生成/agent 知识入口
```

## 从哪里开始

| 你是 | 读 |
|---|---|
| 初次接触本项目 | [`docs/README.md`](./docs/README.md) —— 文档枢纽 |
| 评估设计 | [`docs/architecture.md`](./docs/architecture.md)，然后 [`docs/plans/next-gen-orchestrator/DESIGN.md`](./docs/plans/next-gen-orchestrator/DESIGN.md) |
| 准备实现 Phase 0/1 | [`docs/plans/next-gen-orchestrator/PLAN.md`](./docs/plans/next-gen-orchestrator/PLAN.md)、[`docs/tutorials.md`](./docs/tutorials.md) |
| 在此工作的 agent | [`AGENTS.md`](./AGENTS.md) —— 知识库与约束 |
| 找某个技能 | [`SKILL.md`](./SKILL.md) —— 技能登记表 |

## 许可证

Apache-2.0 —— 见 [`LICENSE`](./LICENSE)。下一代替代线的 Rust workspace 计划采用 MIT OR Apache-2.0
双许可（D56/D61）。

`docs/reference/xmake-skills/` 下的 58 个 `xmake-*` / `xrepo-*` 技能是同一许可证下的第三方内容
（2026-10-08 起退出技能加载器，仅作参考语料），vendored 自 `xmake-io/xmake-skills`；其来源、
pinned commit 与修改声明记录在
[`docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md`](./docs/reference/xmake-skills/XMAKE-ATTRIBUTION.md)。

---

> 本文件是 [`README.md`](./README.md) 的中文镜像，供人阅读。两者不一致时，以英文版为准。
> 它是本项目里唯一被允许包含中文正文的产物 —— 见 `.agents/memorys/conventions.md` C4 第 3 条。
