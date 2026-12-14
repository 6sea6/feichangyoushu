import type { AnswerLayout } from "./types";

export function AnswerLayoutSelect({ value, onChange }: { value: AnswerLayout; onChange: (layout: AnswerLayout) => void }) {
  return <label className="answer-layout-field">打印答案排布 <select value={value} onChange={e => onChange(e.target.value as AnswerLayout)}>
    <option value="inline_full">题下详析</option>
    <option value="end_compact">卷尾速查表 + 标准答案</option>
    <option value="end_full">卷尾详析</option>
  </select></label>;
}
