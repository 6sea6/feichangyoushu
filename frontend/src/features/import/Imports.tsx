import { usePreviewSession } from "../../usePreviewSession";
import ImportStructurePreview from "../../ImportStructurePreview";
import { commands, libraryExport, onTaskProgress, type DesktopTask } from "../../service";
import { useEffect, useRef, useState } from "react";
import { Check, Download, FileUp, LoaderCircle } from "lucide-react";
import type { PackagePreview } from "../../shared/types";
import { cx, Button } from "../../shared/ui";
import { Preview } from "../../components/Preview";

function PackageComparison({
  change,
  previewId,
}: {
  previewId?: string;
  change: PackagePreview["changes"][number];
}) {
  const [expanded, setExpanded] = useState(false);
  return (
    <details onToggle={(e) => setExpanded(e.currentTarget.open)}>
      <summary>{change.kind === "conflict" ? "对照本地与新版题目" : "预览题目"}</summary>
      {expanded && (
        <div className={cx("package-question-preview", !!change.local && "has-local")}>
          {change.local && (
            <div>
              <h4>本地版本</h4>
              <Preview
                question={change.local}
                autoHeight
                title={`${change.id ?? change.key}本地版本`}
              />
            </div>
          )}
          {change.incoming && (
            <div>
              <h4>新版题目</h4>
              <Preview
                assetPreviewId={previewId}
                question={change.incoming}
                autoHeight
                title={`${change.id ?? change.key}新版题目`}
              />
            </div>
          )}
        </div>
      )}
    </details>
  );
}

