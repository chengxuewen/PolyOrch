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

**下一代实现在 `next` 分支推进：Phase 0a-2b 已本地通过，Phase 2c 本地前提/IDE 范围已落地（平台 runner 待定），
T3-0 指标基础已落地；D78 增加五栈公共示例、仓库根 dogfood 配置与可执行 TUI，D80 将交互 TTY 默认路径升级为
全屏交互 TUI（`--plain`/禁用时保留行式回退）；D81 增加鼠标与滚动条交互、响应式布局、统一 Workspace Outline
（Targets+Tasks 与 Needs/Used by 引用）、日志换行/跟随、Details 滚动及 Action Palette；D82 增加 `--env` 绑定切换、
干净 provider 环境、Node 显式包管理器选择、根/教程默认 pixi 环境与发布包内置固定版 pixi。** 替代方案是静态 TOML（`polyorch.toml`）驱动的
Rust workspace CLI（`polyorch`），在分支 `next` 上直接替换，不做兼容层；公开 v0.1.0 tag/release 与
GitHub 托管 CI 尚未声明。旧 CMake 辅助面仅保留在旧线，按 D61/R1 处于**仅维护**状态。

| | |
|---|---|
| 目标技术栈（v0.1.0） | Rust CLI + 闭合静态 TOML schema；Linux x64 + Pixi；内置 CMake/Cargo/process 适配器与能力卡；内嵌官方 Bellard QuickJS `2026-06-04` 与最小 JS 宿主 API；可移植 per-platform lock + 本机状态/provenance；fd 相对限制文件安全层；四个正交扩展面 + Phase 2a-1 四面插件协议；核心自算 provenance/产物/诊断；阶段门 0a/0b/1a/1b/2a-1/2a-2/2b/2c/3 |
| 决策记录 | `.agents/memorys/decisions.md` 的 D56-D81；架构基线 `docs/architecture.md`；详细契约 `docs/plans/next-gen-orchestrator/DESIGN.md` |
| 文档入口 | 从 [`docs/README.md`](./docs/README.md) 开始（英文为主，`README_zh.md` 为中文镜像） |
| 日常治理入口 | `./polyorch.sh`（`version`、`init`、`agents sync|check|status`、`mcp status|pins|setup|sync|index|usage`、`check [--strict]`、`ci`、`gate`；其余任务在 `POLYORCH_TOOLCHAIN=auto|pixi|native` 下转发到 `.agents/pixi.toml`） |
| 门禁 | `bash scripts/check.sh --strict`（单一 census：`bash scripts/check.sh --list`）；当前旧线产品套件基线仍按环境条件记录在 `.agents/memorys/status.md` |

记忆 MCP 工作流：MCP 仅只读检索；持久记忆用受控编辑直接写入规范 `.agents/memorys/**/*.md`
（决策仅追加、写前密钥预检），然后运行 `./polyorch.sh agents sync` 与
`pixi run --manifest-path .agents/pixi.toml -e default memory-index`
（详见 [`docs/governance/memory-mcp-runbook.md`](./docs/governance/memory-mcp-runbook.md)）。

关键目标裁决：

- **原生工具负责构建，PolyOrch 负责编排。** `polyorch.toml` 只含静态连接/编排事实；跨 target 边用显式
  typed `needs`（`target:`、`task:`、`artifact:`），v1 不从原生 manifest 自动推断跨 target 边，也不引入
  TOML 条件/插值语言。
- **单一内嵌 QuickJS JS 脚本栈。** 固定官方 Bellard QuickJS `2026-06-04` 快照静态链接进
  `polyorch`，JS/ES 模块任务在隔离 runner 中运行，带默认时限/内存/栈/中断配额/日志缓冲、确定性
  profile、仅工作区相对模块、只读任务上下文与声明输出区写入；禁用字节码/std/os；自管更新/CVE/
  模糊与内存检查/许可声明。不依赖外部 Python/Node/Lua 运行时；runner 是资源/故障隔离，不是
  OS 安全沙箱；拒绝 Boa；Starlark 仅 backlog。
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
- **诚实保证与可移植性。** `polyorch.lock` 只含可移植 per-platform resolution（host 路径/摘要进本机
  状态/provenance）；`--locked` 不改 lock 但可物化锁定环境；`--frozen` 再加 PolyOrch 无网络/无下载/
  无安装/无 lock 与环境写入且 provider 必须已锁定/验证（允许任务输出/日志/provenance；host 不宣称
  OS hermetic；system 不暗中替换）；`plan`/`--dry-run` 仅只读探测（configure 显式）。
- **闭合 schema、插件与分阶段交付。** 闭合静态 TOML v1（单 provider 绑定、`platform_sets`、受控选择
  项、无自由 metadata）；统一选择器与四份版本化机器契约；`init`/`doctor`/`dependents`/`clean`；Phase 0
  拆 0a 定稿→0b 冻结门，Phase 1 拆 1a 核心→1b 发布/可用性，Phase 2 拆 2a-1 协议/夹具→2a-2 provider/
  托管库/并行/证明/SARIF+JUnit 导出；缓存/CAS/Bundle/Web/IDE 仍不在 v1；TUI 在 Phase 2 作为薄前端落地
  （D78 行式/流式，D80 全屏交互，D81 Workspace Outline/鼠标/滚动条/Action Palette 与 `--plain` 回退，D82 环境绑定/工具链/TUI 配置节点展示，不复制引擎或凭据）。
- **贡献者引导（D65，计划在 `next` 线落地）。** 仓库根单一 `bootstrap.sh`（v1 Linux
  x64）：无副作用 `-h`/`--help`、A+ C 编译器探测 + 交互确认的发行版包自动安装
  （`--install-compiler`/`--no-install-compiler`）、仅本次生效的 `--mirror cn`、
  `--release`，并直接复用已有 `CC`/虚拟环境；提交 `rust-toolchain.toml`/`Cargo.lock`；
  不默认内置 Zig/Pixi/Nix 下载器（可选 Dev Container 文档作为零主机改动路线）。发布二进制
  用户无需 Rust/C 编译器或 bootstrap；`polyorch init`/`doctor` 仍是产品命令。当前旧线的
  `./bootstrap.sh` 仅治理/pixi，不带到新线。

## 仓库结构

```text
docs/                                 文档枢纽 —— 从 docs/README.md 开始
  README.md                           文档索引与阅读路径
  whitepaper.md                       冻结的 v1.0 记录（历史快照，非工作权威）
  architecture.md                     目标设计基线（D56-D65，含示意图）
  tutorials.md                        目标工作流教程（尚未可执行）
  derived/                            工作用产品面：adapters、cli、environment、naming、competitive-analysis、outline
  modules/                            目标内部参考：契约、工作流、错误、测试、surface 清单、第三方扩展面
  reference/                          外部来源的相关项目画像（研究区）
  governance/                         上下文预算、reuse-first 投影、本地记忆操作手册/证据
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
