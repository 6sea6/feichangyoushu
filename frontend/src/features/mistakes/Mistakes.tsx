import { useUnsavedChanges, coordinateUnsaved, discardUnsavedChanges } from "../../unsavedChanges";
import { askChoice } from "../../choiceDialog";
import { useSaveOperation } from "../../draftSave";
import { flushSync } from "react-dom";
import { onQuestionsChanged, commands } from "../../service";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import { useEffect, useMemo, useRef, useState } from "react";
import { ClipboardList, ListChecks, LoaderCircle, Plus, RefreshCw, Trash2 } from "lucide-react";
import type { Mistake, Question } from "../../shared/types";
import { cx, Button, QUESTION_PAGE_SIZE, Empty, QuestionRangePagination } from "../../shared/ui";
import { BasketQuestionPreview } from "../../components/Preview";
import { MistakePracticePanel } from "./MistakePractice";

function MistakeNote({
  mistake,
  onSaved,
  disabled = false,
}: {
  mistake: Mistake;
  onSaved: (notes: string) => void;
  disabled?: boolean;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(mistake.notes || "");
  const [baseline, setBaseline] = useState(mistake.notes || "");
  const [error, setError] = useState("");
  const live = useRef(draft);
  live.current = draft;
  useEffect(() => {
    if (draft === baseline) {
      setDraft(mistake.notes || "");
      setBaseline(mistake.notes || "");
    }
  }, [mistake.notes]);
  const operation = useSaveOperation(async () => {
    const submitted = live.current;
    if (submitted === baseline) {
      setEditing(false);
      return true;
    }
    setError("");
    try {
      await commands.mistakes_update({ id: mistake.id, patch: { notes: submitted } });
      if (!operation.alive.current) return false;
      flushSync(() => {
        setBaseline(submitted);
        onSaved(submitted);
        if (live.current === submitted) setEditing(false);
      });
      return true;
    } catch (e) {
      if (operation.alive.current) setError((e as Error).message);
      return false;
    }
  });
  const { save, saving } = operation;
  useUnsavedChanges(
    "mistake:" + mistake.id,
    draft !== baseline,
    save,
    () => {
      setDraft(baseline);
      setEditing(false);
      setError("");
    },
    () => operation.pending.current,
  );
  return (
    <div className="mistake-note">
      {editing ? (
        <textarea
          aria-label="错题笔记"
          title="离开输入框自动保存，Ctrl+Enter 保存"
          autoFocus
          rows={3}
          value={draft}
          readOnly={disabled}
          onChange={(e) => {
            setDraft(e.target.value);
            setError("");
          }}
          onBlur={() => void save()}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
              e.preventDefault();
              void save();
            }
          }}
        />
      ) : (
        <button
          type="button"
          className={cx("mistake-note-text", !draft && "muted")}
          disabled={disabled}
          aria-label={draft ? "编辑错题笔记：" + draft : "添加错题笔记"}
          title={disabled ? "正在更新，请稍候" : "双击或按 Enter、空格编辑笔记"}
          onClick={(e) => {
            if (e.detail === 0) setEditing(true);
          }}
          onDoubleClick={() => setEditing(true)}
        >
          {draft || "双击添加笔记"}
        </button>
      )}
      {(saving || error) && (
        <div className="mistake-note-status" role="status">
          {saving ? (
            "保存中…"
          ) : (
            <>
              <span className="note-error">保存失败：{error}</span>
              <Button disabled={disabled} onClick={() => void save()}>
                重试保存
              </Button>
            </>
          )}
        </div>
      )}
    </div>
  );
}

