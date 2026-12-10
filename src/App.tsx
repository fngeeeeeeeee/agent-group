import { useState } from "react";
import BoardPanel from "./panels/BoardPanel";
import Composer from "./panels/Composer";
import Roster from "./panels/Roster";
import RunDock from "./panels/RunDock";
import SessionBar from "./panels/SessionBar";
import SettingsDialog from "./panels/SettingsDialog";
import TopBar from "./panels/TopBar";
import Transcript from "./panels/Transcript";
import { IS_TAURI } from "./api";
import Shell from "./ui/Shell";
import { KINDS } from "./types";
import { useGroup } from "./useGroup";

export default function App() {
  const g = useGroup();
  const [draft, setDraft] = useState("");
  const [settings, setSettings] = useState(false);

  const running = KINDS.find((k) => g.runtime[k] === "running") ?? null;
  const active = g.session === "running" || g.session === "paused";

  function send() {
    const text = draft.trim();
    if (!text) return;
    setDraft("");
    void g.send(text);
  }

  return (
    <>
      <Shell
        top={
          <TopBar
            workspace={g.workspace}
            detecting={g.detecting}
            calls={g.usage.calls}
            maxCalls={g.limits.max_calls}
            locked={active}
            onPickWorkspace={g.chooseWorkspace}
            onDetect={g.detect}
            onSettings={() => setSettings(true)}
          />
        }
        left={
          <>
            <div className="ag-col-head">
              <ColTitle text="成员" />
              <Count text={String(g.joined.length)} />
            </div>
            <Roster
              clis={g.clis}
              members={g.members}
              runtime={g.runtime}
              onToggle={g.toggle}
              onLeader={g.makeLeader}
            />
          </>
        }
        main={
          <>
            <Transcript
              messages={g.messages}
              session={g.session}
              running={running}
              ready={{
                workspace: Boolean(g.workspace),
                members: g.joined.length,
                leader: Boolean(g.leader),
              }}
            />
            <div className="ag-dock">
              <SessionBar
                session={g.session}
                turn={g.turn}
                missing={g.missing}
                canControl={!IS_TAURI}
                onPause={g.pause}
                onResume={g.resume}
                onStop={g.stop}
              />
              <Composer
                value={draft}
                target={g.leader}
                session={g.session}
                busy={g.busy}
                onChange={setDraft}
                onSend={send}
              />
            </div>
          </>
        }
        right={
          <>
            <div className="ag-col-head">
              <ColTitle text="任务板" />
              <Count text=".group/任务板.md" />
            </div>
            <BoardPanel
              board={g.board}
              usage={g.usage}
              limits={g.limits}
              onAdjust={() => setSettings(true)}
            />
          </>
        }
        dock={<RunDock messages={g.messages} />}
      />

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
