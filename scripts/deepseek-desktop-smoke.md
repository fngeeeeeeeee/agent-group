# DeepSeek Harness desktop smoke test

## Agent Group desktop dispatch

On Windows, run these commands from the repository root. Enable only on a trusted local account. The plugin copies a snapshot of the bridge and dispatch scripts to the current user's local application data directory. It uses a loopback listener and per-launch credentials in `%LOCALAPPDATA%\agent-group\harness.json`. Keep this file private. Processes running as the same user can access it.

1. Run `node scripts/deepseek-desktop-plugin.mjs enable` with an existing Harness desktop profile. After active tasks finish, quit Harness normally and reopen it once to load the plugin. Enable 原生客户端接管 in Agent Group. Keep Harness open during dispatch.
2. Run `node --test scripts/deepseek-desktop-*.test.mjs` for offline tests. To spend one real account call through the group orchestrator, run `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib deepseek_desktop_live_roundtrip -- --ignored --nocapture`. This creates a temporary workspace and a new desktop session. It does not check the visible sidebar.
3. For UI acceptance, send a no-tools text task in a DeepSeek-only group. Check that the matching Agent Group session appears while running and the group receives one final answer. Check the group's run log for the request, session and turn. On disconnect inspect the original session before retrying.
4. To roll back, turn off 原生客户端接管 for CLI dispatch. Run `node scripts/deepseek-desktop-plugin.mjs disable` and quit Harness normally when idle to unload the plugin. To update the snapshot, disable then enable before reopening. Disabling removes only the managed configuration block and leaves the copied scripts on disk.

## Legacy standalone smoke command

This opt-in desktop host plugin is not a replacement for the Agent Group CLI adapter. It opens no port, does not retrieve credentials, and does not change permissions or the default model.

Load `deepseek-desktop-host.mjs` alongside `deepseek-desktop-dispatch.mjs` in a development Harness profile. The host must provide `commands`, `sessionController`, `agents`, and `llm`. Pass either a `workspaceId` for a registered scratch workspace or a scratch `cwd`, not both. Use a test account/profile with access to `deepseek-account/deepseek-flash` for the live call.

1. Run `/agent-group-smoke prepare` from the desktop composer. It creates and names one session without a model call. An empty session may be hidden from the sidebar or shown as provisional.
2. Run `/agent-group-smoke submit` once. It sends a fixed no-tools prompt requesting `AGENT_GROUP_DESKTOP_OK`. Confirm that the same nonempty session appears in the sidebar without restarting; check that the turn completes and record the actual reply.
3. Run `/agent-group-smoke status` to inspect the session ID, state, and final assistant text when available. If submission is uncertain, inspect the existing session instead of resending.
4. Unload the test plugin from the development profile. Agent Group routing, recovery across host restarts, and reply delivery to the group chat are not implemented by this plugin.

Run the contract tests without calling a model:

```sh
node --test scripts/deepseek-desktop-account.test.mjs scripts/deepseek-desktop-dispatch.test.mjs scripts/deepseek-desktop-host.test.mjs
```

On 2026-12-14 the installed desktop host (CLI `0.3.0-rc.1`) registered and completed a live turn using the signed-in DeepSeek account. The configured default was a Qwen endpoint at `127.0.0.1:8080` with no listener. Selecting the account model only in the test session avoided changing the default or the Windows proxy. The exact reply differed from the requested token. The host session list and journal were verified; visual sidebar acceptance and Agent Group handback remain open. The temporary local host profile patch was restored after verification.