export function Imports({ toast }: { toast: (m: string, e?: boolean) => void }) {
  const [preview, setPreview] = useState<PackagePreview | null>(null);
  const [incoming, setIncoming] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [result, setResult] = useState<{ new: number; updated: number; kept_local: number } | null>(
    null,
  );
  const [exporting, setExporting] = useState(false);
  const exportLibrary = async () => {
    setExporting(true);
    try {
      const saved = await libraryExport();
      if (saved) toast(`已导出全部 ${saved.count ?? 0} 题：${saved.filename}`);
    } catch (e) {
      toast((e as Error).message, true);
    } finally {
      setExporting(false);
    }
  };
  const session = usePreviewSession(commands.package_cancel);
  const [importProgress, setImportProgress] = useState<DesktopTask | null>(null);
  const previewTask = useRef<string | null>(null);
  const previewPending = useRef(false);
  useEffect(() => {
    let disposed = false;
    let cleanup: (() => void) | undefined;
    void onTaskProgress((task) => {
      if (!disposed && previewPending.current && task.kind === "package_preview") {
        if (!previewTask.current && task.status === "queued") previewTask.current = task.task_id;
        if (previewTask.current === task.task_id) setImportProgress(task);
      }
    }).then((unlisten) => {
      if (disposed) unlisten();
      else cleanup = unlisten;
    });
    return () => {
      disposed = true;
      cleanup?.();
    };
  }, []);

  const clearPreview = () => {
    session.release();
    setPreview(null);
    setIncoming([]);
  };
  const upload = async () => {
    const request = session.begin();
    setBusy(true);
    previewPending.current = true;
    previewTask.current = null;
    setImportProgress(null);
    setError("");
    try {
      const next = await commands.package_preview();
      if (!session.accept(request, next?.preview_id) || !next) return;
      setIncoming([]);
      setResult(null);
      setPreview(next);
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) {
        previewPending.current = false;
        setBusy(false);
      }
    }
  };
  const apply = async () => {
    if (!preview) return;
    const request = session.begin();
    setBusy(true);
    setError("");
    try {
      const saved = await commands.package_apply({
        previewId: preview.preview_id,
        useIncoming: incoming,
      });
      if (!session.current(request)) return;
      setResult(saved);
      session.consume();
      setPreview(null);
      toast("数据包已导入");
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  return (
    <>
      <div className="page-heading workspace-heading">
        <h1>资料导入</h1>
      </div>
      <section className="panel package-upload">
        <h2>导入 ZIP 数据包</h2>
        <p className="muted">选择本机 ZIP 数据包，先查看目录及题目数量的变化，再确认导入。</p>
        <Button className="primary" disabled={busy} onClick={upload}>
          {busy ? <LoaderCircle size={16} className="spin" /> : <FileUp size={16} />}
          {" 选择数据包并预览"}
        </Button>
      </section>
      <section className="panel package-upload">
        <h2>资料导出</h2>
        <p className="muted">
          将全部题目、目录、题图和关联原稿导出为 ZIP 数据包，可通过资料导入使用。
        </p>
        <Button className="primary" disabled={exporting || busy} onClick={exportLibrary}>
          {exporting ? <LoaderCircle size={16} className="spin" /> : <Download size={16} />}{" "}
          {exporting ? "正在导出全部题库…" : "导出全部题库"}
        </Button>
      </section>
      {busy && !preview && importProgress && (
        <div role="status" className="panel compact">
          <p>
            {importProgress.stage} · {importProgress.progress}%
          </p>
          <progress
            style={{ width: "100%" }}
            aria-label="数据包预览进度"
            value={importProgress.progress}
            max={100}
          />
        </div>
      )}
      {error && (
        <div className="error-panel package-error" role="alert">
          {error}
        </div>
      )}
      {result && (
        <div className="panel package-result" role="status">
          导入完成：新增 {result.new} 题，更新 {result.updated} 题，保留本地编辑 {result.kept_local}
          {" 题。"}
        </div>
      )}
      {preview && (
        <section className="package-preview">
          <div className="package-summary panel">
            <div>
              <h2>{preview.package.title}</h2>
              <p>
                版本 {preview.package.revision} · 新增 {preview.counts.new}
                {" · 更新 "}
                {preview.counts.updated} · 无变化 {preview.counts.unchanged}
                {" · 本地有编辑 "}
                {preview.counts.conflicts}
              </p>
            </div>
            <div className="detail-buttons">
              <Button disabled={busy} onClick={clearPreview}>
                放弃本次预览
              </Button>
              <Button className="primary" disabled={busy} onClick={apply}>
                {busy ? <LoaderCircle size={16} className="spin" /> : <Check size={16} />} 确认导入
              </Button>
            </div>
          </div>
          <ImportStructurePreview value={preview.structure} />
          {preview.counts.conflicts > 0 && (
            <section className="panel package-conflict-review">
              <h3>本地编辑冲突（{preview.counts.conflicts} 题）</h3>
              <div className="package-conflict-actions">
                <span className="package-conflict-hint">
                  本地编辑默认保留；已选采用新版 {incoming.length} 题。
                </span>
                <Button
                  disabled={busy}
                  onClick={() =>
                    setIncoming(
                      preview.changes
                        .filter((change) => change.kind === "conflict")
                        .map((change) => change.key),
                    )
                  }
                >
                  全部采用新版
                </Button>
                <Button disabled={busy || !incoming.length} onClick={() => setIncoming([])}>
                  全部保留本地
                </Button>
              </div>
              <div className="package-changes">
                {preview.changes
                  .filter((change) => change.kind === "conflict")
                  .map((change) => (
                    <PackageChangeRow
                      key={change.key}
                      change={change}
                      previewId={preview.preview_id}
                      busy={busy}
                      adopt={incoming.includes(change.key)}
                      onAdopt={(adopt) =>
                        setIncoming((current) =>
                          adopt
                            ? [...current, change.key]
                            : current.filter((key) => key !== change.key),
                        )
                      }
                    />
                  ))}
              </div>
            </section>
          )}
          <PackageQuestionDetails
            changes={preview.changes.filter(
              (change) => change.kind === "new" || change.kind === "updated",
            )}
            previewId={preview.preview_id}
            busy={busy}
          />
        </section>
      )}
    </>
  );
}

function PackageChangeRow({
  change,
  busy,
  previewId,
  adopt = false,
  onAdopt,
}: {
  previewId?: string;
  change: PackagePreview["changes"][number];
  busy: boolean;
  adopt?: boolean;
  onAdopt?: (value: boolean) => void;
}) {
  const names = { new: "新增", updated: "更新", unchanged: "无变化", conflict: "本地有编辑" };
  return (
    <article className="panel package-change">
      <div className="package-change-heading">
        <span className={cx("tag", change.kind === "conflict" && "amber-tag")}>
          {names[change.kind]}
        </span>
        <h3>题目 {change.id ?? change.key}</h3>
        {change.kind === "conflict" && (
          <select
            aria-label={`${change.id ?? change.key}冲突处理`}
            value={adopt ? "incoming" : "local"}
            disabled={busy}
            onChange={(e) => onAdopt?.(e.target.value === "incoming")}
          >
            <option value="local">保留本地版本</option>
            <option value="incoming">采用新版</option>
          </select>
        )}
      </div>
      {change.path && <p className="package-change-path">{change.path.join(" › ")}</p>}
      {(change.local || change.incoming) && (
        <PackageComparison change={change} previewId={previewId} />
      )}
    </article>
  );
}

function PackageQuestionDetails({
  changes,
  busy,
  previewId,
}: {
  previewId?: string;
  changes: PackagePreview["changes"];
  busy: boolean;
}) {
  const [expanded, setExpanded] = useState(false);
  if (!changes.length) return null;
  return (
    <details
      className="panel package-question-details"
      onToggle={(e) => setExpanded(e.currentTarget.open)}
    >
      <summary>查看题目明细（{changes.length} 题）</summary>
      {expanded && (
        <div className="package-changes">
          {changes.map((change) => (
            <PackageChangeRow key={change.key} change={change} previewId={previewId} busy={busy} />
          ))}
        </div>
      )}
    </details>
  );
}
