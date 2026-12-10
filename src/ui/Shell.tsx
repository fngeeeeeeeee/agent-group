import type { ReactNode } from "react";

type Props = {
  top: ReactNode;
  left: ReactNode;
  main: ReactNode;
  right: ReactNode;
  dock: ReactNode;
};

export default function Shell({ top, left, main, right, dock }: Props) {
  return (
    <div className="ag-shell">
      {top}
      <div className="ag-body">
        <aside className="ag-col ag-col--groups">{left}</aside>
        <main className="ag-col ag-main">{main}</main>
        <aside className="ag-col ag-col--board">{right}</aside>
      </div>
      {dock}
    </div>
  );
}
