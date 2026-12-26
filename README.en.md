<div align="center">

# agent-group

**A multi-agent collaboration workspace**

Turn the AI command-line tools installed on your machine into a team that actually works together.

[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-CE422B?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![TypeScript](https://img.shields.io/badge/TypeScript-6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?logo=windows&logoColor=white)](#)
[![License: AGPL v3](https://img.shields.io/badge/License-AGPL_v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)

[![Download Windows installer](https://img.shields.io/badge/Download-Windows%20x64%20installer-2ea44f?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/agent-group_0.1.3_x64-setup.exe)
[![Release](https://img.shields.io/badge/Release-v0.1.3%20preview-7c8cff?style=for-the-badge)](https://github.com/fngeeeeeeeee/agent-group/releases/tag/v0.1.3)

<sub>English · [简体中文](./README.md)</sub>

</div>

> [!WARNING]
> `v0.1.3` is a **pre-release**. The installer is **unsigned**, so Windows SmartScreen will
> block it once (“More info → Run anyway”). Back up `%APPDATA%\agent-group` and your group
> working directories before upgrading.

![agent-group workspace: groups on the left, conversation in the middle, task board on the right, run log at the bottom](docs/screenshots/workspace-dark.png)

---

## Table of Contents

- [Overview](#overview)
- [Interface](#interface)
- [Capabilities](#capabilities)
- [How it works](#how-it-works)
- [Download and install](#download-and-install)
- [First run](#first-run)
- [Build from source](#build-from-source)
- [Working directory and data](#working-directory-and-data)
- [Configuration and limits](#configuration-and-limits)
- [Project structure](#project-structure)
- [Development and testing](#development-and-testing)
- [Status and roadmap](#status-and-roadmap)
- [Known limitations](#known-limitations)
- [Contributing](#contributing)
- [License](#license)

---

## Overview

**agent-group is an open-source Windows desktop app that adds a collaboration layer on top of the AI command-line tools you already have installed and signed in.**

Developers usually keep several AI coding agents side by side. Each one is capable on its own,
yet they are isolated: you cannot see what the others are doing, and you cannot make them
divide the work. agent-group gives them a room:

- a **Leader** breaks the goal into tasks and delegates them to suitable members;
- **members** edit files and run tests in their own turns, then report back with `@mentions`;
- the conversation, task board, raw logs and artifacts all live in one working directory;
- rounds, call count, per-call timeout and total duration are enforced in Rust.

It does not reimplement a model or take over your accounts. It simply drives the Claude Code,
Codex CLI, Antigravity and DeepSeek Harness binaries already on your machine, turning a
single question-answer into a collaboration with division of labour, a full record and
recovery.

| Principle | How it shows |
|---|---|
| **Local first** | CLIs, accounts, workspaces and the database stay on your machine; the app does not proxy model requests |
| **Visible process** | Conversation, task board and the raw output of every call are inspectable and replayable |
| **Interruptible, recoverable** | Pause, stop, retry, SQLite resume points; a restart never calls a model automatically |
| **Restrained** | Read-only login detection — it never logs you in, edits configs or picks models |

---

## Interface

| Light theme | Start a group |
|---|---|
| ![Light theme workspace](docs/screenshots/workspace-light.png) | ![Start-a-group dialog](docs/screenshots/create-group.png) |

- **Three-column workspace**: groups / conversation / task board, with a run log at the bottom.
  Column widths, run-log height and theme are remembered.
- **Task board** tracks progress by task item; run limits can be expanded at the bottom.
- **Task Center** shows assignments, elapsed time and logs by attempt. Stop one parallel task and retry it manually after the others finish. Logs may contain sensitive data.
- **Run log** offers pause, resume, stop and retry; parallel batches can be reviewed item by
  item; native client takeover, hand-back and conflict confirmation live here too. Clicking a
  past call scrolls to its message.
- Below a window width of 960 px, the top button opens the task board as an overlay.
- Click the path under the group title to change the working directory; click the avatar
  group to manage members.
- Respects the system “reduce motion” setting.

> Screenshots come from the browser demo mode, which shares the rendering with the desktop app.

---

## Capabilities

| | Capability | Description |
|---|---|---|
| 🗂 | **Multiple groups** | Each group has its own working directory, members, session and task board |
| 👑 | **Leader and members** | One Leader breaks down and delegates; the rest take work by `@mention`. The Leader can be mentioned back |
| ⚡ | **Real CLI calls** | Invokes local `claude` / `codex` / `agy` / `dsh` binaries — no simulated conversation |
| 🎯 | **Mention routing** | Parses `@target` from each reply to pick the next speaker, with a fallback |
| 🧵 | **Parallel dispatch** | The Leader can use `@并行` to assign several members at once; a failed item can be retried alone |
| 🗃 | **Isolation and merge** | Git projects get a detached worktree per attempt, other folders get a copy. Conflicts are reviewed before summarising; non-conflicting additions and edits merge automatically |
| 📋 | **Shared task board** | `任务板.md` in the group directory is the shared state; the right panel refreshes after every round |
| 🛡 | **Enforced limits** | Rounds, calls, per-call timeout and total duration are enforced in Rust |
| 🔪 | **Process trees** | Child processes are attached to a Job Object; stopping reaps the entire tree |
| 💾 | **SQLite persistence** | Groups, settings, messages, tasks, attempts and resume points are stored transactionally; after a restart you review items and resume manually |
| 🔁 | **Manual retry** | A failed call resumes from the same position in the same round, with consumed quota still counted |
| 🖥 | **Native client takeover** | Optional: inspect, take over and hand back the same task in vendor clients; tested with Codex and DeepSeek |
| 🔌 | **DeepSeek Harness desktop dispatch** | Submits and tracks tasks through a local Harness plugin, with approval hints, extra instructions, stop and per-turn hand-back |
| 🔍 | **CLI discovery and account hints** | Finds npm / desktop / uninstall-registry installs and reports login state read-only |
| 🌐 | **Browser demo** | With no CLI installed, the browser demo still walks through the whole flow |

---

## How it works

```mermaid
sequenceDiagram
    autonumber
    participant U as User
    participant O as Rust orchestrator
    participant W as Group workspace
    participant L as Leader CLI
    participant M as Member CLI

    U->>O: Submit a task
    O->>W: Initialise chat.md / task board
    O->>L: Call 1 (prompt via stdin)
    L-->>O: Reply containing @member
    O->>W: Append reply, write raw log to runs/
    O->>O: mention::route parses @target
    O->>M: Call 2
    M-->>O: Reply containing @Leader or @done
    O->>W: Append reply
    O-->>U: Stream events via agent-group:event
    Note over O: Limits checked every round: rounds / calls / timeout / duration
```

```mermaid
flowchart LR
    UI["React workbench"] --> O["Rust orchestrator"]
    O --> C1["Claude Code"]
    O --> C2["Codex CLI"]
    O --> C3["Antigravity"]
    O --> C4["DeepSeek Harness"]
    O --> W[".group workspace<br/>chat.md · task board · runs"]
    O --> DB[("SQLite archive")]
```

**Implementation note**: CLIs installed through npm are `.cmd` shims on Windows, so they are
always launched through `cmd.exe /D /S /C` with `raw_arg`. **Long prompts go through stdin
and are never interpolated into the command line**, avoiding escaping issues and length limits.

**Recovery after an unexpected exit.** Reopening a group never launches a model request. If the initial task or the preceding reply was saved before dispatch, check the recipient and click “继续派发”. For saved parallel plans, start individual assignments with “派发此任务” in the task center. Check the original session, files and logs before retrying a call with an unknown outcome. A saved Leader `@done` restores the completed state. If the saved data is incomplete or the recipient is ambiguous, review the conversation manually.

**Parallel batches**: each attempt gets its own directory (a detached `git worktree` for Git
projects, a copy for other folders). When everyone finishes, the orchestrator compares SHA-256
and Git state to decide what can merge automatically. On a path conflict, a deletion, or an
existing uncommitted change in the main directory it **pauses the summary**. Compare files in “任务中心”. Keep the main copy by default, merge manually or confirm a member version. Each confirmed change takes effect immediately, including deletions. Existing files are backed up under the group’s `review-backups/` directory. Conflict messages identify the members involved. Click “按主目录现状汇总” after reviewing the batch and confirm before the Leader summarizes.

Before automatically replacing an existing file in a non-Git folder, the app preserves the original under the group’s `review-backups/auto-<attempt-id>/` using the original relative path. A failed or mismatched backup blocks that replacement for manual review. The task center and run history show the backup directory. Disk cleanup keeps these copies, which can accumulate over time. Git worktrees retain their existing version and workspace checks.

---

## Download and install

**Source preview**　[Unreleased v0.1.4 changes (Chinese)](./docs/v0.1.4.md) cover local DeepSeek sign-in detection, manual recovery after interruptions, parallel file conflicts and log management. The installer below still contains v0.1.3.

Version 0.1.3 adds member roles, reusable teams, chat search, local context excerpts and task diagnostics with redacted exports.

**[⬇ Download the Windows x64 installer (v0.1.3 preview, ~3.5 MB)](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/agent-group_0.1.3_x64-setup.exe)**

| Item | Value |
|---|---|
| Installer | `agent-group_0.1.3_x64-setup.exe` |
| SHA-256 | [SHA256SUMS.txt](https://github.com/fngeeeeeeeee/agent-group/releases/download/v0.1.3/SHA256SUMS.txt) |
| Platform | Windows 10 / 11 x64 |
| Signing | Unsigned (SmartScreen will warn) |
| Runtime | WebView2 (bundled on Windows 11; may need an install on Windows 10) |

The installer contains only the app — **no model accounts**. No Rust toolchain or frontend
build is needed to use it. Version `v0.1.2` remains available. Back up app data before rolling back because saving settings in the older version may discard roles and templates.

### Prepare at least one local CLI (logged in)

- **Codex CLI** — install and run `codex login`, choosing ChatGPT. The app checks PATH, the
  user npm directory and the Codex desktop bin directory, and confirms the login type via
  `codex login status` (no quota checks).
- **DeepSeek Harness** — install and sign in on the desktop. If `dsh` is not detected, enable
  “管理 dsh 命令” in the Harness menu, or point at
  `<Harness install dir>\resources\runtime\cli\bin\dsh.cmd`.
  Ordinary group chats use the local account route — no API key and no desktop plugin needed.
- **Claude Code / Antigravity** — adapted and detected; the most heavily tested platforms on
  Windows x64 so far are Codex and DeepSeek Harness.

On Windows, if the usual locations fail, rescanning also checks the saved system and user PATH, custom npm prefixes, pnpm, WinGet and common user tool directories. Registered desktop installations are checked for bundled CLIs.

At startup and on rescan, the app checks distinct candidates in order. If none work, Windows PowerShell looks for installation directories using running clients, Store packages, and desktop or Start menu shortcuts. Shortcuts are never launched. The first CLI that passes `--version` is kept in memory for automatic use. Explicit member paths take priority. If PowerShell is unavailable, select a path manually. A successful version check does not verify account or model access.

Use “选路径” when creating a group or managing members to select the installed `Codex.exe` or `DeepSeek Harness.exe`. The app looks for the bundled CLI in that installation and saves its path after a successful version check. If discovery fails, select the CLI directly.

The current source build checks for a saved local DeepSeek Harness login at startup without sending a model request. You can send messages immediately. Model access and quota remain unverified. If the desktop app is signed in but the check reports signed out, select that installation’s DeepSeek Harness.exe in member settings, check the Windows user and DSH_HOME, then rescan. Older versions and timeouts can leave the status unknown. You can still send messages.

Connection diagnostics appear on the empty home screen and in group creation and member management. Copy a report for each tool with only its name, path source, check type, status and reason category. Capability checks do not call a model. Only the explicit account and model test consumes quota and can mark a connection as verified. Rescanning or changing paths clears that result.

> “验证账号” is **user-triggered**: it sends one fixed message through the DeepSeek account
> route from a temporary directory, **consuming quota**; Harness may keep that test session.
> Startup and automatic detection never call a model.

> Native client takeover is optional and requires [configuring the Harness plugin](scripts/deepseek-desktop-smoke.md).
> A configuration marker does not prove the plugin is online.

---

## First run

1. **Launch the app** — the empty home page shows each CLI's detection result, path and
   account hint, with a “重新检测” button.
2. **Start a group** — click **＋ 发起群聊** in the left panel, pick members, designate one
   Leader, and choose a working directory.
   > Prefer an **ASCII path without spaces**. Non-ASCII paths work, but the `cmd.exe` code
   > page can mangle the paths child processes see.
3. **CLI not found?** Click “选路径” in the dialog to point at it manually; the app validates
   with `--version`.
4. **Post the first message** — e.g. “把构建脚本改用 `scripts/tauri.cmd`，然后跑一遍检查”.
   The Leader starts breaking it down and delegating.
5. **Watch progress** — the task board updates live; the run log shows each call, its state,
   duration and retry entry.

**A few useful conventions**

| Convention | Meaning |
|---|---|
| `@Codex please change …` | Address one member directly |
| `@并行` + a structured task list | Dispatch to several members at once (requires at least two members besides the Leader) |
| `@done` | The Leader closes the round |

**Task diagnostics.** Select a task in “任务中心”, open “诊断报告” and choose an attempt. Earlier failures remain available after a successful retry. Check the preview before copying it or saving a new TXT file. Existing files are never overwritten. Refresh if the report changes before saving.

Reports contain only the app version, attempt number, status, fixed troubleshooting advice and log line counts. Analysis uses stored error details and up to the last 64 KiB of the local log when available. Categories are suggestions. There is no automatic retry or upload. Share only the report, since raw logs and screenshots may contain sensitive information.

**Task context.** The first request sends the user task once. Serial handoffs and leader summaries retain the full task and incoming message. The app selects up to four excerpts of 220 characters each from the current task's twelve most recent successful replies. When the board goal matches, each of four progress categories contributes at most two entries of 100 characters each. An ellipsis marks an omitted middle section.

Parallel workers receive their own assignment, role and shared goal. Local excerpts preserve the original records and require no additional model calls. Ask the agents to consult the chat or board for details from previous tasks. Actual usage depends on the model and its tools.

**Chat search.** Click the magnifier or press `Ctrl+F` to search the current group's loaded messages. Filter by sender with or without a keyword. Literal, case-insensitive matches appear newest first in batches of 50. Select a result to highlight the original message, press Enter for the latest match, or Esc to close.

Renamed members retain their history through instance IDs. Older messages without IDs are listed separately under their original names. Search runs locally without model calls. Switching groups clears the filters.

**Roles and team templates.** In “发起群聊”, choose “软件开发团队” for a Codex lead and three DeepSeek members covering frontend, backend and review. Both CLIs must be available. Expand each member to inspect the instructions.

Open the member panel and use “设置角色” or “编辑角色”, then “保存角色”. The leader receives the team's duties. Individual instructions are appended only to that member's requests. They are stored locally and sent to the model, so keep secrets out. Roles do not grant permissions. Retries use the original role snapshot.

Name and save a template at the bottom of the member panel. New groups retain the exact leader, names and roles with fresh instance IDs. Workspace, CLI paths and chat history stay separate. Updating or deleting a template leaves existing groups unchanged.

**Multiple instances**. Select Codex as Leader and add DeepSeek, then click “增加一个 DeepSeek” twice. Each group supports four members including the Leader. Rename instances in member management. Use `@DeepSeek-2` on the first line to address a specific member or ask the Leader to dispatch distinct tasks with `@并行`. Calls share account limits and may queue.

“检测能力” checks local capabilities without sending a model prompt. “验证账号和模型” sends one CLI test message and consumes quota. For native mode, [configure the Harness plugin](scripts/deepseek-desktop-smoke.md) before dispatch. Use Task Center to take over and hand back individual tasks. Keep the same takeover setting when recovering an archived batch.

Parallel tasks on a Git repository require Git to be installed and the repository to have at
least one commit.

---

## Build from source

| Dependency | Version | Notes |
|---|---|---|
| Windows | 10 / 11 x64 | Requires Job Objects and WebView2 |
| Node.js | ≥ 20 | Verified on `v26.5.0` |
| Rust | ≥ 1.85 | Minimum for `edition = "2024"`; verified on `1.100.1` |
| Visual Studio C++ Build Tools | Latest | Needed to compile Rust on Windows |
| WebView2 Runtime | Any | Bundled with Windows 11; may need a separate install on Windows 10 |
| Git | Any | Only needed for parallel tasks on Git repositories |

```powershell
git clone https://github.com/fngeeeeeeeee/agent-group.git
cd agent-group
npm install

# Development mode (hot reload)
.\scripts\tauri.cmd dev

# Executable only
.\scripts\tauri.cmd build -- --no-bundle
# Output: src-tauri\target\release\agent-group.exe

# NSIS installer (downloads the NSIS toolchain on first run)
.\scripts\tauri.cmd build -- --bundles nsis
# Output: src-tauri\target\release\bundle\nsis\agent-group_0.1.4_x64-setup.exe
```

`scripts\tauri.cmd` uses the current user's Rust environment (`CARGO_HOME` or
`%USERPROFILE%\.cargo\bin`); no global PATH or environment changes are required.

---

## Working directory and data

**Group working directory:**

```
<group working directory>/
└── .group/
    ├── group-<UTF-8 hex of the group id>/   one per group
    │   ├── chat.md                          conversation log
    │   ├── 任务板.md                         goal / status / todo / doing / done / blocked / decisions
    │   ├── runs/                            raw output of every CLI call
    │   └── deliveries/                      plain-folder copies for parallel attempts
    └── legacy-owner                         ownership record for legacy flat files
```

> Legacy `chat.md` / `任务板.md` placed directly in `.group/` are still read according to
> ownership rules: a single group keeps the old path; if several groups shared the folder,
> the old files stay for manual review and each group gets its own directory.

Git worktrees for parallel attempts live under
`%USERPROFILE%\.codex\worktrees\<random id>\<repo name>`. After a run, “任务中心 → 磁盘清理” lists the group’s logs, diff caches, copies and worktrees by size. Save unmerged work before confirming permanent deletion. Cleanup may remove historical logs and previews. Conflict backups are kept.

- Filter by category or last modification (7, 30 or 90 days). Each category shows a count and size. Folder age accounts for the newest entry inside it. Protected backups are shown separately.
- Quick selection replaces the current selection with visible successful call logs and reviewed, conflict-free diff caches at least 30 days old. Failed logs, copies and worktrees require individual selection. Changing filters clears selection. There is no scheduled deletion.
- New CLI logs, native Codex and DeepSeek run logs, and Codex server logs are capped at 4 MiB per file. Overflow removes the middle while preserving the beginning and latest output. The application still parses the full reply. Existing files are unchanged. Only marked server logs associated with a recorded attempt appear in the list.

**Application data:**

```
%APPDATA%\agent-group\
├── config.json                    legacy config, imported on first read
└── sessions\
    ├── agent-group.sqlite3         groups, settings, messages, tasks, attempts, sessions, resume points
    └── group-*.json               legacy session archives, imported and kept
```

SQLite ships with the app. After upgrading, old JSON stays where it is while new writes go
to the database; Markdown and run logs in working directories remain authoritative for those
files. **Quit the app before backing up**, then copy the whole config directory and the
relevant group working directories.

---

## Configuration and limits

Defaults live in `DEFAULT_LIMITS` (`src/types.ts`) and are enforced by Rust:

| Field | Default | Meaning |
|---|---|---|
| `max_rounds` | 12 | Maximum conversation rounds |
| `max_calls` | 40 | Maximum CLI invocations, shared by all members |
| `per_call_timeout_secs` | 600 | Per-call timeout (10 minutes) |
| `max_duration_secs` | 7200 | Maximum session duration (2 hours) |

Limits can be expanded and adjusted at the bottom of the task board. Retries and re-dispatch
count against the quota already consumed.

---

## Project structure

```
agent-group/
├── src/                       Frontend (React 19 + TypeScript)
│   ├── App.tsx                Three-column layout, context menu, dialog mounting
│   ├── useGroups.ts / hooks/  Group state, messages, members, detection, persistence and task controls
│   ├── api.ts                 Tauri command wrapper; IS_TAURI picks backend or demo mode
│   ├── demo.ts / mock.ts      Browser demo engine and fixtures
│   ├── types.ts               Group / Config / ChatMessage / Limits types
│   ├── panels/                13 panels: groups / transcript / task board / run log / settings …
│   ├── styles/                Theme and workspace styles (app.css · preview.css)
│   └── ui/                    Shell / ThemeRoot / ResizeHandle / Avatar / contextMenu / clipboard
│
├── docs/screenshots/          README screenshots
│
└── src-tauri/src/             Backend (Rust)
    ├── orchestrator.rs        Chat entry points, requests and validation
    ├── orchestrator/
    │   ├── executor.rs        Serial scheduling, budgets and checkpoints
    │   ├── router.rs / session.rs / retry.rs / events.rs
    │   ├── parallel.rs / parallel/  Plans, workers, individual retry and summaries
    │   └── delivery.rs        Worktree / folder isolation, conflict checks, auto-merge
    ├── agent/                 Four adapters plus discovery and login state: claude / codex / agy / dsh
    │   ├── connection.rs      Path and login checks, manual verification
    │   └── runtime.rs         Shared CLI and native dispatch for serial and parallel calls
    ├── native/                Native client takeover (codex / claude / agy / dsh / bridge)
    ├── process.rs / process/  Commands, terminals, process trees, timeout and probes
    ├── mention.rs             @target parsing and routing decisions
    ├── prompt.rs              Group system prompt and per-turn prompts
    ├── workspace.rs           .group layout, chat.md, task board template, run logs
    ├── board.rs               Task board parser (bilingual sections, lists, checkboxes)
    ├── history.rs / history/  SQLite archive, resume points, legacy replay, retry state
    ├── config.rs / storage.rs Config and storage
    ├── schema.sql             SQLite schema
    └── commands.rs / lib.rs   Frontend commands and Tauri entry point
```

---

## Development and testing

```powershell
# Frontend
npm run dev          # Vite dev server (browser demo mode)
npm run build        # tsc + vite build

# Desktop
.\scripts\tauri.cmd dev                        # development mode
.\scripts\tauri.cmd build -- --no-bundle       # executable only

# Tests
node --test scripts/*.test.mjs                 # Node tests (DeepSeek plugin and bridge)
cd src-tauri
cargo check
cargo test                                     # Rust tests
```

The v0.1.4 candidate passed the Windows frontend build, 146 Rust tests and 40 Node tests.
Three environment-dependent Rust tests are skipped by default. Live accounts and desktop takeover require separate verification.

Run [Windows installer smoke](https://github.com/fngeeeeeeeee/agent-group/actions/workflows/install-smoke.yml) manually with a successful main Windows CI run ID and an unexpired v0.1.4 artifact. It uses disposable Windows hosts and simulated CLIs. [Test results](https://github.com/fngeeeeeeeee/agent-group/actions/runs/51890914975)

### Windows builds

Every push and pull request runs the frontend build and the Node and Rust tests. Pushes to `main` and manual runs of [Windows CI](https://github.com/fngeeeeeeeee/agent-group/actions/workflows/windows.yml) also package a Windows x64 build after the checks pass.

Open the successful run for your commit and download `agent-group-windows-x64-<commit SHA>` under **Artifacts** within 14 days. Extract the standalone EXE, NSIS installer and `SHA256SUMS.txt`, then compare the hashes with `Get-FileHash *.exe` in PowerShell. These builds are unsigned.

### Publishing a Windows preview

1. Update the app version together in `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`. CI checks these on every run. Wait for main to pass.
2. When ready to publish, create and push a new tag on the verified commit. Use lowercase `v` followed by the exact three-part version, for example `v0.1.3`. Leave existing tags in place.
3. Check [Releases](https://github.com/fngeeeeeeeee/agent-group/releases) for the pre-release with both executables and checksums. Only a new version tag push publishes a preview. Branch pushes, pull requests and manual builds never publish. Check for existing drafts or releases before retrying a failed publication.

> **Rebuild with `build -- --no-bundle` after any Rust command change**, otherwise you run a
> stale executable. The release profile enables `panic = "abort"`, `strip` and `lto`: builds
> are slow, and any panic aborts with `0xC0000409`. Crash details go to
> `%LOCALAPPDATA%\com.agentgroup.app\startup-error.log`.

---

## Status and roadmap

| Phase | Scope | Status |
|---|---|---|
| Phase 0 – 4 | Scaffold, four CLI adapters, three-column workbench, orchestrator, session recovery, retry | Done |
| Multi-group and layout | Independent workspaces, resizable columns, per-sender chat bubbles | Done |
| Parallel dispatch | `@并行`, worktree / copy isolation, conflict review, per-item retry | Implemented, live parallel takeover validation pending |
| SQLite persistence | Transactional saves, item review after restart, manual batch resume | Done |
| Native client takeover | Inspect / take over / hand back the same task in vendor clients | Integrated; tested with Codex and DeepSeek, Claude Code and Antigravity pending |
| DeepSeek desktop dispatch | Harness plugin submit, approval hints, extra instructions, stop, per-turn hand-back | Backend flow passes; real sidebar UI verification pending |
| Interface redesign | Dark / light themes, glass panels, avatars, bubbles, running-state motion | Done, shipped in v0.1.1 |
| Windows distribution | CLI discovery, account hints, empty-home onboarding, NSIS installer | Done; v0.1.3 pre-release published |
| Phase 5 wrap-up | Installation, upgrade, removal and signing | Hosted silent tests passed. Interactive checks and signing pending |
| Chat search | Filter by sender or text and jump to the original message | v0.1.3 |
| Task center | Failure diagnostics, file diffs, bounded logs and disk cleanup | Implemented |

---

## Known limitations

- **The installer is unsigned** and SmartScreen may warn on first run. Silent installation, upgrade and removal passed on Windows Server 2025. Interactive installation on Windows 10/11 remains untested.
- Compatibility testing is concentrated on Codex and DeepSeek Harness on Windows x64.
- **Pause only takes effect between calls.** The in-flight call must finish or be terminated.
- **Parallel native takeover is limited to Codex and DeepSeek.** On a brief disconnect the app attempts to rejoin the original session. Check the original task before manually retrying an uncertain submission.
- **Parallel copies and Git worktrees are not cleaned up automatically** — watch disk usage.
- **Auto-merge applies file by file and cannot be rolled back as a batch**; back up the main
  and member directories before relying on it.
- **Non-ASCII and spaced paths are risky**: `cmd.exe` interprets arguments using the console
  code page. ASCII paths are recommended.
- **Legacy `.group/chat.md` only replays messages**, not session state; the task board is
  always read from disk.
- **Redirected `%APPDATA%`**: on a synced drive `rename` returns `EXDEV`; the app falls back
  to a direct overwrite and reports it once.
- **The frontend ships as a single chunk** (code splitting not done yet); the build prints a
  chunk-size warning.
- **Adding a fifth CLI requires touching both Rust and the frontend**: `AgentKind` is a closed
  enum, hard-coded in `config.rs`, `agent/mod.rs`, `types.ts`, plus icons and colours.

---

## Contributing

The project is evolving quickly. Issues and suggestions are welcome.

Before opening a pull request, please make sure that:

1. `npm run build` completes without errors;
2. `cargo test` passes (or the environment-dependent skips are explained);
3. changes touching Rust commands have been rebuilt with `build -- --no-bundle` and verified
   on the desktop;
4. behaviour or workflow changes are reflected in [`交接.md`](./交接.md).

---

## License

Licensed under the **GNU Affero General Public License v3.0**. See [LICENSE](./LICENSE) for
the full text.

- You are free to use, modify and distribute this project;
- if you distribute a modified version, or make it available to others over a network,
  **your modifications must also be released under AGPL-3.0**;
- copyright and licence notices must be retained.

Copyright (C) 2026 fngeeeeeeeee
