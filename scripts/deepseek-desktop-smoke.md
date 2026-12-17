# DeepSeek Harness desktop smoke test

## Agent Group desktop dispatch

On Windows, run these commands from the repository root. Enable only on a trusted local account. The plugin copies a snapshot of the bridge and dispatch scripts to the current user's local application data directory. It uses a loopback listener and per-launch credentials in `%LOCALAPPDATA%\agent-group\harness.json`. Keep this file private. Processes running as the same user can access it.

1. Run `node scripts/deepseek-desktop-plugin.mjs enable` with an existing Harness desktop profile. After active tasks finish, quit Harness normally and reopen it once to load the plugin. Enable 原生客户端接管 in Agent Group. Keep Harness open during dispatch.
2. Run `node --test scripts/deepseek-desktop-*.test.mjs` for offline tests. To spend one real account call through the group orchestrator, run `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib deepseek_desktop_live_roundtrip -- --ignored --nocapture`. This creates a temporary workspace and a new desktop session. It does not check the visible sidebar.
3. For UI acceptance, send a no-tools text task in a DeepSeek-only group. Check that the matching Agent Group session appears while running and the group receives one final answer. Check the group's run log for the request, session and turn. On disconnect inspect the original session before retrying.
4. To roll back, turn off 原生客户端接管 for CLI dispatch. Run `node scripts/deepseek-desktop-plugin.mjs disable` and quit Harness normally when idle to unload the plugin. To update the snapshot, disable then enable before reopening. Disabling removes only the managed configuration block and leaves the copied scripts on disk.

## Desktop takeover (protocol 2)

If the previous snapshot is enabled, disable it and enable the new snapshot before reopening Harness. The new client rejects old plugin versions before sending a task.

1. During a running turn choose 接管并等待交还. Use the matching Agent Group session in Harness. Respond to approvals and questions there. The bridge never grants approval.
2. Add a follow-up in the same desktop session. Check that the group holds the reply and only releases the newest answer once after 交还群聊. A queued prompt or changed turn invalidates the previous release.
3. In a separate test, stop from the group and check the actual turn in Harness. A cancellation receipt acknowledges the request only. Also stop a separate turn in Harness and check that the group offers a manual retry without routing partial text.

For offline protocol tests run `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib native::dsh` with Node available. The Rust client connects to the actual plugin using a simulated host with no account access.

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

### Parallel sessions and short disconnects

The updated plugin advertises reconnect support in its local discovery file. Update the installed snapshot as described above before testing reconnects. A successful greeting from an older protocol 2 plugin only confirms that the plugin is reachable.

Use separate DeepSeek instances with distinct assignments. Confirm that each task in Task Center has a different session. Take over one task, finish its approvals in Harness and hand it back. The other tasks should continue. On a brief transport loss the bridge accepts only the same task, request, session and working directory for an accepted submission. It never resends the prompt during recovery. The in-memory binding expires after 30 seconds offline or when the host exits. If recovery fails, inspect the original session before retrying.
