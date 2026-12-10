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
import TopBar from "./panels/TopBar";
import Transcript from "./panels/Transcript";
import { KINDS } from "./types";
import Shell from "./ui/Shell";
import { useGroups } from "./useGroups";

export default function App() {
  const g = useGroups();
  const [creating, setCreating] = useState(false);
  const [members, setMembers] = useState(false);
  const [settings, setSettings] = useState(false);

  const a = g.active;
  const running = a ? (KINDS.find((k) => a.runtime[k] === "running") ?? null) : null;

  return (
    <>
      <Shell
        top={
          <TopBar
            detecting={g.detecting}
            calls={a?.usage.calls ?? 0}
            maxCalls={g.limits.max_calls}
            onDetect={() => void g.detect()}
            onSettings={() => setSettings(true)}
          />
        }
        left={
          <GroupList
            groups={g.groups}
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
                messages={a.messages}
                session={a.session}
                running={running}
                ready={{
                  workspace: Boolean(a.workspace),
                  members: g.joined.length,
                  leader: Boolean(g.leader),
                }}
              />
              <div className="ag-dock">
                <SessionBar
                  session={a.session}
                  turn={a.turn}
                  missing={g.missing}
                  canControl={!IS_TAURI}
                  onPause={() => g.pause(a.id)}
                  onResume={() => g.resume(a.id)}
                  onStop={() => g.stop(a.id)}
                />
                <Composer
                  value={a.draft}
                  target={g.leader}
                  session={a.session}
                  busy={IS_TAURI && a.session === "running"}
                  onChange={(text) => g.setDraft(a.id, text)}
                  onSend={() => void g.send(a.id, a.draft)}
                />
              </div>
            </>
          ) : (
            <NoGroups onCreate={() => setCreating(true)} error={g.bootError} />
          )
        }
        right={
          <>
            <div className="ag-col-head">
              <ColTitle text="任务板" />
              {a && <Count text=".group/任务板.md" />}
            </div>
            {a ? (
              <BoardPanel
                board={a.board}
                usage={a.usage}
                limits={g.limits}
                onAdjust={() => setSettings(true)}
              />
            ) : (
              <div className="ag-col-body">
                <p className="ag-panel-hint" style={{ padding: "var(--spacing-3)" }}>
                  建群之后，这里会显示当前群的目标、进度和限额。
                </p>
              </div>
            )}
          </>
        }
        dock={<RunDock messages={a?.messages ?? []} />}
      />

      {creating && (
        <CreateGroupDialog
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
          title={g.activeTitle}
          clis={g.clis}
          members={a.members}
          runtime={a.runtime}
          onInvite={(kinds) => g.invite(a.id, kinds)}
          onRemove={(kind) => g.removeMember(a.id, kind)}
          onLeader={(kind) => g.makeLeader(a.id, kind)}
          onClose={() => setMembers(false)}
        />
      )}

      {settings && (
        <SettingsDialog
          limits={g.limits}
          bypass={g.bypass}
          onSave={g.saveSettings}
          onClose={() => setSettings(false)}
        />
      )}
    </>
  );
}

function ColTitle({ text }: { text: string }) {
  return (
    <span
      style={{
        fontSize: "var(--font-size-xs)",
        fontWeight: "var(--font-weight-medium)",
        letterSpacing: "0.01em",
      }}
    >
      {text}
    </span>
  );
}

function Count({ text }: { text: string }) {
  return (
    <span
      style={{
        fontFamily: "var(--font-family-code)",
        fontSize: "var(--font-size-xs)",
        color: "var(--color-text-secondary)",
      }}
    >
      {text}
    </span>
  );
}
