import { useMemo, useState } from "react";
import { searchMessages, senderOptions } from "../chatSearch";
import type { ChatMessage, MemberConfig } from "../types";

type Props = {
  messages: ChatMessage[];
  members: MemberConfig[];
  close: () => void;
  jump: (id: string, start: number, length: number) => void;
};

export default function ChatSearch({ messages, members, close, jump }: Props) {
  const [query, setQuery] = useState("");
  const [sender, setSender] = useState("");
  const [limit, setLimit] = useState(50);
  const options = useMemo(() => senderOptions(messages, members), [messages, members]);
  const hits = useMemo(() => searchMessages(messages, query, sender), [messages, query, sender]);

  return <section className="history-search" role="search" aria-label="当前群聊"
    onKeyDown={e => {
      if (!e.nativeEvent.isComposing && e.key === "Escape") { e.preventDefault(); close(); }
    }}>
    <div className="history-tools">
      <input autoFocus className="ag-input" type="search" aria-label="搜索消息正文"
        placeholder="搜索本群消息" maxLength={256} value={query}
        onChange={e => { setQuery(e.target.value); setLimit(50); }}
        onKeyDown={e => {
          if (e.key === "Enter" && !e.nativeEvent.isComposing && hits.length) {
            const {message, start, length} = hits[0];
            jump(message.id, start, length);
          }
        }} />
      <select className="ag-input" aria-label="筛选发送者" value={sender}
        onChange={e => { setSender(e.target.value); setLimit(50); }}>
        <option value="">全部发送者</option>
        {options.map(o => <option key={o.key} value={o.key}>{o.name}</option>)}
      </select>
      <button className="ag-minibtn" onClick={close}>关闭</button>
    </div>
    <div className="ag-panel-hint" role="status">{hits.length ? hits.length + " 条消息 · 点击查看原文" : "没有匹配的消息，请更换关键词或发送者"}</div>
    <div className="history-results" key={JSON.stringify([query, sender])}>
      {hits.slice(0, limit).map(({message: m, start, length}) => {
        const end = start + length;
        return <button key={m.id} onClick={() => jump(m.id, start, length)}>
          <span className="history-author">{m.from} · {new Date(m.ts).toLocaleString("zh-CN")}</span>
          <span>{start > 36 && "…"}{m.text.slice(Math.max(0, start - 36), start)}
            {length > 0 && <mark>{m.text.slice(start, end)}</mark>}
            {m.text.slice(end, end + 88)}{m.text.length > end + 88 && "…"}</span>
        </button>;
      })}
      {limit < hits.length && <button onClick={() => setLimit(limit + 50)}>加载更多</button>}
    </div>
  </section>;
}
