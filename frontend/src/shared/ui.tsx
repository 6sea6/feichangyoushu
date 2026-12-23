import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { ArrowRight, BookOpen, Check, ChevronLeft, ChevronRight, ListChecks } from "lucide-react";
import type { Question } from "./types";

export const QUESTION_PAGE_SIZE = 16;

export const cx = (...v: (string | false | undefined)[]) => v.filter(Boolean).join(" ");

export function Button({
  children,
  onClick,
  className = "",
  disabled = false,
  type = "button",
}: {
  children: ReactNode;
  onClick?: () => void;
  className?: string;
  disabled?: boolean;
  type?: "button" | "submit";
}) {
  return (
    <button type={type} className={"btn " + className} onClick={onClick} disabled={disabled}>
      {children}
    </button>
  );
}

export function Empty({
  title,
  detail,
  icon = <BookOpen size={30} />,
}: {
  title: string;
  detail: string;
  icon?: ReactNode;
}) {
  return (
    <div className="empty">
      {icon}
      <h3>{title}</h3>
      <p>{detail}</p>
    </div>
  );
}

export function Field({
  label,
  children,
  hint,
}: {
  label: string;
  children: ReactNode;
  hint?: string;
}) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}

export function Select({
  value,
  onChange,
  options,
  placeholder,
}: {
  value: string;
  onChange: (v: string) => void;
  options: string[];
  placeholder: string;
}) {
  return (
    <select aria-label={placeholder} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">{placeholder}</option>
      {options.filter(Boolean).map((v) => (
        <option key={v} value={v}>
          {v}
        </option>
      ))}
    </select>
  );
}

export function Tags({ values }: { values?: string[] }) {
  return (
    <span className="tags">
      {(values || []).map((v, i) => (
        <span className="tag" key={v + i}>
          {v}
        </span>
      ))}
    </span>
  );
}

export const difficultyName = (v: number) =>
  ({ 1: "基础", 2: "较易", 3: "中等", 4: "提高", 5: "综合" })[v] || "未标注";

export function QuestionCardHeader({
  question,
  selection,
  source,
  onPractice,
  onOpen,
}: {
  question: Question;
  selection: ReactNode;
  source: string;
  onPractice: () => void;
  onOpen: () => void;
}) {
  return (
    <div className="question-card-top">
      {selection}
      <span className="question-id">NO. {String(question.id).padStart(4, "0")}</span>
      <span className="question-source" title={source}>
        {source}
      </span>
      <div className="question-card-actions">
        <button type="button" className="question-open" aria-haspopup="dialog" onClick={onPractice}>
          <ListChecks size={14} /> 相似练习
        </button>
        {question.reviewed && (
          <span className="reviewed">
            <Check size={12} /> 已核对
          </span>
        )}
        <span className={cx("difficulty", question.difficulty >= 4 && "hard")}>
          {difficultyName(question.difficulty)}
        </span>
        <button className="question-open" onClick={onOpen}>
          查看题目 <ArrowRight size={14} />
        </button>
      </div>
    </div>
  );
}

/** Keeps the typed text (including a trailing comma) and reports the parsed list. */
export function ListInput({
  values,
  onChange,
}: {
  values: string[];
  onChange: (values: string[]) => void;
}) {
  const parse = (text: string) =>
    text
      .split(/[,，、]/)
      .map((v) => v.trim())
      .filter(Boolean);
  const [text, setText] = useState(() => values.join("，"));
  const composingRef = useRef(false);
  useEffect(() => {
    if (composingRef.current) return;
    setText((current) =>
      parse(current).join("\u0000") === values.join("\u0000") ? current : values.join("，"),
    );
  }, [values]);
  return (
    <input
      value={text}
      onCompositionStart={() => {
        composingRef.current = true;
      }}
      onCompositionEnd={(e) => {
        composingRef.current = false;
        const next = e.currentTarget.value;
        setText(next);
        onChange(parse(next));
      }}
      onChange={(e) => {
        const next = e.target.value;
        setText(next);
        if (!composingRef.current) onChange(parse(next));
      }}
      onBlur={() => setText(values.join("，"))}
    />
  );
}

export function QuestionRangePagination({
  label,
  page,
  total,
  onChange,
}: {
  label: string;
  page: number;
  total: number;
  onChange: (page: number) => void;
}) {
  const pages = Math.ceil(total / QUESTION_PAGE_SIZE);
  if (pages <= 1) return null;
  return (
    <nav className="pagination catalog-pagination" aria-label={label + "分页"}>
      <span>
        {label}第 {(page - 1) * QUESTION_PAGE_SIZE + 1}–{Math.min(page * QUESTION_PAGE_SIZE, total)}
        {" 题 · 共 "}
        {total} 题
      </span>
      <div>
        <button
          aria-label={label + "上一页"}
          disabled={page <= 1}
          onClick={() => onChange(page - 1)}
        >
          <ChevronLeft size={17} />
        </button>
        <span>
          {page} / {pages}
        </span>
        <button
          aria-label={label + "下一页"}
          disabled={page >= pages}
          onClick={() => onChange(page + 1)}
        >
          <ChevronRight size={17} />
        </button>
      </div>
    </nav>
  );
}
