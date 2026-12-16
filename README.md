<div align="center">

# agent-group

**把本机已安装的 AI 命令行工具，编排成一个协作群聊。**

一个 Agent 担任 Leader 负责拆解与派发任务，其余 Agent 作为成员并行协作，
全过程通过 `@提及` 完成交接。

[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-CE422B?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?logo=windows&logoColor=white)](#)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)

<sub>[English](./README.en.md) · 简体中文</sub>

</div>

---

## 目录

- [项目简介](#项目简介)
- [界面](#界面)
- [功能特性](#功能特性)
- [工作原理](#工作原理)
- [环境要求](#环境要求)
- [安装与构建](#安装与构建)
- [使用说明](#使用说明)
- [运行时文件](#运行时文件)
- [配置与限额](#配置与限额)
- [项目结构](#项目结构)
- [开发与测试](#开发与测试)
- [路线图](#路线图)
- [已知限制](#已知限制)
- [参与贡献](#参与贡献)
- [许可证](#许可证)

---

## 项目简介

开发者本机往往同时安装了多个 AI 命令行工具（Claude Code、Codex CLI、Antigravity、
DeepSeek Harness）。它们各自具备完整的推理与工具能力，但彼此隔离，无法协同。

`agent-group` 为这些工具提供一个共享的会话空间：

- 用户向群聊提交一条任务；
- 其中一个 Agent 担任 **Leader**，负责拆解任务并向其他成员派发子任务；
- 其余 Agent 作为 **成员**，在被 `@提及` 时接手；
- 每一轮发言都以 `@目标` 开头，编排器据此决定下一位发言人；
- 全部过程与产物记录在同一份 `.group/chat.md` 与 `.group/任务板.md` 中。

**本项目不做的事**：它不是 LLM 客户端，不是 API 聚合网关，不会代用户登录、
配置密钥或选择模型。它只负责把已经可用的命令行工具组织成一个团队。

---

## 界面

```
┌────────────────────────────────────────────────────────────────────────────┐
│  Agent 群聊                                          ⚙ 设置    ▦ 任务板     │
├───────────────┬────────────────────────────────────────┬───────────────────┤
│  群聊          │  Claude · Leader                       │  任务板            │
│               │  收到，我先拆成三步：读代码、改构建、    │                   │
│  ▸ Claude、    │  再回读验证。                          │  目标              │
│    Codex      │                                        │  把构建脚本改成…   │
│               │  Codex                                 │  ────              │
│  ○ 三人小组    │  @Antigravity 你负责校验产物。          │  待办              │
│               │                                        │   · 校验产物       │
│  ○ 单飞        │  Antigravity                           │  进行中            │
│               │  @Claude 校验完成，退出码 0。           │   · 改构建脚本     │
│  ＋ 发起群聊   │                                        │  已完成            │
│               │  ┌──────────────────────────────┐      │   · 读代码         │
│               │  │ 说点什么…                     │      │                   │
│               │  └──────────────────────────────┘      │                   │
├───────────────┴────────────────────────────────────────┴───────────────────┤
│ 运行记录  ⏸ 暂停  ⏹ 终止        轮次 3/12 · 调用 5/40 · 用时 2:14          │
└────────────────────────────────────────────────────────────────────────────┘
```

---

## 功能特性

| 特性 | 说明 |
|---|---|
| 多群聊 | 左栏切换群聊。每个群拥有独立的工作目录、成员组成与任务板 |
| Leader 与成员 | 由一名 Leader 派发任务，其余成员按 `@提及` 接手；Leader 亦可被 `@` 回 |
| 真实 CLI 调用 | 直接调用本机 `claude` / `codex` / `agy` / `dsh` 可执行文件，不模拟对话 |
| 提及路由 | 解析回复中的 `@目标` 决定下一位发言人；未命中时按回退策略选择 |
| 共享任务板 | `.group/任务板.md` 作为群的共识载体，右栏在每轮结束后刷新 |
| 强制限额 | 轮次、调用次数、单次超时、总时长均由 Rust 侧强制执行，前端仅作展示 |
| 进程树终止 | 子进程挂载至 Job Object，终止时立即回收整棵进程树，不留孤儿进程 |
| 会话恢复 | 应用重启后，对话、任务板、Leader 标记与中断状态均保留 |
| 失败重试 | 调用失败后可从同一轮的失败位置继续，已消耗额度继续累计 |
| 浏览器演示 | 未安装任何 CLI 时，可在浏览器中通过内置演示引擎查看完整流程 |

---

## 工作原理

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant O as Rust 编排器
    participant W as .group/ 工作目录
    participant L as Leader CLI
    participant M as 成员 CLI

    U->>O: 提交一条任务
    O->>W: 初始化 chat.md / 任务板.md
    O->>L: 第 1 次调用（prompt 经 stdin 传入）
    L-->>O: 回复，内含 @成员
    O->>W: 追加答复，写入 runs/ 原始日志
    O->>O: mention::route 解析 @目标
    O->>M: 第 2 次调用
    M-->>O: 回复，内含 @Leader 或 @done
    O->>W: 追加答复
    O-->>U: 通过 agent-group:event 推送事件流
    Note over O: 每轮均检查限额：轮次 / 调用 / 单次超时 / 总时长
```

**关键实现说明**：通过 npm 安装的 CLI 在 Windows 上是 `.cmd` 包装脚本，因此统一采用
`cmd.exe /D /S /C` 加 `raw_arg` 启动；**长 prompt 一律经 stdin 传入，不拼接命令行**，
以避免转义错误与命令行长度限制。

---

## 环境要求

### Windows 用户快速开始

下载发布页提供的 `*-setup.exe` 后直接安装。如果没有附件，请按下节从源码构建。安装包只包含群聊应用，不含任何人的模型账号。使用安装包无需自行安装 Rust 或构建前端。至少准备下列一种本机工具。

- [Codex CLI](https://github.com/openai/codex) 安装后运行 `codex login`，选择 ChatGPT。应用会检查 PATH、用户 npm 目录和 Codex 桌面版的本地 bin 目录。通过 `codex login status` 确认登录类型，不检查具体模型额度。
- [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) 安装后在桌面端登录。找不到 dsh 时，在 Harness 菜单中启用「管理 dsh 命令」，或手动选安装目录中的 `resources\runtime\cli\bin\dsh.cmd`。不要选择桌面程序本身。普通群聊走本机账号，无需 API Key 或桌面插件。

首次打开查看检测结果，点击「发起群聊」，选择成员和工作目录。DeepSeek 的「验证账号」会在临时目录发一条固定测试消息，消耗账号额度，Harness 可能保留测试会话。自动检测不会发送任务。看不到「验证账号」时先检查 CLI 路径。原生接管是可选功能，需另行[配置插件](scripts/deepseek-desktop-smoke.md)，检测到配置不能证明插件在线。

选择 Git 仓库并使用并行任务时需安装 Git 且仓库已有提交。只有 Codex 和 DeepSeek 各一名时，一名是 Leader，另一名按顺序接单。并行派活需要 Leader 之外至少两名成员。

### 从源码构建

| 依赖 | 版本 | 说明 |
|---|---|---|
| Windows | 10 / 11 | 依赖 Job Object 与 WebView2 |
| Node.js | ≥ 20 | 已在 `v26.5.0` 上验证 |
| Rust | ≥ 1.85 | `edition = "2024"` 的最低要求；已在 `1.100.1` 上验证 |
| WebView2 Runtime | 任意 | Windows 11 自带；Windows 10 可能需要单独安装 |
| AI CLI | — | 至少安装一个，**并已完成登录** |

> Windows 编译还需安装 Visual Studio C++ 构建工具。Rust 版本请使用最新稳定版。

---

## 安装与构建

```powershell
git clone https://github.com/fngeeeeeeeee/agent-group.git
cd agent-group
npm install

# 开发模式（支持热更新）
.\scripts\tauri.cmd dev

# 仅生成可执行文件，不生成安装包
.\scripts\tauri.cmd build -- --no-bundle
# 产物：src-tauri\target\release\agent-group.exe
```

运行 `.\scripts\tauri.cmd build -- --bundles nsis` 生成安装包，位置为 `src-tauri\target\release\bundle\nsis\`。脚本沿用当前用户的 Rust 环境。首次打包需要联网下载 NSIS 依赖。

---

## 使用说明

1. 启动应用，在左栏点击「＋ 发起群聊」。
2. 选择要加入的 Agent，并指定其中一名为 Leader。
3. 选择该群的工作目录。该群的全部产物、日志与任务板都会写入此目录下的 `.group/`。
   > 建议使用**纯 ASCII、不含空格**的路径。中文路径可以运行，但 `cmd.exe` 的
   > 代码页会使子进程看到的路径发生变形。
4. 若自动探测未找到某个 CLI，可在弹窗中点击「选路径」手动指定；应用会执行
   `--version` 进行校验。
5. 在输入框中提交任务，Leader 随即开始派发。

---

## 运行时文件

**群的工作目录：**

```
<群工作目录>/
└── .group/
    ├── chat.md          群聊记录，每轮追加
    ├── 任务板.md         目标 / 待办 / 进行中 / 已完成 / 阻塞 / 决策
    └── runs/            每次 CLI 调用的原始输出
        └── 20261210-203413509-1-DeepSeek.log
```

**应用配置目录：**

```
%APPDATA%\agent-group\
├── config.json                    旧版配置，首次读取时导入
└── sessions\
    ├── agent-group.sqlite3        群、设置、消息、任务、执行记录和恢复点
    └── group-*.json               旧版会话，按群导入并保留
```

SQLite 随应用提供。升级后，旧 JSON 文件保留在原处，后续更改写入数据库。工作目录里的 Markdown 和运行日志继续保留。备份前先退出应用，再复制整个配置目录和相关工作目录。

关闭原生接管后，Leader 可用 `@并行` 同时派给至少两名成员。每次执行使用独立目录。Git 项目从当前提交创建工作树，成员看不到主目录尚未提交的改动。普通文件夹复制到群的 `.group` 目录下，单份上限 256 MiB、2 万个文件。副本会保留，请留意磁盘空间。

全员成功后，程序自动合入无冲突的新增和修改。遇到同一路径冲突或删除请求时，请打开「运行记录」，对照成员目录，把要保留的内容手动合并到主目录，再点「采用主目录现状并汇总」。直接确认会保留主目录现状。

重启后，在「运行记录」中查看并行任务。已完成项会保留原答复。请先检查「待核对」项的工作目录和日志，确认需要重做后再手动执行。所有成员都已完成且没有待处理冲突时可点「继续 Leader 汇总」。重启不会自动调用模型。

---

## 配置与限额

默认限额由 `src/types.ts` 中的 `DEFAULT_LIMITS` 定义，并由 Rust 侧强制执行：

| 字段 | 默认值 | 含义 |
|---|---|---|
| `max_rounds` | 12 | 最大对话轮数 |
| `max_calls` | 40 | 最大 CLI 调用次数（由全部成员共享） |
| `per_call_timeout_secs` | 600 | 单次调用超时（10 分钟） |
| `max_duration_secs` | 7200 | 单次会话总时长上限（2 小时） |

---

## 项目结构

```
agent-group/
├── src/                       前端（React 19 + TypeScript）
│   ├── App.tsx                三栏布局、右键菜单、弹窗挂载
│   ├── useGroups.ts           多群状态机（核心）
│   ├── api.ts                 Tauri 调用封装，由 IS_TAURI 决定真实后端或演示模式
│   ├── demo.ts / mock.ts      浏览器演示引擎与模拟数据
│   ├── types.ts               Group / Config / ChatMessage / Limits 等类型
│   ├── panels/                13 个界面面板
│   └── ui/                    Shell / ThemeRoot / icons / contextMenu / clipboard
│
└── src-tauri/                 后端（Rust）
    └── src/
        ├── lib.rs             应用构建器、panic hook、窗口关闭退出
        ├── config.rs          群配置读写与旧版配置迁移
        ├── process.rs         子进程执行：Job Object、超时、整树终止、日志落盘
        ├── agent/             四个 CLI 适配器：claude / codex / agy / dsh
        ├── mention.rs         @目标解析与路由决策
        ├── prompt.rs          群规系统提示与每轮 prompt 构造
        ├── workspace.rs       .group/ 目录、chat.md、任务板模板、runs 日志
        ├── history.rs         会话存档、旧版回读、中断识别、重试存档
        ├── board.rs           任务板解析（兼容中英文小节名与勾选框）
        ├── orchestrator.rs    群聊主循环：派发 → 路由 → 限额 → 事件推送
        └── commands.rs        13 个前端可调用的命令
```

---

## 开发与测试

```powershell
# 前端
npm run dev          # Vite 开发服务器（浏览器演示模式）
npm run build        # tsc + vite build

# 桌面
.\scripts\tauri.cmd dev                        # 开发模式
.\scripts\tauri.cmd build -- --no-bundle       # 仅生成可执行文件

# Rust
cd src-tauri
cargo check
cargo test           # 65 项单元测试
```

> **修改 Rust 侧命令后必须重新执行 `build -- --no-bundle`**，否则运行的是旧版可执行文件。
> Release profile 启用了 `panic = "abort"`、`strip` 与 `lto`：编译较慢，且任何 panic
> 会导致进程以 `0xC0000409` 直接退出。崩溃信息写入
> `%LOCALAPPDATA%\com.agentgroup.app\startup-error.log`。

---

## 路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| Phase 0 / 1 | Tauri 脚手架、四个 CLI 适配器、子进程运行器、配置读写 | 已完成 |
| Phase 2 | 三栏工作台、会话状态机、浏览器演示引擎 | 已完成 |
| Phase 2.5 | 引入 Astryx 组件库，前端渲染层重写 | 已完成 |
| 多群聊 | 左栏切换、独立工作目录、配置迁移 | 已完成 |
| Phase 3 | Rust 编排器、事件推送、任务板实时刷新 | 已完成 |
| Phase 3.5 | 手动指定 CLI 路径 | 已完成（适配器注册表待第五个 CLI 明确后设计） |
| Phase 4 | 会话恢复、失败重试 | 已完成 |
| 前端布局与气泡 | 可拖动栏宽、按发送者区分的聊天气泡 | 方案已确定，待实现 |
| 原生客户端接管 | 在官方客户端中查看与接管同一次任务 | 方案已确定，实现暂停 |
| Phase 5 | NSIS 打包与首次启动引导 | 进行中，待独立机器验收 |

---

## 已知限制

- **暂停仅在两次调用之间生效。** 正在执行的调用需等待其结束，或直接终止。
- 当前兼容性验证集中在 Windows x64 的 Codex 和 DeepSeek Harness，其他安装环境仍需实测。
- **`%APPDATA%` 被重定向至同步盘时**，`rename` 覆盖会返回 `EXDEV`；已回退为直接覆写并提示一次。
- **旧版 `.group/chat.md` 仅能回读对话**，无法还原会话状态；任务板不受影响，始终从文件实时读取。
- **中文与空格路径存在乱码风险。** `cmd.exe` 按控制台代码页解释参数，子进程接收到的路径可能变形，建议优先使用 ASCII 路径。
- **输入框右键仍为系统菜单**（有意保留，以保证剪切与粘贴的可靠性）。
- **前端产物为单一 chunk**（约 910 kB，gzip 约 290 kB），尚未进行代码分割，构建时会出现 chunk 体积警告。
- **新增第五个 CLI 需同时修改 Rust 与前端**：`AgentKind` 为封闭枚举，`config.rs`、`agent/mod.rs`、`types.ts` 及图标配色四处硬编码。

---

## 参与贡献

本项目目前处于快速迭代阶段，欢迎通过 Issue 反馈问题或提出建议。

提交 Pull Request 前请确认：

1. `cargo test` 全部通过；
2. `npm run build` 无错误；
3. 涉及 Rust 命令的改动已重新执行 `build -- --no-bundle` 并完成桌面验证。

---

## 许可证

本项目以 **GNU Affero General Public License v3.0** 授权，完整条款见 [LICENSE](./LICENSE)。

这意味着：

- 你可以自由使用、修改和分发本项目；
- 若你修改后分发本项目，或以网络服务形式向他人提供，**你的修改也必须以 AGPL-3.0 开源**；
- 分发时须保留版权声明与许可证声明。

Copyright (C) 2026 fngeeeeeeeee
