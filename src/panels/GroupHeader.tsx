import { useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { workspaceLocked } from "../types";
import type { Group } from "../types";
import { Stack } from "../ui/Avatar";
import { joinedKinds } from "./AgentRow";
import { LABEL } from "./SessionBar";
import { IconMore } from "../ui/icons";

type Props = {
  group: Group;
  title: string;
  memberCount: number;
  leader?: string;
  onPickWorkspace: () => void;
  onSearch: () => void;
  searching: boolean;
  onOpenMembers: () => void;
  onRename: (name: string) => void;
  onDelete: () => void;
};

export default function GroupHeader({
  group,
  title,
  memberCount,
  leader,
  onPickWorkspace,
  onOpenMembers, onSearch, searching,
  onRename,
  onDelete,
}: Props) {
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState(title);
  const [menu, setMenu] = useState(false);
  const [confirming, setConfirming] = useState(false);

  function commit() {
    setRenaming(false);
    if (name.trim() !== title) onRename(name);
  }

  return (
    <header className="chat-head">
      <div className="g-head-main">
      {renaming ? (
        <input
          className="ag-grouphead-input"
          value={name}
          autoFocus
          aria-label="群聊名称"
          onChange={(e) => setName(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") commit();
            if (e.key === "Escape") {
              setName(title);
              setRenaming(false);
            }
          }}
        />
      ) : (
        <h1 className="g-head-name" title={title}>
          {title}
        </h1>
      )}

        <button className="g-head-path" onClick={onPickWorkspace} disabled={workspaceLocked(group)}
          title={workspaceLocked(group) ? "结束当前任务后可切换工作文件夹" : group.workspace || "选择工作文件夹"}>
          {group.workspace || "选择工作文件夹"}
        </button>
      </div>
      <button type="button" className="ag-iconbtn" title="搜索聊天记录 (Ctrl+F)"
        aria-label="搜索聊天记录" aria-expanded={searching} onClick={onSearch}>
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
          <circle cx="10" cy="10" r="7" /><path d="m15 15 6 6" />
        </svg>
      </button>
      <button className="chat-head-right" onClick={onOpenMembers} aria-label="成员"
        title={leader ? `成员管理 · ${leader} 是 Leader` : "成员管理"}>
        <Stack kinds={joinedKinds(group.members)} />
        <span className="member-count">{memberCount ? `${memberCount} 位成员 · ${LABEL[group.session]}` : "添加成员"}</span>
      </button>
      <button
        type="button"
        className="ag-iconbtn"
        aria-label="更多操作"
        aria-expanded={menu}
        onClick={() => setMenu((v) => !v)}
      >
        <IconMore size={16} />
      </button>

      {menu && (
        <>
          <div className="ag-menu-backdrop" onClick={() => setMenu(false)} />
          <div className="ag-menu" role="menu">
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setName(title);
                setRenaming(true);
                setMenu(false);
              }}
            >
              重命名群聊
            </button>
            <button
              type="button"
              role="menuitem"
              className="ag-menu-danger"
              onClick={() => {
                setMenu(false);
                setConfirming(true);
              }}
            >
              删除群聊
            </button>
          </div>
        </>
      )}

      {confirming && (
        <Dialog
          isOpen
          onOpenChange={(next) => !next && setConfirming(false)}
          width={400}
        >
          <Layout
            header={
              <DialogHeader
                title="删除群聊"
                onOpenChange={() => setConfirming(false)}
                hasDivider
              />
            }
            content={
              <p style={{ margin: 0, padding: "var(--spacing-4)", lineHeight: 1.6 }}>
                「{title}」的成员关系和聊天记录都会消失。工作文件夹里的文件不受影响，但
                agent 写过的内容会留在原处。
              </p>
            }
            footer={
              <div
                style={{
                  display: "flex",
                  justifyContent: "flex-end",
                  gap: "var(--spacing-2)",
                  padding: "var(--spacing-3) var(--spacing-4)",
                }}
              >
                <Button label="取消" variant="secondary" onClick={() => setConfirming(false)} />
                <Button
                  label="删除"
                  variant="destructive"
                  onClick={() => {
                    setConfirming(false);
                    onDelete();
                  }}
                />
              </div>
            }
          />
        </Dialog>
      )}
    </header>
  );
}
