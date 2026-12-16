import { Avatar, Stack } from "../ui/Avatar";
import { AGENTS, groupName } from "../types";
import type { ChatMessage, Group, CliStatus } from "../types";
import { IconPlus } from "../ui/icons";
import { joinedKinds } from "./AgentRow";

type Props = {
  groups: Group[];
  clis: CliStatus[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onCreate: () => void;
};

export default function GroupList({ clis, groups, activeId, onSelect, onCreate }: Props) {
  const sorted = [...groups].sort((a, b) => b.updatedAt - a.updatedAt);

  return (
    <>
      <div className="side-head">
        <span className="side-title">群聊</span>
        <button
          type="button"
          className="side-add"
          onClick={onCreate}
          title="发起群聊"
          aria-label="发起群聊"
        >
          <IconPlus size={15} />
        </button>
      </div>

      <div className="groups">
        {sorted.length === 0 && (
          <p className="ag-group-hint">还没有群。点上面的 ＋ 拉起第一个。</p>
        )}

        {sorted.map((g) => {
          const kinds = joinedKinds(g.members);
          const last = g.messages[g.messages.length - 1];
          return (
            <button
              key={g.id}
              type="button"
              className={g.id === activeId ? "g-item active" : "g-item"}
              aria-current={g.id === activeId}
              onClick={() => onSelect(g.id)}
            >
              <span className="g-rail"><i className={`status-dot ${g.session}`} /></span>
              <span className="g-body">
                <span className="g-top">
                  <span className="g-name">{groupName(g)}</span>
                  <span className="g-time">{relTime(g.updatedAt)}</span>
                </span>
                <span className="g-bottom"><Stack kinds={kinds} /><span className="g-preview">{preview(last)}</span></span>
              </span>
            </button>
          );
        })}
      </div>
      <footer className="side-foot">
        <Avatar kind="you" />
        <div>本机工具<small>{clis.filter(c => c.ok).map(c => AGENTS[c.kind].name).join(" · ") || "等待检测 CLI"}</small></div>
      </footer>
    </>
  );
}

function preview(m?: ChatMessage): string {
  if (!m) return "还没有消息";
  const text = m.text.replace(/\s+/g, " ").trim();
  return m.kind === "system" ? text : `${m.from}：${text}`;
}

function relTime(ts: number): string {
  const diff = Date.now() - ts;
  if (diff < 60_000) return "刚刚";
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分前`;

  const d = new Date(ts);
  const today = new Date();
  const sameDay =
    d.getFullYear() === today.getFullYear() &&
    d.getMonth() === today.getMonth() &&
    d.getDate() === today.getDate();
  if (sameDay) {
    return d.toLocaleTimeString("zh-CN", {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
  }
  if (diff < 48 * 3_600_000) return "昨天";
  return `${d.getMonth() + 1}/${d.getDate()}`;
}
