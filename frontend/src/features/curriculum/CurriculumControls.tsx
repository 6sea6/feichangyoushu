import { useEffect, useState } from "react";
import { commands, onQuestionsChanged } from "../../service";
import type { CurriculumNode, QuestionCurriculum } from "../../shared/curriculumTypes";
import type { Question } from "../../shared/types";
import { Button, cx } from "../../shared/ui";
import { QuestionPreview } from "../mistakes/PracticeCoverage";
import {
  buildCurriculumIndex,
  invalidateCurriculumCache,
  nodeLabel,
  useCurriculum,
  useCurriculumIndex,
} from "./curriculumCache";
import "./curriculum.css";

export { buildCurriculumIndex, invalidateCurriculumCache, nodeLabel, useCurriculum, useCurriculumIndex };

export function CurriculumPicker({
  nodes,
  value,
  onChange,
  disabled = false,
  label = "教材内容",
  showLabel = false,
  compact = false,
}: {
  nodes: CurriculumNode[];
  value: string;
  onChange: (id: string) => void;
  disabled?: boolean;
  label?: string;
  showLabel?: boolean;
  compact?: boolean;
}) {
  const index = useCurriculumIndex(nodes);
  const path = index.pathOf(value);
  const levels = [index.editionId, ...path.map((n) => n.id)].filter(Boolean) as string[];

  return (
    <div
      className={cx("curriculum-selects", compact && "compact", showLabel && "with-label")}
      role="group"
      aria-label={label}
    >
      {showLabel && <span className="curriculum-picker-label">{label}</span>}
      {levels.map((parent, i) => {
        const children = index.childrenByParent.get(parent) ?? [];
        if (!children.length) return null;
        return (
          <select
            key={parent}
            aria-label={`${label}第${i + 1}级`}
            disabled={disabled}
            value={path[i]?.id ?? ""}
            onChange={(e) => onChange(e.target.value || (i ? parent : ""))}
          >
            <option value="">{i ? "本级全部内容" : "全部册次"}</option>
            {children.map((n) => (
              <option key={n.id} value={n.id}>
                {nodeLabel(n)}
              </option>
            ))}
          </select>
        );
      })}
    </div>
  );
}

const originNames: Record<string, string> = {
  lesson_inherited: "课时自然归位",
  lesson_confirmed: "课时已确认归位",
  retrieval_v2: "V2自动归位",
  chapter_range: "仅章范围，待细分",
  question_explicit: "单题明确归位",
};

export function PlacementText({
  info,
  nodes,
}: {
  info: QuestionCurriculum;
  nodes: CurriculumNode[];
}) {
  const index = useCurriculumIndex(nodes);
  if (!info.placements.length) {
    return (
      <div className="placement-list">
        <span className="placement-chip origin-unassigned">待归位：尚无明确教材归属</span>
      </div>
    );
  }
  if (!nodes.length) {
    return <p className="muted">正在读取教材路径…</p>;
  }
  return (
    <div className="placement-list">
      {info.placements.map((p, idx) => {
        const pathText = index.fullPathLabel(p.node_id);
        const originLabel = originNames[p.origin] ?? p.origin;
        return (
          <span key={`${p.scope}:${p.node_id}:${idx}`} className={cx("placement-chip", `origin-${p.origin}`)}>
            <b>{p.scope}</b>
            <span className="placement-path">{pathText}</span>
            <small>（{originLabel}）</small>
          </span>
        );
      })}
    </div>
  );
}

