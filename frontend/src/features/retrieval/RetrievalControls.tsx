import { useEffect, useState } from "react";
import { commands, onQuestionsChanged } from "../../service";
import { Button } from "../../shared/ui";
import { Preview } from "../../components/Preview";
import type { Question } from "../../shared/types";
import type { RetrievalInfo, RetrievalPreview } from "../../shared/retrievalTypes";

const sidecarStatusLabels: Record<string, string> = {
  usable: "可用",
  needs_review: "待复核",
  abstained: "拒答",
  unchanged: "内容一致",
  conflict: "版本冲突",
};

const draftStateLabels: Record<string, string> = {
  pending: "待教师审核",
  blocked: "校验未通过，暂不展示",
  stale: "正文或题图已变化，草稿已过期",
  rejected: "教师已隐藏",
  adopted: "已采纳为正式答案",
};

export function RetrievalImport() {
  const [preview, setPreview] = useState<RetrievalPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");

  async function select() {
    setBusy(true);
    setPreview(null);
    setMessage("");
    setError("");
    try {
      setPreview(await commands.retrieval_preview());
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    if (!preview) return;
    setBusy(true);
    setError("");
    try {
      const r = await commands.retrieval_apply({
        sidecar: preview.sidecar,
        token: preview.plan.token,
      });
      setMessage(`已导入 ${r.applied} 题，${r.unchanged} 题内容一致。正式答案保持原样。`);
      setPreview(null);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <details className="retrieval-import">
      <summary>导入离线检索描述与 AI 参考解析</summary>
      <div className="retrieval-import-body">
        <p className="muted">
          正式答案、待审解析与推荐依据分别保存。冲突需重新制包或核对后再导入。
        </p>
        <div className="retrieval-import-actions">
          <Button disabled={busy} onClick={() => void select()}>
            选择检索描述文件
          </Button>
        </div>
        {preview && (
          <>
            <p>
              {preview.plan.items.length} 题；{preview.plan.conflicts} 项冲突
            </p>
            <ul className="retrieval-preview-list">
              {preview.plan.items.map((i) => (
                <li key={i.source_key}>
                  题 {i.id}：{sidecarStatusLabels[i.status] || i.status}
                  {i.has_draft ? " · 含 AI 解析草稿" : ""}
                  {i.draft_summary && <blockquote>{i.draft_summary}</blockquote>}
                  {i.reasons.length ? ` · ${i.reasons.join("；")}` : ""}
                </li>
              ))}
            </ul>
            <div className="retrieval-import-actions">
              <Button
                className="primary"
                disabled={busy || preview.plan.conflicts > 0}
                onClick={() => void apply()}
              >
                确认导入
              </Button>
              <Button disabled={busy} onClick={() => setPreview(null)}>
                取消
              </Button>
            </div>
          </>
        )}
        {error && (
          <p role="alert" className="error-panel">
            {error}
          </p>
        )}
        {message && (
          <p role="status" className="curriculum-status">
            {message}
          </p>
        )}
      </div>
    </details>
  );
}

export function SolutionDraftPanel({
  question,
  onSaved,
  disabled = false,
}: {
  question: Question;
  onSaved: (q: Question) => void;
  disabled?: boolean;
}) {
  const [info, setInfo] = useState<RetrievalInfo | null>(null);
  const [html, setHtml] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [refresh, setRefresh] = useState(0);

  useEffect(
    () =>
      onQuestionsChanged((c) => {
        if (c.taxonomy || c.curriculum) return;
        if (!c.ids || c.ids.includes(question.id)) setRefresh((n) => n + 1);
      }),
    [question.id],
  );

  useEffect(() => {
    const controller = new AbortController();
    setError("");
    commands.retrieval_question({ id: question.id }, controller.signal).then(
      (v) => {
        if (controller.signal.aborted) return;
        setInfo(v);
        setHtml(v.draft?.draft.html || "");
      },
      (e: Error) => {
        if (!controller.signal.aborted) setError(e.message);
      },
    );
    return () => controller.abort();
  }, [question.id, question.revision, refresh]);

  async function review(action: "adopt" | "reject") {
    if (!info?.draft) return;
    setBusy(true);
    setError("");
    try {
      await commands.solution_review({
        request: {
          id: info.id,
          source_key: info.source_key,
          expected_revision: info.expected_revision,
          content_digest: info.content_digest,
          profile_revision: info.draft.profile_revision,
          action,
          html: action === "adopt" ? html : null,
        },
      });
      const q = await commands.question_get({ id: question.id });
      onSaved(q);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  if (!info?.draft && !error) return null;
  const pending = info?.draft?.state === "pending";
  return (
    <section className="answer-preview" aria-label="AI解析审核">
      <h4>AI 参考解析</h4>
      {disabled && <p>请先保存或撤销当前题目修改，再审核解析。</p>}
      {error && (
        <p role="alert" className="error-panel">
          {error}
        </p>
      )}
      {info?.draft && (
        <>
          <p>{draftStateLabels[info.draft.state] || info.draft.state}</p>
          {pending && (
            <>
              <p>
                教师版仅在没有正式答案时显示此解析，并附带【AI参考解析（待教师审核）】；学生版不显示答案。
              </p>
              {!question.answer_html?.trim() && (
                <Preview
                  html={info.teacher_answer_html || ""}
                  answer
                  title="教师版待审解析预览"
                />
              )}
              <details>
                <summary>编辑后审核采纳</summary>
                <textarea
                  aria-label="AI解析HTML"
                  rows={8}
                  value={html}
                  onChange={(e) => setHtml(e.target.value)}
                />
                <Preview html={html} answer title="编辑后的解析" />
              </details>
              <div className="curriculum-question-actions">
                <Button
                  className="primary"
                  disabled={disabled || busy || !!question.answer_html?.trim() || !html.trim()}
                  onClick={() => void review("adopt")}
                >
                  审核采纳（去掉 AI 备注）
                </Button>
                <Button disabled={disabled || busy} onClick={() => void review("reject")}>
                  拒绝并隐藏
                </Button>
              </div>
            </>
          )}
        </>
      )}
    </section>
  );
}

export function RecommendationFeedbackButtons({
  original,
  candidate,
  originalScope = "整题",
  candidateScope = "整题",
}: {
  original: number;
  candidate: number;
  originalScope?: string;
  candidateScope?: string;
}) {
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [scope, setScope] = useState(originalScope);
  const [otherScope, setOtherScope] = useState(candidateScope);
  const [parts, setParts] = useState(false);

  useEffect(() => {
    setMessage("");
    setError("");
    setParts(false);
    setScope(originalScope);
    setOtherScope(candidateScope);
  }, [original, candidate, originalScope, candidateScope]);

  async function save(verdict: "pair" | "part" | "reject") {
    setBusy(true);
    setMessage("");
    setError("");
    try {
      const [a, b] = await Promise.all([
        commands.retrieval_question({ id: original }),
        commands.retrieval_question({ id: candidate }),
      ]);
      await commands.recommendation_feedback({
        request: {
          original,
          candidate,
          original_digest: a.content_digest,
          candidate_digest: b.content_digest,
          original_scope: verdict === "part" ? scope : originalScope,
          candidate_scope: verdict === "part" ? otherScope : candidateScope,
          verdict,
        },
      });
      setMessage("已保存教师纠偏");
      setParts(false);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="practice-actions" onClick={(e) => e.stopPropagation()}>
      <Button disabled={busy} onClick={() => void save("pair")}>
        能配练
      </Button>
      <Button disabled={busy} onClick={() => setParts(!parts)}>
        仅某问
      </Button>
      <Button disabled={busy} onClick={() => void save("reject")}>
        不相同
      </Button>
      {parts && (
        <div className="practice-inline-scopes">
          <label>
            原题作用域
            <input
              value={scope}
              placeholder="第（1）问"
              onChange={(e) => setScope(e.target.value)}
            />
          </label>
          <label>
            配题作用域
            <input
              value={otherScope}
              placeholder="第（1）问"
              onChange={(e) => setOtherScope(e.target.value)}
            />
          </label>
          <Button className="primary" disabled={busy} onClick={() => void save("part")}>
            保存分问关系
          </Button>
        </div>
      )}
      {message && <span role="status">{message}</span>}
      {error && <span role="alert">{error}</span>}
    </div>
  );
}

export function RelatedPractice({
  id,
  onOpen,
  references,
}: {
  id: number;
  onOpen: (id: number) => void;
  references?: Question[];
}) {
  const [open, setOpen] = useState(false);
  const [fetched, setFetched] = useState<Question[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);
  const supplied = references !== undefined;

  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.curriculum || change.recommendations) return;
        if (!change.ids || change.ids.includes(id)) setRefresh((n) => n + 1);
      }),
    [id],
  );

  useEffect(() => {
    setFetched(null);
    setError("");
    if (!open || supplied) {
      setLoading(false);
      return;
    }
    const controller = new AbortController();
    setLoading(true);
    commands.recommendations_list({ questionId: id, limit: 12 }, controller.signal).then(
      (r) => {
        if (!controller.signal.aborted) {
          setFetched(r.references || []);
          setLoading(false);
        }
      },
      (e: Error) => {
        if (!controller.signal.aborted) {
          setError(e.message);
          setLoading(false);
        }
      },
    );
    return () => controller.abort();
  }, [id, open, refresh, supplied]);

  const items = supplied ? references : fetched;

  return (
    <details
      className="curriculum-browse"
      open={open}
      onToggle={(e) => setOpen(e.currentTarget.open)}
    >
      <summary>主动查看相关步骤练习（整题可能不同）</summary>
      {open && (
        <div className="curriculum-browse-body">
          {loading && <p role="status">正在读取相关步骤练习…</p>}
          {error && (
            <p role="alert" className="error-panel">
              {error}
            </p>
          )}
          {items?.map((q) => (
            <article key={q.id} className="practice-candidate">
              <p>
                {q.original_scope} → {q.candidate_scope}：{q.recommendation_reason}
              </p>
              <Button onClick={() => onOpen(q.id)}>查看题 {q.id}</Button>
              <RecommendationFeedbackButtons
                original={id}
                candidate={q.id}
                originalScope={q.original_scope}
                candidateScope={q.candidate_scope}
              />
            </article>
          ))}
          {!loading && items?.length === 0 && <p>暂无经检验的相关步骤描述。</p>}
        </div>
      )}
    </details>
  );
}

export function TeacherAnswerPreview({ id }: { id: number }) {
  const [open, setOpen] = useState(false);
  const [html, setHtml] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [refresh, setRefresh] = useState(0);

  useEffect(
    () =>
      onQuestionsChanged((c) => {
        if (c.taxonomy || c.curriculum) return;
        if (!c.ids || c.ids.includes(id)) setRefresh((n) => n + 1);
      }),
    [id],
  );

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setHtml(null);
    setError("");
    setLoading(true);
    commands.retrieval_question({ id }, controller.signal).then(
      (r) => {
        if (!controller.signal.aborted) {
          setHtml(r.teacher_answer_html || "");
          setLoading(false);
        }
      },
      (e: Error) => {
        if (!controller.signal.aborted) {
          setError(e.message);
          setLoading(false);
        }
      },
    );
    return () => controller.abort();
  }, [id, open, refresh]);

  return (
    <details open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>展开教师参考解析</summary>
      {open && (
        <>
          {loading && <p role="status">正在读取教师参考解析…</p>}
          {error && (
            <p role="alert" className="error-panel">
              {error}
            </p>
          )}
          {html && <Preview html={html} answer title="教师参考解析预览" />}
          {!loading && html === "" && <p>暂无可展示解析，过期或待复核草稿不展示。</p>}
        </>
      )}
    </details>
  );
}
