import { useRef, useState } from "react";
import { description, enabled, matches, useTerms } from "./terms";
import "./taxonomy.css";

export function TermPicker({
  values,
  facet,
  onChange,
}: {
  values: string[];
  facet: "knowledge" | "methods";
  onChange: (v: string[]) => void;
}) {
  const { terms, error, retry } = useTerms();
  const [input, setInput] = useState("");
  const [q, setQ] = useState("");
  const composingRef = useRef(false);
  const items = terms.filter(
    (t) =>
      (facet === "knowledge" ? t.kind === "topic" || t.kind === "subtopic" : t.kind === "method") &&
      enabled(t, terms) &&
      matches(t, q),
  );
  return (
    <div className="term-picker">
      <input
        aria-label="检索有效词条"
        placeholder="按名称或别名检索"
        value={input}
        onCompositionStart={() => {
          composingRef.current = true;
        }}
        onCompositionEnd={(e) => {
          composingRef.current = false;
          const next = e.currentTarget.value;
          setInput(next);
          setQ(next);
        }}
        onChange={(e) => {
          const next = e.target.value;
          setInput(next);
          if (!composingRef.current) setQ(next);
        }}
      />
      {error && (
        <p role="alert" className="error-panel">
          {error}{" "}
          <button type="button" className="btn" onClick={retry}>
            重试
          </button>
        </p>
      )}
      <div className="term-choices">
        {items.length ? (
          items.map((t) => (
            <button
              type="button"
              key={t.id}
              disabled={values.some(
                (v) => v === t.name || v === t.id || t.former_names.includes(v),
              )}
              onClick={() => onChange([...values, t.name])}
            >
              {t.name} · {description(t)}
            </button>
          ))
        ) : (
          <p className="muted">没有匹配的有效词条。</p>
        )}
      </div>
    </div>
  );
}

export function EditorTermPicker(props: Parameters<typeof TermPicker>[0]) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button
        type="button"
        className="btn"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {props.facet === "knowledge" ? "从词表选知识点" : "从词表选方法"}
      </button>
      {open && <TermPicker {...props} />}
    </div>
  );
}