export function QuestionPlacement({ id }: { id: number }) {
  const { nodes, error: treeError, retry: retryTree } = useCurriculum();
  const index = useCurriculumIndex(nodes);
  const [open, setOpen] = useState(false);
  const [info, setInfo] = useState<QuestionCurriculum>();
  const [node, setNode] = useState("");
  const [scope, setScope] = useState("整题");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    setInfo(undefined);
    setNode("");
    setScope("整题");
    setError("");
    setMessage("");
  }, [id]);

  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.recommendations) return;
        if (!change.ids || change.ids.includes(id)) setRefresh((n) => n + 1);
      }),
    [id],
  );

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setLoading(true);
    commands.curriculum_question({ id }, controller.signal).then(
      (value) => {
        if (controller.signal.aborted) return;
        setInfo(value);
        setError("");
        setLoading(false);
      },
      (err: Error) => {
        if (controller.signal.aborted) return;
        setError(err.message);
        setLoading(false);
      },
    );
    return () => controller.abort();
  }, [id, open, refresh]);

  const valid = index.isSelectableTarget(node);
  const selectedIsVolume = Boolean(node && !valid);

  async function apply(reset = false) {
    if (!info) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await commands.curriculum_place({
        request: {
          targets: [
            {
              id,
              source_key: info.source_key,
              expected_revision: info.question_revision,
              expected_binding_revision: info.binding_revision,
            },
          ],
          scope,
          node_ids: reset ? [] : [node],
          reset,
        },
      });
      setMessage(
        reset
          ? scope === "整题"
            ? "已恢复整题的课时继承归位。"
            : `已清除「${scope}」的单问归位。`
          : `已保存「${scope}」的教材归属。`,
      );
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <details
      className="curriculum-question"
      open={open}
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>教材归属（独立保存）</summary>
      {open && (
        <div className="curriculum-question-body">
          {loading && !info && <p role="status" className="muted">正在读取教材归属…</p>}
          {info && <PlacementText info={info} nodes={nodes} />}
          <CurriculumPicker
            nodes={nodes}
            value={node}
            onChange={(v) => {
              setNode(v);
              setMessage("");
            }}
            disabled={busy}
            label="教材内容"
            showLabel
          />
          {selectedIsVolume && (
            <p className="muted">请选择到具体章、节或实践活动节点（不可直接归位到册次）。</p>
          )}
          <div className="curriculum-question-actions">
            <label className="curriculum-scope-field">
              <span>归位范围</span>
              <select value={scope} onChange={(e) => setScope(e.target.value)} disabled={busy}>
                <option>整题</option>
                {info?.scopes
                  .filter((s) => s !== "整题")
                  .map((s) => (
                    <option key={s}>{s}</option>
                  ))}
              </select>
            </label>
            <Button className="primary" disabled={busy || !info || !valid} onClick={() => void apply(false)}>
              保存教材归属
            </Button>
            <Button disabled={busy || !info} onClick={() => void apply(true)}>
              {scope === "整题" ? "恢复课时继承" : `清除「${scope}」归位`}
            </Button>
          </div>
          {message && (
            <p role="status" className="curriculum-status">
              {message}
            </p>
          )}
          {(error || treeError) && (
            <p role="alert" className="error-panel">
              {error || treeError}{" "}
              {treeError && <Button onClick={retryTree}>重试目录</Button>}
            </p>
          )}
        </div>
      )}
    </details>
  );
}

export function CurriculumBrowse({
  id,
  onOpen,
  onAdd,
  selected = [],
}: {
  id: number;
  onOpen: (id: number) => void;
  onAdd?: (id: number) => void;
  selected?: number[];
}) {
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<Question[]>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(() => {
    setItems(undefined);
    setError("");
    setBusy(false);
  }, [id]);

  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.recommendations) return;
        if (!change.ids || change.ids.includes(id)) {
          setItems(undefined);
          setRefresh((n) => n + 1);
        }
      }),
    [id],
  );

  useEffect(() => {
    if (!open || items !== undefined) return;
    const controller = new AbortController();
    setBusy(true);
    setError("");
    commands.curriculum_browse({ id, limit: 20 }, controller.signal).then(
      (result) => {
        if (controller.signal.aborted) return;
        setItems(result.items);
        setBusy(false);
      },
      (err: Error) => {
        if (controller.signal.aborted) return;
        setError(err.message);
        setBusy(false);
      },
    );
    return () => controller.abort();
  }, [id, open, items, refresh]);

  const reload = () => {
    setItems(undefined);
    setRefresh((n) => n + 1);
  };

  return (
    <details
      className="curriculum-browse"
      open={open}
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>主动浏览同教材内容（不保证同类）</summary>
      {open && (
        <div className="curriculum-browse-body">
          <p className="muted">这里只表示教材范围相同，不作为可靠相似练习。</p>
          {busy && <p role="status">正在读取教材范围…</p>}
          {error && (
            <p role="alert" className="error-panel">
              {error} <Button onClick={reload}>重试</Button>
            </p>
          )}
          {!busy && !error && items?.length === 0 && <p>尚无同教材内容，可先为题目归位。</p>}
          {items?.map((q) => {
            const inBasket = selected.includes(q.id);
            return (
              <article key={q.id} className="practice-candidate">
                <header>
                  <strong>题 {q.id}</strong>
                  {[q.chapter, q.lesson].filter(Boolean).length > 0 && (
                    <small className="muted">{[q.chapter, q.lesson].filter(Boolean).join(" / ")}</small>
                  )}
                </header>
                {q.plain_text && <p className="curriculum-snippet">{q.plain_text.slice(0, 140)}</p>}
                <QuestionPreview question={q} label={`题 ${q.id}`} />
                <div className="practice-actions">
                  <Button onClick={() => onOpen(q.id)}>查看题目</Button>
                  {onAdd && (
                    <Button disabled={inBasket} onClick={() => onAdd(q.id)}>
                      {inBasket ? "已入题篮" : "加入题篮"}
                    </Button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}
    </details>
  );
}
