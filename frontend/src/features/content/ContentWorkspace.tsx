import { usePreviewSession } from "../../usePreviewSession";
import { commands } from "../../service";
import { useEffect, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Download, FileUp, LoaderCircle, Save } from "lucide-react";
import type { ContentFields, ContentQuestion, ContentPreview } from "../../shared/types";
import { Button } from "../../shared/ui";
import { Preview } from "../../components/Preview";
import { downloadTemplate } from "./downloadTemplate";

const contentLabels: Record<keyof ContentFields, string> = {
  knowledge: "知识点",
  methods: "方法",
  difficulty: "难度",
  answer_html: "答案",
  latex: "LaTeX",
  notes: "备注",
};

const reviewPageSize = 20;

const minuteMs = 60_000;

function PreviewCountdown({ expires, expired }: { expires: number; expired: boolean }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (expired) return;
    let timer: number;
    const tick = () => {
      const current = Date.now();
      setNow(current);
      const remaining = expires - current;
      if (remaining > minuteMs) {
        timer = window.setTimeout(tick, remaining % minuteMs || minuteMs);
      }
    };
    tick();
    return () => window.clearTimeout(timer);
  }, [expires, expired]);
  return (
    <p>
      {expired
        ? "预览已过期，请重新选择文件"
        : `有效期剩余 ${Math.max(0, Math.ceil((expires - now) / minuteMs))} 分钟；服务重启后失效`}
    </p>
  );
}

function ContentReviewRow({
  question: q,
  checked,
  disabled,
  onCheck,
}: {
  question: ContentQuestion;
  checked: boolean;
  disabled: boolean;
  onCheck: (id: number, checked: boolean) => void;
}) {
  const [showStem, setShowStem] = useState(false);
  const value = (v: ContentFields[keyof ContentFields]) =>
    (Array.isArray(v) ? v.join("、") : String(v)) || "（空）";
  return (
    <article className="panel compact content-review">
      <h3>题 {q.id}</h3>
      <p className="muted">
        版本 {q.expected_revision}
        {" · "}
        {q.changed_fields.length
          ? `改动：${q.changed_fields.map((k) => contentLabels[k]).join("、")}`
          : "填写字段没有变化"}
      </p>
      <details onToggle={(e) => setShowStem(e.currentTarget.open)}>
        <summary>对照原题、图片与续页</summary>
        {showStem && <Preview title={`题${q.id}原题对照`} html={q.stem_html} height={320} />}
      </details>
      <div className="content-comparison-scroll">
        <table className="content-comparison">
          <thead>
            <tr>
              <th>字段</th>
              <th>当前内容</th>
              <th>填写后内容</th>
            </tr>
          </thead>
          <tbody>
            {(Object.keys(contentLabels) as (keyof ContentFields)[])
              .filter((k) => k !== "answer_html")
              .map((k) => (
                <tr key={k} className={q.changed_fields.includes(k) ? "changed" : ""}>
                  <th>
                    {contentLabels[k]}
                    {q.changed_fields.includes(k) && <small>已改动</small>}
                  </th>
                  <td>
                    <pre>{value(q.before[k])}</pre>
                  </td>
                  <td>
                    <pre>{value(q.after[k])}</pre>
                  </td>
                </tr>
              ))}
          </tbody>
        </table>
      </div>
      <div className="content-answer-comparison">
        <div>
          <h4>当前答案</h4>
          <Preview title={`题${q.id}当前答案`} html={q.before.answer_html} height={200} />
        </div>
        <div>
          <h4>填写后答案 {q.answer_changed && <span className="tag amber-tag">已改动</span>}</h4>
          <Preview title={`题${q.id}填写后答案`} html={q.after.answer_html} height={200} />
        </div>
      </div>
      <details>
        <summary>查看答案 HTML 原文</summary>
        <div className="content-answer-comparison">
          <pre>{q.before.answer_html || "（空）"}</pre>
          <pre>{q.after.answer_html || "（空）"}</pre>
        </div>
      </details>
      <div className="content-confirmations">
        <label className="check-label">
          <input
            disabled={disabled}
            type="checkbox"
            checked={checked}
            onChange={(e) => onCheck(q.id, e.target.checked)}
          />
          {" 已逐题核对题 "}
          {q.id} 的填写内容，确认保存
        </label>
      </div>
    </article>
  );
}

