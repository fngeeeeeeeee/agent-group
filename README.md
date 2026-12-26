<div align="center">

# agent-group

**多 Agent 协作工作台**

把本机已安装的 AI 命令行工具，编成一个真正会协作的团队。

[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-CE422B?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?logo=windows&logoColor=white)](#)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)

[![下载 Windows 安装包](https://img.shields.io/badge/Download-Windows%20x64%20installer-2ea44f?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/agent-group_0.1.3_x64-setup.exe)
[![Release](https://img.shields.io/badge/Release-v0.1.3%20preview-7c8cff?style=for-the-badge)](https://github.com/fngeeeeeeeee/agent-group/releases/tag/v0.1.3)

<sub>[English](./README.en.md) · 简体中文</sub>

</div>

> [!WARNING]
> `v0.1.3` 是**预发布版**。安装包**未签名**，Windows SmartScreen 会拦截一次（“更多信息 → 仍要运行”）。
> 升级前请备份 `%APPDATA%\agent-group` 与群工作目录。

![agent-group 工作台：左侧群聊、中间对话、右侧任务板、底部运行记录](docs/screenshots/workspace-dark.png)

---

## 目录

- [简介](#简介)
- [界面](#界面)
- [核心能力](#核心能力)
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

## 简介

**agent-group 是一个面向 Windows 的开源桌面应用，为已经安装并登录的 AI 命令行工具提供一层协作编排。**

开发者本机往往同时装了好几个 AI 编程代理，它们各自能干活，却彼此隔离：你看不到它们在做什么，也没法让它们分工。agent-group 给它们开一个群 ——

- **一个 Leader** 把目标拆成任务，派发给合适的成员；
- **成员** 在各自的回合里改文件、跑测试、回来汇报，用 `@提及` 交接；
- 发言、任务板、原始日志与产出全部落在同一个工作目录；
- 轮次、调用次数、单次超时和总时长，全部由 Rust 侧强制执行。

它不重新实现模型，也不接管账号。它只调用你本机已有的 Claude Code、Codex CLI、Antigravity 与 DeepSeek Harness，把「一次问答」变成「一场有分工、有记录、可恢复的协作」。

| 设计原则 | 体现 |
|---|---|
| **本地优先** | CLI、账号、工作区与数据库都在本机，应用本身不代理模型请求 |
| **过程可见** | 对话、任务板、每次调用的原始输出都可查、可回看 |
| **可中断、可恢复** | 暂停、终止、失败重试、SQLite 恢复点；重启不会自动调用模型 |
| **克制** | 只读检测登录状态，不代登录、不改配置、不替用户选模型 |

---

## 界面

| 浅色主题 | 发起群聊 |
|---|---|
| ![浅色主题工作台](docs/screenshots/workspace-light.png) | ![发起群聊对话框](docs/screenshots/create-group.png) |

- **三栏工作台**：群聊 / 对话 / 任务板，底部运行记录；栏宽、运行记录高度与主题会被记住。
- **任务板**按条目统计进度，底部可展开运行限额。
- **任务中心**可查看成员任务、耗时和各次调用日志。并行时可单独停止一项，等其他成员结束后再手动重试。日志可能含敏感信息。
- **运行记录**提供暂停、继续、终止与失败重试；并行批次可逐项核对；原生客户端接管、交还与冲突确认入口也在这里。点击历史调用卡片可定位对应消息。
- 窗口宽度低于 960px 时，点顶部按钮以浮层方式打开任务板。
- 点击群标题下方的路径可更换工作目录；点击头像组管理成员。
- 尊重系统的「减少动效」设置。

> 截图取自浏览器演示模式，与桌面端共用同一套渲染。

---

## 核心能力

| | 能力 | 说明 |
|---|---|---|
| 🗂 | **多群聊** | 每个群拥有独立工作目录、成员、会话与任务板 |
| 👑 | **Leader 与成员** | 一名 Leader 拆解并派活，其余按 `@提及` 接单；Leader 也可被 `@` 回 |
| ⚡ | **真实 CLI 调用** | 直接调用本机 `claude` / `codex` / `agy` / `dsh`，不模拟对话 |
| 🎯 | **`@` 路由** | 解析回复中的 `@目标` 决定下一位发言人，未命中时按回退策略选择 |
| 🧵 | **并行派活** | Leader 用 `@并行` 同时派给多名成员；单项失败可单独重试 |
| 🗃 | **隔离与合入** | Git 项目为每次尝试创建独立 worktree，普通目录复制副本；汇总前检查冲突，无冲突的新增与修改自动合入 |
| 📋 | **共享任务板** | 群目录下的 `任务板.md` 是共识载体，右栏随每轮实时刷新 |
| 🛡 | **强制限额** | 轮次 / 调用次数 / 单次超时 / 总时长由 Rust 侧强制执行 |
| 🔪 | **进程树管理** | 子进程挂在 Job Object 上，终止时回收整棵进程树 |
| 💾 | **SQLite 存档** | 群、设置、消息、任务、尝试、恢复点均已写入数据库；重启后按项核对、手动恢复 |
| 🔁 | **手动重试** | 失败项从同一轮的失败位置继续，已消耗额度继续累计 |
| 🖥 | **原生客户端接管** | 可选：在官方客户端中查看、接管、交还同一次任务；Codex 与 DeepSeek 已有实测 |
| 🔌 | **DeepSeek Harness 桌面派发** | 通过本机 Harness 插件提交并跟踪任务，支持审批提示、补充指令、停止与按回合交还 |
| 🔍 | **CLI 发现与账号提示** | 自动查找 npm / 桌面版 / 卸载登记表位置，只读探测登录状态 |
| 🌐 | **浏览器演示** | 未安装任何 CLI 也能在浏览器中查看完整流程 |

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

```mermaid
flowchart LR
    UI["React 工作台"] --> O["Rust 编排器"]
    O --> C1["Claude Code"]
    O --> C2["Codex CLI"]
    O --> C3["Antigravity"]
    O --> C4["DeepSeek Harness"]
    O --> W[".group 工作区<br/>chat.md · 任务板 · runs"]
    O --> DB[("SQLite 存档")]
```

**关键实现说明**：npm 安装的 CLI 在 Windows 上是 `.cmd` 包装脚本，因此统一经
`cmd.exe /D /S /C` 加 `raw_arg` 启动；**长 prompt 一律经 stdin 传入，不拼接命令行**，
避开转义与长度限制。

**异常退出后恢复**。重新打开群聊不会自动调用模型。首条任务或上一个成员的回复已存档、下一次调用尚未派发时，检查目标成员后点「继续派发」。已保存的并行计划可在任务中心逐项点「派发此任务」。已开始但结果不明的调用会标为「待核对」，请先查看原会话、文件和日志，避免重复执行。Leader 的 `@done` 已存档时直接恢复为已完成。存档缺失或目标不明确时，请按聊天记录核对后再继续。

**并行批次**：每次尝试使用独立目录（Git 项目走 `git worktree add --detach`，普通文件夹复制副本）。
全员结束后，编排器按 SHA-256 与 Git 状态判断能否自动合入；遇到同路径冲突、删除或主目录已有改动时
**暂停汇总**。在「任务中心」逐项选择文件，对比当前主目录和成员版本。默认保留主目录。确认采用成员版本后立即写入或删除，已有文件先备份到群目录下的 `review-backups/`。也可手动合并。冲突提示会列出涉及的成员。全部核对后点「按主目录现状汇总」，再次确认后才交给 Leader。

普通目录自动替换已有文件之前，程序会把原件按相对路径保存到群目录的 `review-backups/auto-<尝试编号>/`。备份失败或校验不一致时保留主目录原件，转入人工核对。可以在任务中心和运行记录找到备份位置。磁盘清理会保留这些备份，长期使用会额外占用空间。Git 工作树的自动合入仍使用版本和工作区检查。

---

## 下载与安装

**源码预览**　[v0.1.4 待发布变更](./docs/v0.1.4.md) 包括 DeepSeek 登录识别、异常退出后的手动恢复、并行冲突处理和日志管理。下方安装包仍为 v0.1.3。

[v0.1.3 更新说明](./docs/v0.1.3.md) · 新增成员角色、群聊模板、聊天搜索、任务上下文摘录和脱敏诊断报告。

**[⬇ 下载 Windows x64 安装包（v0.1.3 预发布版，约 3.5 MB）](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/agent-group_0.1.3_x64-setup.exe)**

| 项 | 值 |
|---|---|
| 安装包 | `agent-group_0.1.3_x64-setup.exe` |
| SHA-256 | [SHA256SUMS.txt](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/SHA256SUMS.txt) |
| 平台 | Windows 10 / 11 x64 |
| 签名 | 未签名（SmartScreen 会提示） |
| 运行时 | WebView2（Windows 11 自带；Windows 10 可能需安装） |

安装包只包含群聊应用本身，**不含任何人的模型账号**。使用安装包无需安装 Rust 或构建前端。
旧版 `v0.1.2` 仍可下载。回退前请备份应用数据，旧版保存配置时可能丢失角色和模板。

### 至少准备一个本机 CLI（并已登录）

- **Codex CLI** —— 安装后运行 `codex login`，选择 ChatGPT。应用会检查 PATH、用户 npm 目录以及 Codex 桌面版的本地 bin 目录，并通过 `codex login status` 确认登录类型（不检查模型额度）。
- **DeepSeek Harness** —— 安装并在桌面端登录。若自动探测找不到 `dsh`，可在 Harness 菜单里启用「管理 dsh 命令」，或手动选择 `<Harness 安装目录>\resources\runtime\cli\bin\dsh.cmd`。普通群聊走本机账号路由，无需 API Key，也无需桌面插件。
- **Claude Code / Antigravity** —— 已适配并能被探测；当前在 Windows x64 上实测最多的是 Codex 与 DeepSeek Harness。

在 Windows 下，若常规位置未找到 CLI，点「重新检测」也会检查系统和用户保存的 PATH、自定义 npm 前缀、pnpm、WinGet 和部分用户工具目录。安装在自定义位置的桌面应用会根据注册表记录查找内置 CLI。

启动和「重新检测」都会依次验证去重后的候选路径。常规位置均不可用时，应用尝试通过 Windows PowerShell 查询正在运行的客户端、Microsoft Store 安装记录、桌面和开始菜单快捷方式。只读取安装位置，不执行快捷方式。找到的内置 CLI 需要通过 `--version` 检查。若 PowerShell 被禁用，可手动选路径。自动路径只在本次运行中保留，不覆盖成员手动设置。通过版本检查不代表账号或模型可用。

发起群聊或管理成员时点「选路径」，可直接选择安装目录中的 `Codex.exe` 或 `DeepSeek Harness.exe`。应用会查找同一安装目录下的内置 CLI，版本检查通过后保存 CLI 路径。若找不到，请直接选择对应的 CLI 文件。

当前源码版启动时自动检查本机 DeepSeek Harness 登录状态，不发送模型请求。「已识别本地登录」表示可以直接发消息，额度和模型权限仍需实际调用确认。若桌面端已登录但这里显示「未登录」，请在成员设置中选择已登录的 DeepSeek Harness.exe，核对 Windows 用户和 DSH_HOME 是否一致，再点「重新检测」。旧版或检测超时时可能无法确认登录状态，仍可直接发消息。

「连接诊断」位于空群首页、发起群聊和成员管理。每个工具可单独复制脱敏报告，报告只含工具名、路径来源、检查步骤、状态和原因分类。「检测能力」不发送模型请求。只有主动点击「验证账号和模型」并收到预期回复才显示「已验证」，会消耗额度。重新检测或切换路径后需重新验证。

> 「验证账号」会**由你主动触发**：在临时目录向 DeepSeek 账号路由发送一条固定消息，**会消耗额度**，Harness 可能保留该测试会话。启动与自动检测都不会调用模型。

> 原生客户端接管是可选功能，需要另行[配置 Harness 插件](scripts/deepseek-desktop-smoke.md)。检测到配置标记并不代表插件在线。

---

## 第一次使用

1. **启动应用** —— 首次打开会展示各 CLI 的检测结果、路径与账号提示，可随时点「重新检测」。
2. **发起群聊** —— 左栏点「＋ 发起群聊」，选择成员，指定其中一位为 Leader，并选择一个工作目录。
   > 建议使用**纯 ASCII、不含空格**的路径。中文路径可以运行，但 `cmd.exe` 的代码页可能让子进程看到的路径变形。
3. **自动没找到 CLI？** 在弹窗里点「选路径」手动指定；应用会执行 `--version` 校验。
4. **发第一句话** —— 例如「把构建脚本改用 `scripts/tauri.cmd`，然后跑一遍检查」。Leader 会开始拆解与派活。
5. **看进度** —— 右栏任务板实时更新；底部运行记录展示每次调用、状态、耗时与重试入口。

### 同时运行三个 DeepSeek

1. 创建群聊，选择 Codex 和 DeepSeek，让 Codex 担任 Leader。点两次「增加一个 DeepSeek」，得到 DeepSeek-1、DeepSeek-2、DeepSeek-3。已有群点标题旁的头像也可增加实例、改名或更换 Leader。每群最多 4 人。
2. 在成员管理中点「检测能力」检查 CLI、账号提示及原生支持。「验证账号和模型」才会发送一条测试消息并消耗额度。测试只验证当前 CLI 模型，不代表原生接管和多路并发一定可用。
3. 给 Leader 发送「请用 @并行 分配三个独立任务，DeepSeek-1 检查前端、DeepSeek-2 检查后端、DeepSeek-3 检查测试，全部返回后汇总」。也可在首行用 `@DeepSeek-2` 直接点名。同一账号共享限额，服务可能排队或限流。
4. 在「任务中心」按实例查看进度、停止和手动重试。需要原生接管时，事先在设置中开启并[配置 Harness 插件](scripts/deepseek-desktop-smoke.md)。接管后在原客户端处理审批或补充指令，完成后点「交还此任务」。在归档批次中恢复时保持原来的接管设置。

### 导出任务诊断报告

在「任务中心」选任务，点「诊断报告」，再按调用次数选择要核对的一次。重试成功后仍可查看之前的失败。核对预览后点「复制脱敏报告」或「另存为 TXT」。请选择新文件名，已有文件不会被覆盖。运行中状态可能变化，保存前如有提示请刷新报告。

报告仅包含程序版本、调用序号、状态、固定的诊断建议和日志行数统计。应用在本机分析错误详情与日志末尾最多 64 KiB，日志缺失时只用存档。分类仅供排查，不会自动重试或上传。请分享预览文字或导出的 TXT，原始日志和任务中心截图仍可能含敏感信息。

### 任务上下文

首轮只发送一份用户任务。后续普通转交和 Leader 汇总保留完整目标和当前来信，按需查阅群聊文件。应用在本地从本次任务最近 12 条成功回复中选取最多 4 条摘录，单条正文最多 220 字。任务板目标匹配时，另附阻塞、进行中、待办、完成各最多 2 条，每条最多 100 字。长条目保留首尾，中间用「…」标记。限制仅针对背景摘录。

并行成员仍只接收各自分工、角色和共同目标。摘录不增加模型调用，不删改原记录。若任务依赖上一轮的细节，可直接要求成员查阅群聊记录或任务板。实际额度消耗取决于模型和工具调用。

### 搜索当前群聊

点击标题栏的放大镜或按 `Ctrl+F`，输入消息正文里的文字，也可以只选发送者。搜索不区分英文大小写，代码和文件路径按字面匹配。结果从新到旧排列，每次显示 50 条。点击某条结果可定位并高亮原消息，按 Enter 跳转到最新匹配项，Esc 关闭搜索。

改名后可按现在的成员名查找带实例编号的旧消息。没有实例编号的历史消息按原署名单列。搜索只读取本群已加载的聊天记录，不调用模型，切群会清空筛选。

### 角色和群聊模板

- 在「发起群聊」中选「软件开发团队」，展开成员可查看分工。Codex 负责派活和汇总，三个 DeepSeek 分别负责前端、后端、代码审查。需要本机两种 CLI 都可用。
- 点群标题旁的成员入口，选择「设置角色」或「编辑角色」，填写职责和个人提示词，点「保存角色」。Leader 收到成员职责，个人提示词只附加到该成员的请求。内容保存在本机并会发送给对应模型，请勿填写密钥。角色不改变权限。手动重试沿用原任务的角色快照。
- 在成员面板底部输入名称并保存模板。新建群聊时可直接选用。模板保留成员类型、名称、分工和具体 Leader。每个新群生成独立编号，重新选择工作目录，按本机环境检测 CLI。覆盖或删除模板不会改动已有群。

**几个常用写法**

| 写法 | 含义 |
|---|---|
| `@Codex 请修改 …` | 点名派给某位成员 |
| `@并行` + 结构化任务清单 | 同时派给多名成员（Leader 之外至少两名成员，原生并行支持 Codex 和 DeepSeek） |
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
# 产物：src-tauri\target\release\bundle\nsis\agent-group_0.1.4_x64-setup.exe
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

> 旧版直接放在 `.group/` 下的 `chat.md` / `任务板.md` 会按归属规则继续读取：单群沿用原路径；多个群共用旧目录时，旧文件保留供人工核对，各群使用独立目录。

Git 项目的并行工作树位于 `%USERPROFILE%\.codex\worktrees\<随机 ID>\<仓库名>`。
任务结束后，可在「任务中心 → 磁盘清理」查看本群日志、差异缓存、副本和工作树的大小，勾选并确认后永久删除。请先保存未合入的文件。清理会影响历史日志和差异预览，冲突备份会保留。

- 「文件类别」展示各类数量和大小，可按最后修改时间筛选 7、30、90 天前的项目。文件夹以其自身及子项的最新修改时间为准。受保护的原件备份单独统计。
- 「仅勾选旧日志和缓存」会替换当前勾选，只选当前筛选结果中至少 30 天前的成功调用日志和已核对且无冲突的差异缓存。失败日志、副本和工作树仍须逐项勾选。切换筛选会清空选择。不会定时删除。
- 新的 CLI 日志、Codex 和 DeepSeek 原生运行日志以及 Codex 服务日志，每个文件上限 4 MiB。超限时省略中间部分，保留开头和最近输出，不截断交给应用解析的回复。旧文件不改写。只有能对应到调用且带应用标记的服务日志才会列入清单。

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

限额可在任务板底部展开调整；失败重试与重新派发沿用已消耗的额度。

---

## 项目结构

```
agent-group/
├── src/                       前端（React 19 + TypeScript）
│   ├── App.tsx                三栏布局、右键菜单、弹窗挂载
│   ├── useGroups.ts / hooks/  群状态、消息、成员、检测、持久化与任务控制
│   ├── api.ts                 Tauri 命令封装；IS_TAURI 决定真实后端或演示模式
│   ├── demo.ts / mock.ts      浏览器演示引擎与模拟数据
│   ├── types.ts               Group / Config / ChatMessage / Limits 等类型
│   ├── panels/                13 个面板：群列表 / 对话 / 任务板 / 运行记录 / 设置 …
│   ├── styles/                主题与界面样式（app.css · preview.css）
│   └── ui/                    Shell / ThemeRoot / ResizeHandle / Avatar / contextMenu / clipboard
│
├── docs/screenshots/          README 截图
│
└── src-tauri/src/             后端（Rust）
    ├── orchestrator.rs        群聊入口、请求类型、配置校验
    ├── orchestrator/
    │   ├── executor.rs        串行调度、调用限额与恢复点
    │   ├── router.rs / session.rs / retry.rs / events.rs
    │   ├── parallel.rs / parallel/  并行计划、成员执行、单项重试与汇总
    │   └── delivery.rs        工作树 / 目录隔离、冲突检查与自动合入
    ├── agent/                 四个适配器 + 发现与登录状态：claude / codex / agy / dsh
    │   ├── connection.rs      路径、登录检测与手动验证入口
    │   └── runtime.rs         串行与并行共用的 CLI 和原生调用
    ├── native/                原生客户端接管（codex / claude / agy / dsh / bridge）
    ├── process.rs / process/  命令、终端、进程树、超时与环境检测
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

v0.1.4 候选版通过 Windows 前端构建、146 项 Rust 测试和 40 项 Node 测试。另有 3 项依赖本机环境的 Rust 测试默认跳过。真实账号和桌面接管仍需单独验收。

可手动运行 [Windows installer smoke](https://github.com/fngeeeeeeeee/agent-group/actions/workflows/install-smoke.yml)，输入成功的 main 分支 Windows CI 运行编号，使用未过期的 v0.1.4 构建产物。测试在临时主机上执行静默安装和卸载，使用模拟 CLI。[验收记录](https://github.com/fngeeeeeeeee/agent-group/actions/runs/51890914975)

### Windows 自动构建

每次推送和拉取请求都会运行前端构建、Node 和 Rust 测试。推送到 `main` 或手动运行 [Windows CI](https://github.com/fngeeeeeeeee/agent-group/actions/workflows/windows.yml) 时，检查通过后还会打包 Windows x64 版本。

打开对应提交的成功运行记录，在 **Artifacts** 下载 `agent-group-windows-x64-<提交哈希>`。压缩包保留 14 天，含独立 EXE、NSIS 安装包和 `SHA256SUMS.txt`。解压后可用 PowerShell 的 `Get-FileHash *.exe` 对照校验。构建未签名。

### 发布 Windows 预览版

1. 在同一提交中同步 `package.json`、`package-lock.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 和 `src-tauri/Cargo.lock` 的应用版本。每次 CI 都会检查这些版本。等待 main 构建通过。
2. 仅在确定要公开发布时，给验收过的提交创建新标签并推送。标签为小写 `v` 加三段数字，须与应用版本完全相同，例如 `v0.1.3`。不要移动现有标签。
3. 打开 [Releases](https://github.com/fngeeeeeeeee/agent-group/releases) 核对预发布版的 EXE、安装包和校验文件。只有新标签推送才会触发预发布，普通分支、PR 和手动构建都不会发布。发布失败时先检查同名草稿和现有版本，避免重复上传。

> **改过任何 Rust 命令后必须重新执行 `build -- --no-bundle`**，否则运行的是旧 exe。
> release profile 启用了 `panic = "abort"`、`strip` 与 `lto`：编译较慢，任何 panic 会让进程以
> `0xC0000409` 直接退出。崩溃信息写入 `%LOCALAPPDATA%\com.agentgroup.app\startup-error.log`。

---

## 状态与路线图

| 阶段 | 内容 | 状态 |
|---|---|---|
| Phase 0 – 4 | 脚手架、四个 CLI 适配器、三栏工作台、编排器、会话恢复、失败重试 | 已完成 |
| 多群聊与布局 | 独立工作目录、可拖动栏宽、按发送者区分的聊天气泡 | 已完成 |
| 并行派活 | `@并行`、工作树 / 副本隔离、冲突审查、单项重试 | 已实现，原生并行待真实账号验收 |
| SQLite 存档 | 事务保存、重启按项核对、手动恢复并行批次 | 已完成 |
| 原生客户端接管 | 官方客户端查看 / 接管 / 交还同一任务 | 已接入；Codex、DeepSeek 有实测，Claude Code、Antigravity 待验收 |
| DeepSeek 桌面派发 | Harness 插件提交、审批提示、补充指令、停止、按回合交还 | 后台流程已通过；真实侧栏界面验收待做 |
| 界面重制 | 深浅主题、玻璃面板、头像、气泡、运行状态动效 | 已完成，随 v0.1.1 发布 |
| Windows 分发 | CLI 自动发现、账号提示、空群首页引导、NSIS 安装包 | 已完成；v0.1.3 预发布版已发布 |
| Phase 5 收尾 | 安装、升级、卸载及代码签名 | 托管机静默安装验收通过，用户机交互验收和签名待办 |
| 聊天检索 | 按正文和发送者筛选、跳转原文 | v0.1.3 |
| 任务中心 | 失败诊断、差异预览、日志限长与磁盘清理 | 已实现 |

---

## 已知限制

- **安装包未签名**，首次运行可能触发 SmartScreen。已在 Windows Server 2025 上验收静默安装、升级和卸载，尚未验收 Windows 10/11 交互安装。
- 兼容性验证集中在 Windows x64 的 Codex 与 DeepSeek Harness。
- **暂停只在两次调用之间生效**。正在跑的调用要等它结束，或直接终止。
- **原生并行仅支持 Codex 和 DeepSeek**。短暂断线时尝试重连原会话。若原服务已退出或回合无法核对，请先检查原任务，再决定是否重试。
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
