import { usePreviewSession } from "../../usePreviewSession";
import { coordinateUnsaved } from "../../unsavedChanges";
import { Modal } from "../../Modal";
import { commands } from "../../service";
import { useState } from "react";
import { Download, FolderOpen, LoaderCircle, RefreshCw, ShieldCheck } from "lucide-react";
import type { BackupRestorePreview } from "../../shared/types";
import { Button } from "../../shared/ui";

function restoreWarningText(warning: NonNullable<BackupRestorePreview["warnings"]>[number]) {
  const labels: Record<string, string> = {
    basket_references_deleted_questions: "部分题篮引用的题目已删除",
    snapshot_references_deleted_basket: "部分快照的原题篮已删除",
    snapshot_freezes_deleted_questions: "部分快照保留了已删除题目的历史内容",
    unlinked_original_preserved: "备份含未关联目录的原稿，将按原样保留",
  };
  return (
    (warning.message || labels[warning.code] || "备份含需注意的历史记录") +
    (warning.count ? `（${warning.count} 项）` : "")
  );
}

export function SettingsView({ toast }: { toast: (m: string, e?: boolean) => void }) {
  const [busy, setBusy] = useState(false);
  const [confirmRestore, setConfirmRestore] = useState(false);
  const [restorePreview, setRestorePreview] = useState<BackupRestorePreview | null>(null);
  const [error, setError] = useState("");
  const session = usePreviewSession(commands.backup_restore_cancel);
  const closeRestore = () => {
    if (busy) return;
    session.release();
    setRestorePreview(null);
    setConfirmRestore(false);
    setError("");
  };
  const backup = async () => {
    const request = session.begin();
    setBusy(true);
    setError("");
    try {
      const saved = await commands.backup_create();
      if (session.current(request) && saved) toast("备份已保存");
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  const previewRestore = async () => {
    const request = session.begin();
    setBusy(true);
    setError("");
    session.release();
    setRestorePreview(null);
    try {
      const next = await commands.backup_restore_preview();
      if (!session.accept(request, next?.preview_id) || !next) return;
      setRestorePreview(next);
      setConfirmRestore(true);
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  const chooseRestore = () => {
    void coordinateUnsaved(previewRestore, () => true, "恢复前请先处理所有未保存修改。");
  };
  const applyRestore = async () => {
    if (!restorePreview) return;
    const request = session.begin();
    setBusy(true);
    setError("");
    try {
      await commands.backup_restore_apply({ previewId: restorePreview.preview_id });
      if (!session.current(request)) return;
      session.consume();
      setRestorePreview(null);
      setConfirmRestore(false);
      toast("备份恢复完成");
    } catch (e) {
      if (session.current(request)) setError((e as Error).message);
    } finally {
      if (session.current(request)) setBusy(false);
    }
  };
  const restore = () => {
    void coordinateUnsaved(
      applyRestore,
      () => true,
      "恢复会替换整个工作区，请先处理所有未保存修改。",
    );
  };
  return (
    <>
      <div className="page-heading">
        <div>
          <div className="eyebrow">WORKSPACE SETTINGS</div>
          <h1>
            一个可靠的教学工作空间<span className="heading-dot">.</span>
          </h1>
          <p>定期备份积累的题目、组卷与教学记录。</p>
        </div>
      </div>
      <div className="settings-layout">
        <section className="panel compact">
          <div className="section-icon amber">
            <ShieldCheck size={22} />
          </div>
          <h2>备份工作空间</h2>
          <p className="muted">将题库、图片、题篮和错题记录保存为备份文件，便于迁移与恢复。</p>
          <Button className="primary" onClick={backup} disabled={busy}>
            <Download size={17} /> 创建并保存备份
          </Button>
          <p className="help-text">
            备份包含题库、素材、题篮与错题记录，兼容保留旧版历史数据；不包含历史导出文件。
          </p>
        </section>
        <section className="panel compact">
          <h2>从备份恢复</h2>
          <p className="muted">选择斐常有数生成的备份包，恢复已有教学资料。</p>
          <Button onClick={chooseRestore} disabled={busy}>
            <FolderOpen size={16} /> 选择备份并预览
          </Button>
        </section>
      </div>
      {error && !confirmRestore && (
        <div className="error-panel" role="alert">
          {error}
        </div>
      )}
      {confirmRestore && (
        <Modal title="恢复工作空间备份" onClose={closeRestore}>
          <div className="stack">
            <p>
              将从 <b>{restorePreview?.filename}</b>
              {" 恢复工作空间。恢复可能替换本机已有题库与记录，建议先创建当前备份。"}
            </p>
            {restorePreview && (
              <>
                <p>
                  题目 {restorePreview.counts.questions} · 题篮 {restorePreview.counts.baskets}
                  {restorePreview.counts.snapshots > 0
                    ? ` · 历史归档 ${restorePreview.counts.snapshots}`
                    : ""}
                  {" · 错题记录 "}
                  {restorePreview.counts.mistakes} · 题图 {restorePreview.counts.assets}
                  {" · 原稿 "}
                  {restorePreview.counts.originals}
                </p>
                {restorePreview.warnings?.map((warning, index) => (
                  <div className="error-panel" role="alert" key={warning.code + index}>
                    {restoreWarningText(warning)}
                  </div>
                ))}
              </>
            )}
            {error && (
              <div className="error-panel" role="alert">
                {error}
              </div>
            )}
            <Button onClick={backup} disabled={busy}>
              <Download size={16} /> 先保存当前备份
            </Button>
          </div>
          <div className="modal-actions">
            <Button disabled={busy} onClick={closeRestore}>
              取消
            </Button>
            <Button className="primary" disabled={busy} onClick={restore}>
              {busy ? <LoaderCircle size={16} className="spin" /> : <RefreshCw size={16} />}
              {" 确认恢复"}
            </Button>
          </div>
        </Modal>
      )}
    </>
  );
}