export function Mistakes({
  store,
  visible = true,
  open,
  toast,
  refresh,
  selected,
  onAdd,
  onAddMany,
  onBuild,
  onCount,
}: {
  store: QuestionStore;
  visible?: boolean;
  open: (id: number) => void;
  toast: (m: string, e?: boolean) => void;
  refresh: number;
  selected: number[];
  onAdd: (id: number) => void;
  onAddMany: (ids: number[]) => void;
  onBuild: (ids: number[]) => void;
  onCount: (count: number) => void;
}) {
  const [items, setItems] = useState<(Omit<Mistake, "question"> & { hasCard: boolean })[]>([]);
  const [picked, setPicked] = useState<number[]>([]);
  const [practice, setPractice] = useState<{id: number; question: Question} | null>(null);
  const [deleting, setDeleting] = useState<number[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!loading && !error) onCount(items.length);
  }, [items, loading, error, onCount]);
  const [questionVersion, setQuestionVersion] = useState(0);
  const [retry, setRetry] = useState(0);
  const lastLoad = useRef<{ refresh: number; questionVersion: number; retry: number } | null>(null);
  const knownIds = useRef<Set<number> | null>(null);
  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.curriculum || change.recommendations) return;
        if (!change.ids || !knownIds.current || change.ids.some((id) => knownIds.current!.has(id)))
          setQuestionVersion((value) => value + 1);
      }),
    [],
  );
  useEffect(() => {
    const last = lastLoad.current;
    if (
      !visible ||
      (last?.refresh === refresh &&
        last.questionVersion === questionVersion &&
        last.retry === retry)
    )
      return;
    const controller = new AbortController();
    void coordinateUnsaved(
      async () => {
        if (controller.signal.aborted) return;
        setLoading(true);
        try {
          const records = await store.readSnapshot(
            () => commands.mistakes_list({ status: "" }, controller.signal),
            (rows) => rows.flatMap((row) => (row.question ? [row.question] : [])).reverse(),
          );
          const next = records.map(({ question, ...record }) => ({
            ...record,
            hasCard: !!question,
          }));
          if (controller.signal.aborted) return;
          knownIds.current = new Set(next.map((item) => item.question_id));
          lastLoad.current = { refresh, questionVersion, retry };
          setItems(next);
          setPicked((current) => current.filter((id) => knownIds.current!.has(id)));
          setError("");
        } catch (error) {
          if (!controller.signal.aborted) setError((error as Error).message);
        } finally {
          if (!controller.signal.aborted) setLoading(false);
        }
      },
      (key) => !controller.signal.aborted && key.startsWith("mistake:"),
    );
    return () => controller.abort();
  }, [store, visible, refresh, questionVersion, retry]);
  const toggle = (id: number) =>
    setPicked((current) =>
      current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
    );
  const pickedIds = useMemo(() => new Set(picked), [picked]);
  const pickedItems = useMemo(
    () => items.filter((m) => pickedIds.has(m.question_id)),
    [items, pickedIds],
  );
  const basketIds = useMemo(() => new Set(selected), [selected]);
  const [page, setPage] = useState(1);
  const pages = Math.max(1, Math.ceil(items.length / QUESTION_PAGE_SIZE));
  const currentPage = Math.min(page, pages);
  const pageRecords = items.slice(
    (currentPage - 1) * QUESTION_PAGE_SIZE,
    currentPage * QUESTION_PAGE_SIZE,
  );
  const pageReady =
    lastLoad.current?.refresh === refresh && lastLoad.current?.questionVersion === questionVersion;
  const { questions: mistakeCards, errors: cardErrors } = useQuestionCards(
    store,
    pageRecords.filter((row) => row.hasCard).map((row) => row.question_id),
    visible && pageReady && !loading,
  );
  const pageItems = pageRecords.map((row) => ({
    ...row,
    question: row.hasCard ? mistakeCards[row.question_id] : undefined,
  }));
  useEffect(() => {
    if (page !== currentPage) setPage(currentPage);
  }, [page, currentPage]);
  const changePage = (next: number) => {
    void coordinateUnsaved(
      () => setPage(next),
      (key) => key.startsWith("mistake:"),
    );
  };
  const previewPage = visible ? currentPage : 0;
  const [batch, setBatch] = useState({ page: previewPage, count: 4 });
  const hydratedCount = batch.page === previewPage ? batch.count : 4;
  useEffect(() => {
    if (batch.page !== previewPage) {
      setBatch({ page: previewPage, count: 4 });
      return;
    }
    if (!visible || hydratedCount >= pageItems.length) return;
    const frame = requestAnimationFrame(() =>
      setBatch({ page: previewPage, count: Math.min(pageItems.length, hydratedCount + 4) }),
    );
    return () => cancelAnimationFrame(frame);
  }, [batch.page, previewPage, visible, hydratedCount, pageItems.length]);
  const remove = async (m: Mistake) => {
    const note = (m.notes || "").trim();
    const choice = await askChoice(
      "删除错题",
      <>
        <p>
          确定从错题本删除 NO. {String(m.question_id).padStart(4, "0")} 吗？题库中的原题不受影响。
        </p>
        {note && (
          <p className="choice-quote">
            这条错题的笔记也会一起删除：{note.length > 80 ? note.slice(0, 80) + "…" : note}
          </p>
        )}
      </>,
      [{ id: "delete", label: "删除错题", tone: "danger" }],
    );
    if (choice !== "delete") return;
    await discardUnsavedChanges((key) => key === "mistake:" + m.id);
    setDeleting((current) => [...current, m.id]);
    try {
      await commands.mistakes_delete({ id: m.id });
      setItems((current) => current.filter((item) => item.id !== m.id));
      setPicked((current) => current.filter((id) => id !== m.question_id));
      toast("已从错题本删除");
    } catch (e) {
      toast((e as Error).message, true);
    } finally {
      setDeleting((current) => current.filter((id) => id !== m.id));
    }
  };
  return (
    <>
      <div className="page-heading workspace-heading mistakes-heading">
        <h1>错题本</h1>
        <div className="inline-stats">
          共 <b>{items.length}</b> 道题
        </div>
        <div className="detail-buttons">
          <Button
            disabled={loading || !!error || !pickedItems.some((m) => !basketIds.has(m.question_id))}
            onClick={() => onAddMany(pickedItems.map((m) => m.question_id))}
          >
            <Plus size={16} /> 选中加入题篮{pickedItems.length > 0 && `（${pickedItems.length}）`}
          </Button>
          <Button
            className="primary"
            disabled={loading || !!error || !items.length}
            onClick={() =>
              onBuild((pickedItems.length ? pickedItems : items).map((m) => m.question_id))
            }
          >
            <ClipboardList size={16} />{" "}
            {pickedItems.length ? `用选中错题组卷（${pickedItems.length}）` : "错题组卷"}
          </Button>
          <Button onClick={() => setRetry((value) => value + 1)}>
            <RefreshCw size={16} /> 刷新
          </Button>
        </div>
      </div>
      {error && <div className="error-panel">{error}</div>}
      {loading && (
        <div className="loading">
          <LoaderCircle className="spin" /> 正在读取错题…
        </div>
      )}
      {!loading && !error && items.length === 0 ? (
        <Empty
          title="暂无错题"
          detail="在题目详情中点击“加入错题本”，可添加笔记。"
          icon={<ListChecks size={32} />}
        />
      ) : (
        <div className="mistake-list">
          {pageItems.map((m, index) => (
            <article className="panel mistake-card" key={m.id}>
              <div className="mistake-card-heading">
                <label className="checkbox mistake-check">
                  <input
                    aria-label={`选中错题${m.question_id}`}
                    type="checkbox"
                    checked={pickedIds.has(m.question_id)}
                    disabled={deleting.includes(m.id)}
                    onChange={() => toggle(m.question_id)}
                  />
                  <span />
                </label>
                <span className="question-id">NO. {String(m.question_id).padStart(4, "0")}</span>
                <button
                  className="item-title"
                  onClick={() => open(m.question_id)}
                >{`查看题目 ${m.question_id}`}</button>
                <div className="mistake-card-actions">
                  <Button disabled={!m.question || deleting.includes(m.id)} onClick={() => {
                    if (m.question) setPractice({id: m.id, question: m.question});
                  }}>
                    <ListChecks size={15} /> 相似练习
                  </Button>
                  <Button disabled={deleting.includes(m.id)} onClick={() => onAdd(m.question_id)}>
                    <Plus size={15} /> {basketIds.has(m.question_id) ? "已入题篮" : "加入题篮"}
                  </Button>
                  <button
                    className="btn mistake-delete"
                    aria-label={`删除错题${m.question_id}`}
                    disabled={deleting.includes(m.id)}
                    onClick={() => void remove(m)}
                  >
                    {deleting.includes(m.id) ? (
                      <LoaderCircle className="spin" size={15} />
                    ) : (
                      <Trash2 size={15} />
                    )}
                    {" 删除"}
                  </button>
                </div>
              </div>
              <MistakeNote
                mistake={m}
                disabled={loading || deleting.includes(m.id)}
                onSaved={(notes) =>
                  setItems((current) =>
                    current.map((item) => (item.id === m.id ? { ...item, notes } : item)),
                  )
                }
              />
              {visible && index < hydratedCount && cardErrors[m.question_id] && (
                <div className="error-panel" role="alert">
                  {cardErrors[m.question_id]}
                  <Button onClick={() => void store.retry([m.question_id])}>
                    重试题目 {m.question_id}
                  </Button>
                </div>
              )}
              {visible && index < hydratedCount && m.question && (
                <BasketQuestionPreview question={m.question} mistake flushTop flushBottom />
              )}
            </article>
          ))}
        </div>
      )}
      <QuestionRangePagination
        label="错题"
        page={currentPage}
        total={items.length}
        onChange={changePage}
      />
      {visible && practice && <MistakePracticePanel key={practice.id} mistakeId={practice.id}
        original={mistakeCards[practice.question.id] ?? practice.question}
        basketIds={basketIds} onAdd={onAdd} onClose={() => setPractice(null)}
        onEditQuestion={id => { setPractice(null); open(id); }} />}
    </>
  );
}
