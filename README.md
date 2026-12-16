<div align="center">

# agent-group

**把本机装好的 AI 命令行工具，编成一个真正会协作的群聊。**

Claude Code、Codex CLI、Antigravity、DeepSeek Harness 各自为战？
给它们一个群聊 —— 一个当 Leader 派活，其余按 `@提及` 接单，共享任务板与工作目录。

[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-CE422B?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?logo=windows&logoColor=white)](#)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)

[![Download Windows installer](https://img.shields.io/badge/Download-Windows%20x64%20installer-2ea44f?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.1/agent-group_0.1.1_x64-setup.exe)
[![Release](https://img.shields.io/badge/Release-v0.1.1%20preview-7c8cff?style=for-the-badge)](https://github.com/fngeeeeeeeee/agent-group/releases/tag/v0.1.1)

<sub>[English](./README.en.md) · 简体中文</sub>

</div>

> [!WARNING]
> `v0.1.1` 是**预发布版**。安装包**未签名**，Windows SmartScreen 会拦截一次（“更多信息 → 仍要运行”）。
> 升级前请先备份 `%APPDATA%\agent-group` 与群工作目录。

---

## 目录

- [这是什么](#这是什么)
- [界面](#界面)
- [主要特性](#主要特性)
- [工作方式](#工作方式)
- [下载与安装](#下载与安装)
- [第一次使用](#第一次使用)
- [从源码构建](#从源码构建)
- [工作目录与数据](#工作目录与数据)
- [配置与限额](#配置与限额)
- [项目结构](#项目结构)
- [开发与测试](#开发与测试)
- [状态与路线图](#状态与路线图)
- [已知限制](#已知限制)
- [参与贡献](#参与贡献)
- [许可证](#许可证)

---

## 这是什么

开发者本机往往同时装了好几个 AI 命令行工具。它们各自能干活，却彼此隔离：
你看不到它们在做什么，也没法让它们分工。

`agent-group` 开一个群，把它们放进去：

- 你发一句话任务；
- 一个 Agent 担任 **Leader**，负责拆解任务、把子任务派给成员；
- 成员以 `@` 交接，编排器据此决定下一位发言的 Agent；
- 全程记录、任务板、原始日志都落在同一个工作目录里；
- 轮次、调用次数、单次超时和总时长全部由 Rust 侧强制执行。

**它不是** LLM 客户端，不是 API 聚合网关，也不替你登录、配 Key、选模型。
它只做一件事：**把已经可用的 CLI 组织成一个团队。**

---

## 界面

```
┌────────────────────────────────────────────────────────────────────────────┐
│  Agent 群聊                                          ⚙ 设置    ▦ 任务板     │
├───────────────┬────────────────────────────────────────┬───────────────────┤
│  群聊          │  Claude · Leader                       │  任务板            │
│               │  收到，我拆成两步：读代码、改构建。      │                   │
│  ▸ 发布前检查   │                                        │  目标              │
│    ● 文档整理   │  Codex                                 │  把构建脚本改成…   │
│  ○ 单飞        │  @Antigravity 你负责校验产物。          │  ────              │
│  ＋ 发起群聊   │                                        │  待办              │
│               │  Antigravity                           │   · 校验产物       │
│               │  @Claude 校验完成，退出码 0。           │  进行中            │
│               │                                        │   · 改构建脚本     │
│               │  ┌──────────────────────────────┐      │  已完成            │
│               │  │ 说点什么…                     │      │   · 读代码         │
│               │  └──────────────────────────────┘      │                   │
├───────────────┴────────────────────────────────────────┴───────────────────┤
│ 运行记录  ⏸ 暂停  ⏹ 终止        轮次 3/12 · 调用 5/40 · 用时 2:14          │
└────────────────────────────────────────────────────────────────────────────┘
```

三栏工作台：左侧群聊，中间对话，右侧任务板，底部运行记录。支持 Gothic / Neutral 两套主题、可拖动栏宽、窄窗口下任务板从右侧浮出。

---

## 主要特性

| | 能力 | 说明 |
|---|---|---|
| 🗂 | **多群聊** | 每个群拥有独立工作目录、成员、会话与任务板 |
| 👑 | **Leader 与成员** | 一个 Leader 拆解并派活，其余按 `@提及` 接单；Leader 也可被 `@` 回 |
| ⚡ | **真实 CLI 调用** | 调用本机 `claude` / `codex` / `agy` / `dsh`，不是模拟对话 |
| 🎯 | **`@` 路由** | 解析回复中的 `@目标` 决定下一位；未命中时按回退策略选择 |
| 🧵 | **并行派活** | 关闭原生接管后，Leader 用 `@并行` 同时派给多名成员；单项失败可单独重试 |
| 🗃 | **文件隔离与合入** | Git 项目为每次尝试建独立 worktree，普通目录复制副本；汇总前检查冲突，无冲突的新增与修改自动合入 |
| 📋 | **共享任务板** | `.group` 群目录下的 `任务板.md` 是共识载体，右栏随每轮实时刷新 |
| 🛡 | **强制限额** | 轮次 / 调用次数 / 单次超时 / 总时长由 Rust 侧强制执行 |
| 🔪 | **进程树管理** | 子进程挂在 Job Object 上，终止时回收整棵进程树 |
| 💾 | **SQLite 存档** | 群、消息、任务、尝试、恢复点全部落库；重启后按项核对、手动恢复，不自动调用模型 |
| 🔁 | **手动重试** | 失败项从同一轮同一位置继续，已消耗额度继续累计 |
| 🖥 | **原生客户端接管** | 可选：在 Codex / Claude Code / Antigravity / DeepSeek Harness 官方客户端里查看、接管、交还同一次任务 |
| 🔌 | **DeepSeek Harness 桌面派发** | 通过本机 Harness 插件提交并跟踪任务，支持审批、补充指令、停止与按回合交还 |
| 🔍 | **CLI 发现与账号提示** | 自动查找 npm / 桌面版 / 卸载登记表位置，只读探测登录状态，不代登录 |
| 🌐 | **浏览器演示** | 没装任何 CLI 也能在浏览器里看完整流程（前端内置演示引擎） |

---

## 工作方式

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant O as Rust 编排器
    participant W as 群工作目录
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
    Note over O: 每轮检查限额：轮次 / 调用 / 单次超时 / 总时长
```

**关键实现说明**：npm 安装的 CLI 在 Windows 上是 `.cmd` 包装脚本，因此统一经
`cmd.exe /D /S /C` 加 `raw_arg` 启动；**长 prompt 一律经 stdin 传入，不拼接命令行**，
避开转义与长度限制。

**并行批次**的工作方式：每次尝试使用独立目录（Git 项目走 `git worktree add --detach`，
普通文件夹复制副本）。全员结束后，编排器按 SHA-256 与 Git 状态判断是否能自动合入；
遇到同路径冲突、删除或主目录已有改动时**暂停汇总**，等你在「运行记录」里人工核对后
点「采用主目录现状并汇总」。

---

## 下载与安装

**[⬇ 下载 Windows x64 安装包（v0.1.1 预发布版，约 3.5 MB）](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.1/agent-group_0.1.1_x64-setup.exe)**

| 项 | 值 |
|---|---|
| 安装包 | `agent-group_0.1.1_x64-setup.exe`（3,475,050 字节） |
| SHA-256 | `6c49e1727b0f9d4dfaf0d1261e2fc36acc7fa31ffc2bee5635b909bddab15c7b` |
| 平台 | Windows 10 / 11 x64 |
| 签名 | 未签名（SmartScreen 会提示） |
| 依赖 | WebView2（Win11 自带；Win10 可能需安装） |

安装包只包含群聊应用本身，**不含任何人的模型账号**。使用安装包无需安装 Rust 或构建前端。

### 至少准备一个本机 CLI（并已登录）

- **Codex CLI** —— 安装后运行 `codex login`，选择 ChatGPT 登录。应用会检查 PATH、用户 npm 目录以及 Codex 桌面版的本地 bin 目录，并通过 `codex login status` 确认登录类型（不检查模型额度）。
- **DeepSeek Harness** —— 安装并在桌面端登录。若自动探测找不到 `dsh`，可在 Harness 菜单里启用「管理 dsh 命令」，或手动选择 `<Harness 安装目录>\resources\runtime\cli\bin\dsh.cmd`（**不是**桌面程序本身）。普通群聊走本机账号路由，无需 API Key，也无需桌面插件。
- **Claude Code / Antigravity** —— 已适配并能被探测；当前在 Windows x64 上实测最多的是 Codex 与 DeepSeek Harness。

> 「验证账号」会**由你主动触发**：在临时目录向 DeepSeek 账号路由发一条固定消息，**会消耗额度**，Harness 可能保留该测试会话。启动与自动检测都不会调用模型。

> 原生客户端接管是可选功能，需要另行[配置 Harness 插件](scripts/deepseek-desktop-smoke.md)。检测到配置标记并不代表插件在线。

---

## 第一次使用

1. **启动应用** —— 首次打开会展示各 CLI 的检测结果、路径与账号提示，可随时点「重新检测」。
2. **发起群聊** —— 左栏点「＋ 发起群聊」，选择成员，指定其中一位为 Leader，并选择一个工作目录。
   > 建议使用**纯 ASCII、不含空格**的路径。中文路径可以运行，但 `cmd.exe` 的代码页可能让子进程看到的路径变形。
3. **自动没找到 CLI？** 在弹窗里点「选路径」手动指定；应用会执行 `--version` 校验。
4. **发第一句话** —— 例如「把构建脚本改用 `scripts/tauri.cmd`，然后跑一遍检查」。Leader 会开始拆解与派活。
5. **看进度** —— 右栏任务板实时更新；底部运行记录展示每次调用、状态、耗时与重试入口。

**几个常用写法**

| 写法 | 含义 |
|---|---|
| `@Codex 请修改 …` | 点名派给某位成员 |
| `@并行` + 结构化任务清单 | 同时派给多名成员（需**关闭**原生接管，且 Leader 之外至少两名成员） |
| `@done` | Leader 宣布本轮收工 |

使用 Git 仓库并开启并行任务需要本机装有 Git，且仓库已有提交。

---

## 从源码构建

| 依赖 | 版本 | 说明 |
|---|---|---|
| Windows | 10 / 11 x64 | 依赖 Job Object 与 WebView2 |
| Node.js | ≥ 20 | 已在 `v26.5.0` 上验证 |
| Rust | ≥ 1.85 | `edition = "2024"` 的要求；已在 `1.100.1` 上验证 |
| Visual Studio C++ 构建工具 | 最新 | Windows 上编译 Rust 所需 |
| WebView2 Runtime | 任意 | Windows 11 自带；Windows 10 可能需单独安装 |
| Git | 任意 | 仅在并行任务使用 Git 仓库时需要 |

```powershell
git clone https://github.com/fngeeeeeeeee/agent-group.git
cd agent-group
npm install

# 开发模式（热更新）
.\scripts\tauri.cmd dev

# 仅生成可执行文件
.\scripts\tauri.cmd build -- --no-bundle
# 产物：src-tauri\target\release\agent-group.exe

# 生成 NSIS 安装包（首次会联网下载 NSIS 工具链）
.\scripts\tauri.cmd build -- --bundles nsis
# 产物：src-tauri\target\release\bundle\nsis\agent-group_0.1.1_x64-setup.exe
```

`scripts\tauri.cmd` 会沿用当前用户的 Rust 环境（`CARGO_HOME` 或 `%USERPROFILE%\.cargo\bin`），
不需要改全局 PATH 或环境变量。

---

## 工作目录与数据

**群的工作目录：**

```
<群工作目录>/
└── .group/
    ├── group-<群 ID 的 UTF-8 十六进制>/   每个群独立
    │   ├── chat.md                         群聊记录
    │   ├── 任务板.md                        目标 / 状态 / 待办 / 进行中 / 已完成 / 阻塞 / 决策
    │   ├── runs/                           每次 CLI 调用的原始输出
    │   └── deliveries/                     并行派活的普通目录副本
    └── legacy-owner                        旧版平铺文件的归属记录
```

> 旧版直接放在 `.group/` 下的 `chat.md` / `任务板.md` 会被按归属规则继续读取：单群沿用原路径；多个群共用旧目录时，旧文件保留供人工核对，各群使用独立目录。

Git 项目的并行工作树位于 `%USERPROFILE%\.codex\worktrees\<随机 ID>\<仓库名>`。
成员副本与工作树目前会保留，请留意磁盘空间并手动清理。

**应用数据目录：**

```
%APPDATA%\agent-group\
├── config.json                    旧版配置，首次读取时导入数据库
└── sessions\
    ├── agent-group.sqlite3         群、设置、消息、任务、执行尝试、原生会话、恢复点
    └── group-*.json               旧版会话存档，按群导入后保留
```

SQLite 随应用提供。升级后旧 JSON 留在原处，后续改动写入数据库；工作目录里的 Markdown 与运行日志继续保留。
**备份前先退出应用**，再复制整个配置目录与相关群工作目录。

---

## 配置与限额

默认值定义在 `src/types.ts` 的 `DEFAULT_LIMITS`，由 Rust 侧强制执行：

| 字段 | 默认值 | 含义 |
|---|---|---|
| `max_rounds` | 12 | 最大对话轮数 |
| `max_calls` | 40 | 最大 CLI 调用次数（全部成员共享） |
| `per_call_timeout_secs` | 600 | 单次调用超时（10 分钟） |
| `max_duration_secs` | 7200 | 单次会话总时长上限（2 小时） |

限额可在设置中调整；失败重试与重新派发沿用已消耗的额度。

---

## 项目结构

```
agent-group/
├── src/                       前端（React 19 + TypeScript）
│   ├── App.tsx                三栏布局、右键菜单、弹窗挂载
│   ├── useGroups.ts           多群状态机（核心）
│   ├── api.ts                 Tauri 命令封装；IS_TAURI 决定真实后端或演示模式
│   ├── demo.ts / mock.ts      浏览器演示引擎与模拟数据
│   ├── types.ts               Group / Config / ChatMessage / Limits 等类型
│   ├── panels/                13 个面板：群列表 / 对话 / 任务板 / 运行记录 / 设置 …
│   └── ui/                    Shell / ThemeRoot / ResizeHandle / contextMenu / clipboard
│
└── src-tauri/src/             后端（Rust）
    ├── orchestrator.rs        群聊主循环：调度、路由、限额、事件推送
    ├── orchestrator/
    │   ├── parallel.rs        并行批次与单项重试
    │   └── delivery.rs        工作树 / 目录隔离、冲突检查与自动合入
    ├── agent/                 四个适配器 + 发现与登录状态：claude / codex / agy / dsh
    │   └── discovery.rs / readiness.rs
    ├── native/                原生客户端接管（codex / claude / agy / dsh / bridge）
    ├── process.rs             子进程：Job Object、超时、整树终止、日志落盘
    ├── mention.rs             @目标解析与路由决策
    ├── prompt.rs              群规系统提示与每轮 prompt
    ├── workspace.rs           .group 目录、chat.md、任务板模板、runs 日志
    ├── board.rs               任务板解析（兼容中英文小节名与勾选框）
    ├── history.rs / history/  SQLite 存档、恢复点、旧版回读、重试存档
    ├── config.rs / storage.rs 配置与存储
    ├── schema.sql             SQLite 表结构
    └── commands.rs / lib.rs   前端命令与 Tauri 入口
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

# 测试
node --test scripts/*.test.mjs                 # Node 测试（DeepSeek 插件与桥接）
cd src-tauri
cargo check
cargo test                                     # Rust 测试
```

截至 2026-12-16：Rust **94 项常规测试**通过（另有 2 项依赖本机环境的测试默认跳过，其中 `installed_windows_clients` 单独运行通过），Node **17 项**通过；前端与 Windows release 构建通过。真实模型与桌面交互验收仍需人工完成。

> **改过任何 Rust 命令后必须重新执行 `build -- --no-bundle`**，否则运行的是旧 exe。
> release profile 启用了 `panic = "abort"`、`strip` 与 `lto`：编译较慢，任何 panic 会让进程以
> `0xC0000409` 直接退出。崩溃信息写入 `%LOCALAPPDATA%\com.agentgroup.app\startup-error.log`。

---

## 状态与路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| Phase 0 – 4 | 脚手架、四个 CLI 适配器、三栏工作台、编排器、会话恢复、失败重试 | 已完成 |
| 多群聊与布局 | 独立工作目录、可拖动栏宽、按发送者区分的聊天气泡 | 已完成 |
| 并行派活 | `@并行`、工作树 / 副本隔离、冲突审查、单项重试 | 已完成（原生接管模式仍为串行） |
| SQLite 存档 | 事务保存、重启按项核对、手动恢复并行批次 | 已完成 |
| 原生客户端接管 | 官方客户端查看 / 接管 / 交还同一任务 | 已接入；Codex、DeepSeek 有实测，Claude Code、Antigravity 待验收 |
| DeepSeek 桌面派发 | Harness 插件提交、审批提示、补充指令、停止、按回合交还 | 后台流程已通过；真实侧栏界面验收待做 |
| Windows 分发 | CLI 自动发现、账号提示、空群首页引导、NSIS 安装包 | 已完成；v0.1.1 预发布版已发布 |
| Phase 5 收尾 | 干净机器安装 / 升级 / 卸载验收、代码签名 | 待办 |
| 后续增强 | 独立任务面板、错误分类、文件差异预览、聊天搜索、日志清理 | 待办 |

---

## 已知限制

- **安装包未签名**，首次运行会被 SmartScreen 提示；兼容性验证集中在 Windows x64 的 Codex 与 DeepSeek Harness。
- **暂停只在两次调用之间生效**。正在跑的调用要等它结束，或直接终止。
- **原生客户端接管模式只支持串行派发**；并行模式需要关闭它。
- **并行副本与 Git 工作树不会自动清理**，长期使用请留意磁盘空间。
- **自动合入逐文件生效，不能整批撤销**；回退前请备份主目录与成员目录。
- **中文与空格路径有乱码风险**：`cmd.exe` 按控制台代码页解释参数，优先使用 ASCII 路径。
- **旧版 `.group/chat.md` 只能回读对话**，无法还原会话状态；任务板始终从文件实时读取。
- **`%APPDATA%` 被重定向到同步盘时**，`rename` 覆盖会返回 `EXDEV`，已回退为直接覆写并提示一次。
- **前端产物为单一 chunk**（尚未做代码分割），构建时会出现体积警告。
- **新增第五个 CLI 需同时修改 Rust 与前端**：`AgentKind` 是封闭枚举，在 `config.rs`、`agent/mod.rs`、`types.ts` 与图标配色中硬编码。

---

## 参与贡献

项目仍在快速迭代，欢迎通过 Issue 反馈问题或提出建议。

提交 Pull Request 前请确认：

1. `npm run build` 无错误；
2. `cargo test` 通过（或说明跳过的环境用例）；
3. 涉及 Rust 命令的改动已重新执行 `build -- --no-bundle` 并做过桌面验证；
4. 行为或流程有变化时，同步更新 [`交接.md`](./交接.md)。

---

## 许可证

本项目以 **GNU Affero General Public License v3.0** 授权，完整条款见 [LICENSE](./LICENSE)。

- 你可以自由使用、修改和分发本项目；
- 若你分发修改后的版本，或通过网络向他人提供服务，**你的修改也必须以 AGPL-3.0 开源**；
- 分发时须保留版权声明与许可证声明。

Copyright (C) 2026 fngeeeeeeeee
