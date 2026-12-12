import { useState } from "react";
import { Button } from "@astryxdesign/core/Button";
import { Dialog, DialogHeader } from "@astryxdesign/core/Dialog";
import { Layout } from "@astryxdesign/core/Layout";
import { AGENTS, workspaceLocked } from "../types";
import type { AgentKind, Group } from "../types";
import { IconFolder, IconMore, IconUsers } from "../ui/icons";

type Props = {
  group: Group;
  title: string;
  memberCount: number;
  leader?: AgentKind;
  onPickWorkspace: () => void;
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
  onOpenMembers,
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
    <header className="ag-grouphead">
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
        <h1 className="ag-grouphead-title" title={title}>
          {title}
        </h1>
      )}

      <span className="ag-grouphead-meta">
        {memberCount > 0 ? `${memberCount} 位成员` : "还没有成员"}
        {leader ? ` · ${AGENTS[leader].name} 是 Leader` : ""}
      </span>

      <div className="ag-grouphead-workspace">
        <Button
          label={group.workspace || "选择工作文件夹"}
          variant="ghost"
          size="sm"
          icon={<IconFolder size={14} />}
          onClick={onPickWorkspace}
          isDisabled={workspaceLocked(group)}
          tooltip={workspaceLocked(group) ? "结束当前任务后可切换工作文件夹" : group.workspace || "这个群的所有 agent 都在这里干活"}
        />
      </div>

      <Button
        label="成员"
        variant="secondary"
        size="sm"
        icon={<IconUsers size={14} />}
        onClick={onOpenMembers}
      />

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
