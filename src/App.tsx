import { useState } from "react";
import BoardPanel from "./components/BoardPanel";
import Composer from "./components/Composer";
import Roster from "./components/Roster";
import SessionBar from "./components/SessionBar";
import SettingsModal from "./components/SettingsModal";
import TopBar from "./components/TopBar";
import Transcript from "./components/Transcript";
import { IS_TAURI } from "./api";
import { KINDS } from "./types";
import { useGroup } from "./useGroup";
import "./App.css";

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
    <div className="shell">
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

      <div className="layout">
        <Roster
          clis={g.clis}
          members={g.members}
          runtime={g.runtime}
          onToggle={g.toggle}
          onLeader={g.makeLeader}
        />

        <main className="chat">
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
          <div className="dock">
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
        </main>

        <BoardPanel
          board={g.board}
          usage={g.usage}
          limits={g.limits}
          onAdjust={() => setSettings(true)}
        />
      </div>

      {settings && (
        <SettingsModal
          limits={g.limits}
          bypass={g.bypass}
          onSave={g.saveSettings}
          onClose={() => setSettings(false)}
        />
      )}
    </div>
  );
}