export function ContentWorkspace({
  selected,
  toast,
}: {
  selected: number[];
  toast: (m: string, e?: boolean) => void;
}) {
  const [preview, setPreview] = useState<(ContentPreview & { expires: number }) | null>(null);
  const [reviewed, setReviewed] = useState<Set<number>>(() => new Set());
  const [page, setPage] = useState(1);
  const [expired, setExpired] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const session = usePreviewSession(commands.content_cancel);
  const clearPreview = () => {
    session.release();
    setPreview(null);
    setReviewed(new Set());
    setPage(1);
    setExpired(false);
  };
  useEffect(() => {
    if (!preview) return;
    const timer = window.setTimeout(
      () => setExpired(true),
      Math.max(0, preview.expires - Date.now()),
    );
    return () => window.clearTimeout(timer);
  }, [preview]);
  const upload = async () => {
    const request = session.begin();
    setBusy(true);
    setError("");
    try {
      const next = await commands.content_preview();
      if (!session.accept(request, next?.preview_id) || !next) return;
      setReviewed(new Set());
      setPage(1);
      setPreview({ ...next, expires: Date.now() + next.expires_in * 1000 });
      setExpired(next.expires_in <= 0);
      toast("校验通过，题库尚未修改，请逐题核对");
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  const apply = async () => {
    if (!preview || reviewed.size !== preview.count) return;
    if (Date.now() >= preview.expires) {
      setExpired(true);
      return;
    }
    const request = session.begin();
    setBusy(true);
    setError("");
    try {
      const result = await commands.content_apply({
        patch: {
          preview_id: preview.preview_id,
          reviewed_ids: [...reviewed],
          answer_reviewed_ids: [],
        },
      });
      if (!session.current(request)) return;
      session.consume();
      setPreview(null);
      setReviewed(new Set());
      toast(`已人工确认并保存 ${result.updated} 道题目`);
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  const toggle = (id: number, checked: boolean) =>
    setReviewed((current) => {
      const next = new Set(current);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  const totalPages = Math.ceil((preview?.questions.length ?? 0) / reviewPageSize);
  const changePage = (next: number) => {
    setPage(next);
    heading.current?.focus();
    heading.current?.scrollIntoView({ block: "start" });
  };
  return (
    <>
      <div className="page-heading">
        <div>
          <div className="eyebrow">LOCAL CONTENT FILES</div>
          <h1>
            把题目内容，填写完整<span className="heading-dot">.</span>
          </h1>
          <p>导出已有题的 JSON，交给外部 AI 按项目说明填写，再选择填写结果，逐题核对并保存。</p>
        </div>
      </div>
      <div className="content-file-layout">
        <section className="panel compact">
          <h2>1. 导出待填写模板</h2>
          <p className="muted">
            题篮中有 {selected.length} 道题。可导出题篮中的题目，或在题目详情导出单题。
          </p>
          <div className="detail-buttons">
            <Button
              disabled={busy || !selected.length}
              onClick={() => downloadTemplate(selected, toast)}
            >
              <Download size={16} /> 导出题篮题目 JSON
            </Button>
            <Button disabled={busy} onClick={() => downloadTemplate(undefined, toast)}>
              <Download size={16} /> 导出全部题 JSON
            </Button>
          </div>
          <p className="help-text">
            将导出的 JSON 交给外部 AI
            按项目填写说明处理，再选择填写结果逐题核对。程序只处理你手动选择的文件。
          </p>
        </section>
        <section className="panel compact">
          <h2>2. 选择填写结果</h2>
          <Button className="primary" disabled={busy} onClick={upload}>
            {busy ? <LoaderCircle size={16} className="spin" /> : <FileUp size={16} />}
            {" 选择填写结果并预览"}
          </Button>
          <p className="help-text">
            最大 16MB；只允许更新已有题目的填写字段。预览不写入题库。题干、图片、原题 ID
            与来源保持导出时的内容；有错误时整个文件拒绝导入。
          </p>
        </section>
      </div>
      {error && (
        <div className="error-panel content-error" role="alert">
          {error}
        </div>
      )}
      {preview && (
        <>
          <div className="list-heading">
            <h2 ref={heading} tabIndex={-1}>
              3. 逐题核对 <span>{preview.count}</span>
            </h2>
            <PreviewCountdown
              key={preview.preview_id}
              expires={preview.expires}
              expired={expired}
            />
          </div>
          <div className="content-review-list" key={preview.preview_id}>
            {preview.questions
              .slice((page - 1) * reviewPageSize, page * reviewPageSize)
              .map((q) => (
                <ContentReviewRow
                  key={q.id}
                  question={q}
                  checked={reviewed.has(q.id)}
                  disabled={busy || expired}
                  onCheck={toggle}
                />
              ))}
          </div>
          {totalPages > 1 && (
            <nav className="pagination" aria-label="核对题目分页">
              <span>
                第 {page} / {totalPages} 页
              </span>
              <div className="page-controls">
                <button
                  type="button"
                  aria-label="上一页"
                  disabled={page <= 1}
                  onClick={() => changePage(page - 1)}
                >
                  <ChevronLeft size={17} />
                </button>
                <button
                  type="button"
                  aria-label="下一页"
                  disabled={page >= totalPages}
                  onClick={() => changePage(page + 1)}
                >
                  <ChevronRight size={17} />
                </button>
              </div>
            </nav>
          )}
          <div className="content-save panel compact">
            <p>
              已确认 {reviewed.size} / {preview.count} 道题。所有题目确认后，整个批次一起保存。
            </p>
            <Button
              className="primary"
              disabled={busy || expired || reviewed.size !== preview.count}
              onClick={apply}
            >
              {busy ? <LoaderCircle size={17} className="spin" /> : <Save size={17} />}
              {" 确认并保存填写内容"}
            </Button>
            <Button disabled={busy} onClick={clearPreview}>
              放弃本次预览
            </Button>
          </div>
        </>
      )}
    </>
  );
}
