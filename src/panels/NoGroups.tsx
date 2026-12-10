import { Button } from "@astryxdesign/core/Button";
import { IconPlus } from "../ui/icons";

type Props = {
  onCreate: () => void;
  error: string | null;
};

const STEPS = [
  "点「发起群聊」，勾选要进群的 agent",
  "指定一位 Leader，由它决定谁先动手",
  "给这个群选一个工作文件夹",
  "在下面说一句目标，群聊就开始运转",
];

export default function NoGroups({ onCreate, error }: Props) {
  return (
    <div className="ag-empty">
      <h2 className="ag-empty-title">先拉个群</h2>
      <p className="ag-empty-lede">
        你当群主，Leader 负责派活，成员在自己的回合里改文件、跑测试、回来汇报。每个群有自己的成员和工作文件夹。
      </p>

      <Button label="发起群聊" variant="primary" icon={<IconPlus size={15} />} onClick={onCreate} />

      <ol className="ag-empty-steps">
        {STEPS.map((text, i) => (
          <li key={text}>
            <span>{String(i + 1).padStart(2, "0")}</span>
            <span>{text}</span>
          </li>
        ))}
      </ol>

      {error && (
        <p
          style={{
            marginTop: "var(--spacing-4)",
            fontSize: "var(--font-size-xs)",
            color: "var(--color-text-error)",
          }}
        >
          {error}
        </p>
      )}
    </div>
  );
}
