import { AGENTS, groupName } from "../types";
import type { ChatMessage, Group } from "../types";
import { IconPlus } from "../ui/icons";
import { joinedKinds } from "./AgentRow";

type Props = {
  groups: Group[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onCreate: () => void;
};

export default function GroupList({ groups, activeId, onSelect, onCreate }: Props) {
  const sorted = [...groups].sort((a, b) => b.updatedAt - a.updatedAt);

  return (
    <>
      <div className="ag-col-head">
        <span className="ag-col-title">群聊</span>
        <button
          type="button"
          className="ag-iconbtn"
          onClick={onCreate}
          title="发起群聊"
          aria-label="发起群聊"
        >
          <IconPlus size={15} />
        </button>
      </div>

      <div className="ag-group-list">
        {sorted.length === 0 && (
          <p className="ag-group-hint">还没有群。点上面的 ＋ 拉起第一个。</p>
        )}

        {sorted.map((g) => {
          const kinds = joinedKinds(g.members);
          const last = g.messages[g.messages.length - 1];
          const live = g.session === "running" || g.session === "paused";
          return (
            <button
              key={g.id}
              type="button"
              className="ag-group-row"
              data-active={g.id === activeId ? "true" : undefined}
              onClick={() => onSelect(g.id)}
            >
              <span className="ag-group-name">{groupName(g)}</span>
              <span className="ag-group-time" data-live={live ? "true" : undefined}>
                {live ? "运行中" : relTime(g.updatedAt)}
              </span>
              <span className="ag-group-sub">
                <span className="ag-group-dots">
                  {kinds.length === 0 ? (
                    <i data-empty="true" />
                  ) : (
                    kinds.map((k) => <i key={k} style={{ background: AGENTS[k].color }} />)
                  )}
                </span>
                <span className="ag-group-preview">{preview(last)}</span>
              </span>
            </button>
          );
        })}
      </div>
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
