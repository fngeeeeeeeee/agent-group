import { workspaceLocked } from "./types";
import { useState } from "react";
import { IS_TAURI } from "./api";
import BoardPanel from "./panels/BoardPanel";
import Composer from "./panels/Composer";
import CreateGroupDialog from "./panels/CreateGroupDialog";
import GroupHeader from "./panels/GroupHeader";
import GroupList from "./panels/GroupList";
import MemberPanel from "./panels/MemberPanel";
import NoGroups from "./panels/NoGroups";
import RunDock from "./panels/RunDock";
import SessionBar from "./panels/SessionBar";
import SettingsDialog from "./panels/SettingsDialog";
import TaskCenter from "./panels/TaskCenter";
import TopBar from "./panels/TopBar";
import Transcript from "./panels/Transcript";
import { KINDS } from "./types";
import { copyText } from "./ui/clipboard";
import Shell from "./ui/Shell";
import { ContextMenuView, useContextMenu } from "./ui/contextMenu";
import type { MenuItem } from "./ui/contextMenu";
import { useGroups } from "./useGroups";

export default function App() {
  const g = useGroups();
  const [creating, setCreating] = useState(false);
  const [members, setMembers] = useState(false);
  const [settings, setSettings] = useState(false);

  const [center, setCenter] = useState<string | null>(null);
  const a = g.active;
  const running = a?.session === "running" ? KINDS.filter(k => a.runtime[k] === "running") : [];

  // 右键菜单：输入框里交给系统自带的编辑菜单，其余位置换成应用自己的选项
  function buildMenu(e: MouseEvent): MenuItem[] | null {
    const target = e.target instanceof Element ? e.target : null;
    if (target?.closest("input, textarea, [contenteditable='true']")) return null;

    const items: MenuItem[] = [];

    const selection = window.getSelection()?.toString().trim() ?? "";
    if (selection) {
      items.push({ label: "复制选中内容", run: () => void copyText(selection) });
    }

    const msgId = target?.closest<HTMLElement>("[data-msg-id]")?.dataset.msgId;
    const msg = msgId && a ? a.messages.find((m) => m.id === msgId) : undefined;
    if (msg) {
      items.push({ label: "复制这条消息", run: () => void copyText(msg.text) });
    }
    if (a && a.messages.length > 0) {
      items.push({
        label: "复制整个对话",
        run: () =>
          void copyText(a.messages.map((m) => `${m.from}：${m.text}`).join("\n\n")),
      });
    }
    if (items.length > 0) items.push({ divider: true });

    if (a?.workspace) {
      items.push({ label: "打开工作文件夹", run: () => void g.openWorkspace(a.id) });
    }
    items.push({ label: "发起群聊", run: () => setCreating(true) });
    items.push({ label: "检测 CLI", run: () => void g.detect() });
    items.push({ label: "设置", run: () => setSettings(true) });

    return items;
  }

  const { menu, close: closeMenu } = useContextMenu(buildMenu);

  return (
    <>
      <Shell
        top={(boardVisible, toggleBoard) => (
          <TopBar
            onTasks={a ? () => setCenter("") : undefined}
            detecting={g.detecting}
            ready={g.clis.filter(c => c.ok).length}
            total={g.clis.length}
            boardVisible={boardVisible}
            onToggleBoard={toggleBoard}
            onDetect={() => void g.detect()}
            onSettings={() => setSettings(true)}
          />
        )}
        left={
          <GroupList
            groups={g.groups}
            clis={g.clis}
            activeId={g.activeId}
            onSelect={g.select}
            onCreate={() => setCreating(true)}
          />
        }
        main={
          a ? (
            <>
              <GroupHeader
                key={a.id}
                group={a}
                title={g.activeTitle}
                memberCount={g.joined.length}
                leader={g.leader}
                onPickWorkspace={() => void g.chooseWorkspace(a.id)}
                onOpenMembers={() => setMembers(true)}
                onRename={(name) => g.renameGroup(a.id, name)}
                onDelete={() => g.deleteGroup(a.id)}
              />
              <Transcript
                key={`transcript-${a.id}`}
                messages={a.messages}
                session={a.session}
                running={a.parallelTasks?.some(t=>t.state==="running") ?
                  a.parallelTasks.filter(t=>t.state==="running").map(t=>({name:t.member,kind:a.members.find(m=>m.name===t.member)?.cli})) :
                  running.map(kind=>({kind,name:a.turn?.from===kind?a.turn.member:undefined}))}
                ready={{
                  workspace: Boolean(a.workspace),
                  members: g.joined.length,
                  leader: Boolean(g.leader),
                }}
              />
              <div className="ag-dock">
                <Composer
                  value={a.draft}
                  target={g.leader}
                  session={a.session}
                  busy={IS_TAURI && (a.session === "running" || a.session === "paused" || a.session === "waiting_decision" || Boolean(a.nativeArchived))}
                  onChange={(text) => g.setDraft(a.id, text)}
                  onSend={() => void g.send(a.id, a.draft)}
                />
              </div>
            </>
          ) : (
              <NoGroups onCreate={() => setCreating(true)} error={g.bootError}
                clis={g.clis} detecting={g.detecting} onDetect={() => void g.detect()} />
          )
        }
        right={
          <>
            {a ? (
              <BoardPanel
                board={a.board}
                tasks={a.parallelTasks}
                usage={a.usage}
                limits={g.limits}
                onAdjust={() => setSettings(true)}
              />
            ) : (
              <div className="ag-col-body">
                <h3 className="board-head">任务板</h3>
                <p className="ag-panel-hint" style={{ padding: "var(--spacing-3)" }}>
                  建群之后，这里会显示当前群的目标、进度和限额。
                </p>
              </div>
            )}
          </>
        }
        dock={(resizeHandle) => (
          <RunDock
            onTasks={setCenter}
            messages={a?.messages ?? []}
            running={running}
            usage={a?.usage}
            limits={g.limits}
            controls={a && (
              <SessionBar
                  session={a.session}
                  turn={a.turn}
                  missing={g.missing}
                  canControl
                  onPause={() => g.pause(a.id)}
                  onResume={() => g.resume(a.id)}
                  onStop={() => g.stop(a.id)}
                  onRetry={IS_TAURI && a.canRetry ? () => void g.retry(a.id) : undefined}
                />
            )}
            resizeHandle={resizeHandle}
            native={a?.native}
            nativeArchived={a?.nativeArchived}
            parallelTasks={a?.parallelTasks}
            canRetryParallel={a?.session === "waiting_decision" && !a.canRetry}
            onRetryParallel={(taskId) => { if (a) g.retryParallel(a.id, taskId); }}
            onNativeAction={(action) => { if (a) g.controlNative(a.id, action); }}
          />
        )}
      />

      {a && center !== null && (
        <TaskCenter key={a.id} group={a} initialId={center} onClose={() => setCenter(null)}
          retry={id => g.retryParallel(a.id, id)} stopGroup={() => g.stop(a.id)}
          retryGroup={() => void g.retry(a.id)} />
      )}
      {creating && (
        <CreateGroupDialog
          templates={g.templates}
          onDelete={name => g.setTemplates(prev => prev.filter(t => t.name !== name))}
          clis={g.clis}
          onClose={() => setCreating(false)}
          onCreate={(input) => {
            g.createGroup(input);
            setCreating(false);
          }}
        />
      )}

      {members && a && (
        <MemberPanel
          key={a.id}
          title={g.activeTitle}
          clis={g.clis}
          detecting={g.detecting} onDetect={() => void g.detect()}
          members={a.members}
          templates={g.templates}
          onSaveTemplate={team => g.setTemplates(prev => [...prev.filter(t => t.name !== team.name), team])}
          onRole={(id, duty, instructions) => g.setRole(a.id, id, duty, instructions)}
          runtime={a.runtime}
          current={a.turn?.member} tasks={a.parallelTasks} locked={workspaceLocked(a)}
          onInvite={(kind,path) => g.invite(a.id,kind,path)}
          onRename={(id,name)=>g.renameMember(a.id,id,name)}
          onRemove={(kind) => g.removeMember(a.id, kind)}
          onLeader={(kind) => g.makeLeader(a.id, kind)}
          onCliPathChange={(kind, path) => g.setCliPath(a.id, kind, path)}
          onClose={() => setMembers(false)}
        />
      )}

      {settings && (
        <SettingsDialog
          limits={g.limits}
          bypass={g.bypass}
          nativeClients={g.nativeClients}
          onSave={g.saveSettings}
          onClose={() => setSettings(false)}
        />
      )}

      <ContextMenuView menu={menu} onClose={closeMenu} />
    </>
  );
}
