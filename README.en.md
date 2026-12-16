<div align="center">

# agent-group

**Orchestrate the AI CLIs installed on your machine into a single collaborative group chat.**

One agent acts as the **Leader** and delegates work; the others participate as **members**.
Every hand-off is expressed as an `@mention`.

[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-CE422B?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D4?logo=windows&logoColor=white)](#)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)

<sub>English · [简体中文](./README.md)</sub>

</div>

---

## Table of Contents

- [Overview](#overview)
- [Interface](#interface)
- [Features](#features)
- [How It Works](#how-it-works)
- [Requirements](#requirements)
- [Installation](#installation)
- [Usage](#usage)
- [Runtime Files](#runtime-files)
- [Configuration and Limits](#configuration-and-limits)
- [Project Structure](#project-structure)
- [Development and Testing](#development-and-testing)
- [Roadmap](#roadmap)
- [Known Limitations](#known-limitations)
- [Contributing](#contributing)
- [License](#license)

---

## Overview

Developers commonly have several AI command-line tools installed side by side —
Claude Code, Codex CLI, Antigravity, and DeepSeek Harness. Each of them is individually
capable, but none of them is aware of the others.

`agent-group` gives them a shared conversation space:

- You post a task to the group.
- One agent acts as the **Leader**, breaking the task down and delegating sub-tasks.
- The remaining agents act as **members** and take over whenever they are `@mentioned`.
- Every turn opens with `@target`, which the orchestrator uses to decide who speaks next.
- The entire conversation and its artifacts are recorded in `.group/chat.md` and
  `.group/任务板.md` inside the group's working directory.

**What this project is not**: it is not another LLM client, not an API gateway,
and it will not log you in, store your keys, or choose models for you. It only organises
command-line tools that are already installed and authenticated.

---

## Interface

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

## Features

| Feature | Description |
|---|---|
| Multiple group chats | Switch groups from the left panel. Each group has its own working directory, members, and task board |
| Leader and members | One Agent delegates work; the others take over when `@mentioned`. The Leader can be mentioned back |
| Real CLI invocation | Invokes the local `claude` / `codex` / `agy` / `dsh` binaries directly — no simulated conversation |
| Mention routing | Parses `@target` from each reply to select the next speaker, with a fallback when no one is mentioned |
| Shared task board | `.group/任务板.md` serves as the group's shared state; the right panel refreshes after every turn |
| Enforced limits | Rounds, call count, per-call timeout, and total duration are all enforced in Rust; the UI only displays them |
| Process tree termination | Child processes are attached to a Job Object, so terminating the session reaps the entire tree |
| Session recovery | After a restart, the conversation, task board, Leader marker, and interrupted state are all preserved |
| Retry on failure | A failed call can be retried from the same position within the turn, with consumed quota still counted |
| Browser demo mode | Runs entirely in the browser with a built-in demo engine when no CLI is installed |

---

## How It Works

```mermaid
sequenceDiagram
    autonumber
    participant U as User
    participant O as Rust orchestrator
    participant W as .group/ directory
    participant L as Leader CLI
    participant M as Member CLI

    U->>O: Submit a task
    O->>W: Initialise chat.md / task board
    O->>L: Call 1 (prompt delivered via stdin)
    L-->>O: Reply containing @member
    O->>W: Append reply, write raw log to runs/
    O->>O: mention::route parses @target
    O->>M: Call 2
    M-->>O: Reply containing @Leader or @done
    O->>W: Append reply
    O-->>U: Stream events via agent-group:event
    Note over O: Limits checked every round: rounds / calls / timeout / duration
```

**Implementation note**: CLIs installed through npm are `.cmd` shims on Windows, so they are
always launched through `cmd.exe /D /S /C` with `raw_arg`. **Long prompts are passed via
stdin and never interpolated into the command line**, avoiding escaping bugs and length limits.

---

## Requirements

| Dependency | Version | Notes |
|---|---|---|
| Windows | 10 / 11 | Requires Job Objects and WebView2 |
| Node.js | ≥ 20 | Verified on `v26.5.0` |
| Rust | ≥ 1.85 | Minimum for `edition = "2024"`; verified on `1.100.1` |
| WebView2 Runtime | Any | Bundled with Windows 11; may need a separate install on Windows 10 |
| AI CLI | — | At least one, **already authenticated** |

The Windows installer ships only the group chat app. Node.js and Rust are build dependencies.
Install [Codex CLI](https://github.com/openai/codex) and sign in with ChatGPT, or sign in to
[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness). The first-run screen checks
CLI versions and Codex login status. If detection fails, select `codex.exe`, `codex.cmd` or
`resources/runtime/cli/bin/dsh.cmd` manually. DeepSeek account verification sends one test
message only when requested and consumes quota. Desktop integration is optional.

---

## Installation

```powershell
git clone https://github.com/fngeeeeeeeee/agent-group.git
cd agent-group
npm install

# Development mode (hot reload)
.\scripts\tauri.cmd dev

# Build the executable only, without an installer
.\scripts\tauri.cmd build -- --no-bundle
# Output: src-tauri\target\release\agent-group.exe
```

Run `.\scripts\tauri.cmd build -- --bundles nsis` to generate the installer in
`src-tauri/target/release/bundle/nsis`. The wrapper respects the current Rust environment.

---

## Usage

1. Launch the application and click **＋ 发起群聊** (New group) in the left panel.
2. Select the agents to include and designate one of them as the Leader.
3. Choose the working directory for the group. All artifacts, logs, and the task board will be
   written under `.group/` in that directory.
   > Prefer an **ASCII path without spaces**. Non-ASCII paths work, but the `cmd.exe` code page
   > can mangle the paths seen by child processes.
4. If a CLI is not detected automatically, click **选路径** (Choose path) to point at it manually.
   The application runs `--version` to validate the selection.
5. Submit a task in the composer; the Leader begins delegating immediately.

---

## Runtime Files

**Group working directory:**

```
<group working directory>/
└── .group/
    ├── chat.md          Conversation log, appended every turn
    ├── 任务板.md         Task board: goal / todo / doing / done / blocked / decisions
    └── runs/            Raw output of every CLI invocation
        └── 20261210-203413509-1-DeepSeek.log
```

**Application configuration:**

```
%APPDATA%\agent-group\
├── config.json                    Legacy settings, imported on first read
└── sessions\
    ├── agent-group.sqlite3        Groups, settings, messages, tasks, attempts and checkpoints
    └── group-*.json               Legacy sessions, imported per group and retained
```

The app bundles SQLite. After migration, new changes go to the database. Workspace Markdown and run logs stay in place. Quit the app before backing up the entire profile directory and relevant workspaces.

After a restart, check the run log for unfinished parallel work. Completed answers are preserved. Verify uncertain attempts against the workspace and logs before manually rerunning a task. If all members finished, resume the Leader summary directly. Restarting never triggers a model call.

---

## Configuration and Limits

The defaults are defined by `DEFAULT_LIMITS` in `src/types.ts` and enforced on the Rust side:

| Field | Default | Meaning |
|---|---|---|
| `max_rounds` | 12 | Maximum number of conversation rounds |
| `max_calls` | 40 | Maximum CLI invocations, shared across all members |
| `per_call_timeout_secs` | 600 | Per-call timeout (10 minutes) |
| `max_duration_secs` | 7200 | Maximum session duration (2 hours) |

---

## Project Structure

```
agent-group/
├── src/                       Frontend (React 19 + TypeScript)
│   ├── App.tsx                Three-column layout, context menu, dialog mounting
│   ├── useGroups.ts           Multi-group state machine (core)
│   ├── api.ts                 Tauri call wrapper; IS_TAURI selects backend or demo mode
│   ├── demo.ts / mock.ts      Browser demo engine and fixtures
│   ├── types.ts               Group / Config / ChatMessage / Limits types
│   ├── panels/                13 UI panels
│   └── ui/                    Shell / ThemeRoot / icons / contextMenu / clipboard
│
└── src-tauri/                 Backend (Rust)
    └── src/
        ├── lib.rs             Builder, panic hook, exit on window close
        ├── config.rs          Group config I/O and legacy config migration
        ├── process.rs         Child processes: Job Object, timeout, tree kill, log files
        ├── agent/             Four CLI adapters: claude / codex / agy / dsh
        ├── mention.rs         @target parsing and routing decisions
        ├── prompt.rs          Group system prompt and per-turn prompts
        ├── workspace.rs       .group/ layout, chat.md, task board template, run logs
        ├── history.rs         Session archives, legacy replay, interruption, retry state
        ├── board.rs           Task board parser (bilingual sections, lists, checkboxes)
        ├── orchestrator.rs    Main loop: delegate → route → enforce limits → emit events
        └── commands.rs        13 commands exposed to the frontend
```

---

## Development and Testing

```powershell
# Frontend
npm run dev          # Vite dev server (browser demo mode)
npm run build        # tsc + vite build

# Desktop
.\scripts\tauri.cmd dev                        # Development mode
.\scripts\tauri.cmd build -- --no-bundle       # Executable only

# Rust
cd src-tauri
cargo check
cargo test           # 65 unit tests
```

> **Rebuild with `build -- --no-bundle` after changing any Rust command**, otherwise you will run
> a stale executable. The release profile enables `panic = "abort"`, `strip`, and `lto`: builds
> are slow, and any panic aborts the process with `0xC0000409`. Crash details are written to
> `%LOCALAPPDATA%\com.agentgroup.app\startup-error.log`.

---

## Roadmap

| Phase | Scope | Status |
|---|---|---|
| Phase 0 / 1 | Tauri scaffold, four CLI adapters, process runner, config I/O | Done |
| Phase 2 | Three-column workspace, session state machine, browser demo engine | Done |
| Phase 2.5 | Astryx component library, frontend rendering layer rewrite | Done |
| Multi-group | Group switching, per-group workspaces, config migration | Done |
| Phase 3 | Rust orchestrator, event streaming, live task board | Done |
| Phase 3.5 | Manual CLI path selection | Done (adapter registry pending a fifth CLI) |
| Phase 4 | Session recovery, retry on failure | Done |
| Layout and bubbles | Resizable columns, per-sender chat bubbles | Design settled, not implemented |
| Native client takeover | Inspect and take over the same task in vendor clients | Design settled, implementation paused |
| Phase 5 | NSIS packaging and first-run onboarding | Pending clean-machine validation |

---

## Known Limitations

- **Pause only takes effect between calls.** The in-flight call must finish or be terminated.
- Compatibility testing focuses on Codex and DeepSeek Harness on Windows x64.
- **Redirected `%APPDATA%`**: if the directory lives on a synced drive, `rename` returns `EXDEV`;
  the app falls back to a direct overwrite and reports the failure once.
- **Legacy `.group/chat.md` only replays messages**, not session state. The task board is unaffected
  as it is always read from disk.
- **Non-ASCII and spaced paths are risky.** `cmd.exe` interprets arguments using the console code
  page, which can mangle paths passed to child processes. ASCII paths are recommended.
- **The composer keeps the native context menu** (intentional, to keep cut and paste reliable).
- **The frontend ships as a single chunk** (~910 kB, ~290 kB gzipped) with no code splitting yet;
  the build prints a chunk-size warning.
- **Adding a fifth CLI requires touching both Rust and the frontend**: `AgentKind` is a closed enum,
  hard-coded in `config.rs`, `agent/mod.rs`, `types.ts`, plus icons and colours.

---

## Contributing

The project is under active development. Issues and suggestions are welcome.

Before opening a pull request, please make sure that:

1. `cargo test` passes in full;
2. `npm run build` completes without errors;
3. Changes touching Rust commands have been rebuilt with `build -- --no-bundle` and verified
   on the desktop.

---

## License

This project is licensed under the **GNU Affero General Public License v3.0**.
See [LICENSE](./LICENSE) for the full text.

In short:

- You are free to use, modify, and distribute this project;
- If you distribute a modified version, or make it available to others over a network,
  **your modifications must also be released under AGPL-3.0**;
- Copyright and license notices must be retained.

Copyright (C) 2026 fngeeeeeeeee
