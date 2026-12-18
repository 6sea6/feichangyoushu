import { AnswerLayoutSelect } from "../../shared/AnswerLayoutSelect";
import type { AnswerLayout } from "../../shared/types";
import { useUnsavedChanges, coordinateUnsaved } from "../../unsavedChanges";
import { askChoice } from "../../choiceDialog";
import { useSaveOperation, mergeAcknowledged } from "../../draftSave";
import { flushSync } from "react-dom";
import { paperFromBasket, paperState, type Basket, type BasketRow } from "../../basketDraft";
import {
  commands,
  exportFile,
  savedExportFiles,
  type ExportFormat,
  type ExportRequest,
} from "../../service";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Dispatch, SetStateAction } from "react";
import {
  ArrowDown,
  ArrowUp,
  ClipboardList,
  CopyPlus,
  Download,
  LoaderCircle,
  Save,
  Settings,
  Trash2,
} from "lucide-react";
import { Field, Button, Empty, Tags } from "../../shared/ui";
import { BasketQuestionPreview } from "../../components/Preview";

const blankPaper = paperFromBasket(null);

export function Baskets({
  store,
  visible = true,
  rows,
  setRows,
  open,
  toast,
}: {
  store: QuestionStore;
  visible?: boolean;
  rows: BasketRow[];
  setRows: Dispatch<SetStateAction<BasketRow[]>>;
  open: (id: number) => void;
  toast: (m: string, e?: boolean) => void;
}) {
  const ids = useMemo(() => rows.map((row) => row.questionId), [rows]);
  const [baskets, setBaskets] = useState<Basket[]>([]);
  const [current, setCurrent] = useState<Basket | null>(null);
  const [name, setName] = useState(blankPaper.name);
  const [settings, setSettings] = useState(blankPaper.settings);
  const { questions, errors: questionErrors } = useQuestionCards(store, ids, visible, true);
  const retryQuestion = (id: number) => {
    void store.retry([id]);
  };
  const [busy, setBusy] = useState(false);
  const settingsRef = useRef<HTMLDetailsElement>(null);
  const [answerLayout, setAnswerLayout] = useState<AnswerLayout>("inline_full");
  const [teacher, setTeacher] = useState(false);
  const [format, setFormat] = useState("docx");
  const paper = useMemo(() => paperState(name, rows, settings), [name, rows, settings]);
  const live = useRef({ paper, rows });
  live.current = { paper, rows };
  const [baseline, setBaseline] = useState(() => JSON.stringify(paper));
  const adopt = (basket: Basket | null) => {
    const draft = paperFromBasket(basket);
    setCurrent(basket);
    setName(draft.name);
    setSettings(draft.settings);
    setRows(draft.rows);
    setBaseline(JSON.stringify(paperState(draft.name, draft.rows, draft.settings)));
  };
  const load = useCallback(
    () =>
      commands
        .baskets_list()
        .then(setBaskets)
        .catch((e) => toast(e.message, true)),
    [toast],
  );
  useEffect(() => {
    load();
  }, [load]);
  const pickRun = useRef(0);
  const pick = async (value: string) => {
    if (!current && value && ids.length) {
      const choice = await askChoice(
        "打开已存题篮",
        `当前题篮中的 ${ids.length} 道题还没有保存为题篮，打开其他题篮会替换它们。`,
        [
          { id: "save", label: "先保存当前题篮", tone: "primary" },
          { id: "replace", label: "直接打开", tone: "danger" },
        ],
      );
      if (!choice) return;
      if (choice === "save" && !(await save())) return;
    }
    const request = ++pickRun.current;
    void coordinateUnsaved(
      () => {
        if (!value) {
          adopt(null);
          return;
        }
        void commands
          .baskets_get({ id: Number(value) })
          .then((basket) => {
            if (request !== pickRun.current) return;
            void coordinateUnsaved(
              () => {
                if (request !== pickRun.current) return;
                adopt(basket);
              },
              (key) => key === "basket",
            );
          })
          .catch((e) => toast((e as Error).message, true));
      },
      (key) => key === "basket",
    );
  };
  const saveOperation = useSaveOperation(async (copy: boolean) => {
    const submitted = live.current;
    const paper = submitted.paper;
    if (!paper.items.length && (!current || copy)) {
      toast("请先从题库选择题目", true);
      return null;
    }
    if (!copy && !paper.name.trim()) {
      toast("请输入试卷名称", true);
      return null;
    }
    const typed = paper.name.trim() || current?.name;
    const name = copy ? (typed === current?.name ? typed + "（副本）" : typed) : paper.name;
    const update = !!current && !copy;
    setBusy(true);
    try {
      const patch = { ...paper, name };
      const result = update
        ? await commands.baskets_update({ id: current.id, patch })
        : await commands.baskets_create({ patch });
      if (!saveOperation.alive.current) return null;
      const saved = paperFromBasket(result, submitted.rows);
      const latest = live.current.paper;
      flushSync(() => {
        setCurrent(result);
        setBaseline(JSON.stringify(paperState(saved.name, saved.rows, saved.settings)));
        if (latest.name === paper.name) setName(saved.name);
        setSettings(mergeAcknowledged(paper.settings, latest.settings, saved.settings));
        if (
          live.current.rows === submitted.rows &&
          JSON.stringify(latest.items) === JSON.stringify(paper.items)
        )
          setRows(saved.rows);
      });
      void load();
      toast(copy ? "已另存为《" + result.name + "》" : "题篮已保存");
      return result;
    } catch (e) {
      if (saveOperation.alive.current) toast((e as Error).message, true);
      return null;
    } finally {
      if (saveOperation.alive.current) setBusy(false);
    }
  });
  const save = () => saveOperation.save(false);
  const basketDirty = current
    ? JSON.stringify(paper) !== baseline
    : name !== blankPaper.name ||
      JSON.stringify(settings) !== JSON.stringify(blankPaper.settings) ||
      rows.some((row) => row.item !== undefined);
  useUnsavedChanges(
    "basket",
    basketDirty,
    save,
    () => {
      if (current) {
        adopt(current);
        return;
      }
      setName(blankPaper.name);
      setSettings(blankPaper.settings);
      setRows((rows) => rows.map(({ key, questionId }) => ({ key, questionId })));
    },
    () => saveOperation.pending.current,
  );
  const removeBasket = async () => {
    if (!current || busy) return;
    const target = current;
    const count = target.question_ids?.length ?? ids.length;
    const choice = await askChoice(
      "删除题篮",
      `确定删除题篮《${target.name}》（${count} 道题）吗？删除后无法恢复，题库中的题目不受影响。`,
      [{ id: "delete", label: "删除题篮", tone: "danger" }],
    );
    if (choice !== "delete") return;
    setBusy(true);
    try {
      await commands.baskets_delete({ id: target.id });
      setBaskets((value) => value.filter((b) => b.id !== target.id));
      adopt(null);
      toast(`已删除题篮《${target.name}》`);
    } catch (e) {
      toast((e as Error).message, true);
    } finally {
      setBusy(false);
    }
  };
  const clearBasket = async () => {
    if (!ids.length) return;
    const choice = await askChoice(
      "清空题篮",
      `将从题篮移除全部 ${ids.length} 道题，题库中的题目不受影响。`,
      [{ id: "clear", label: "清空题篮", tone: "danger" }],
    );
    if (choice === "clear") {
      setRows([]);
      toast("题篮已清空");
    }
  };
  const download = async () => {
    if (!ids.length) return;
    // A saved basket exports the on-screen draft without overwriting the stored basket.
    let source: ExportRequest["source"];
    const unsaved = !!current && basketDirty;
    if (current) {
      const paper = live.current.paper;
      if (!paper.name.trim()) {
        toast("请输入试卷名称", true);
        return;
      }
      source = unsaved
        ? { kind: "basket", basket_id: current.id, draft: paper }
        : { kind: "basket", basket_id: current.id };
    } else {
      const basket = await save();
      if (!basket) return;
      source = { kind: "basket", basket_id: basket.id };
    }
    setBusy(true);
    try {
      const saved = await exportFile({ source, format: format as ExportFormat, teacher, ...(teacher ? { settings: { answer_layout: answerLayout } } : {}) });
      if (saved) {
        const files = savedExportFiles(saved);
        const images = files.reduce((n, f) => n + (f.image_body_question_ids?.length ?? 0), 0);
        toast(
          (images
            ? `文件已保存，${images} 道题仍为原图，印发前请核对`
            : "文件已保存：" + files[0].filename) + (unsaved ? "；题篮的修改尚未保存" : ""),
        );
      }
    } catch (e) {
      toast((e as Error).message, true);
    } finally {
      setBusy(false);
    }
  };
  const changeAnswerLines = (value: number) => {
    const lines = Math.min(30, Math.max(0, Math.trunc(value)));
    setSettings((v) => ({ ...v, answer_space: lines }));
    setRows((rows) =>
      rows.map((row) => ({
        ...row,
        item: {
          ...row.item,
          question_id: row.questionId,
          answer_space: lines,
        },
      })),
    );
  };
  const move = (index: number, offset: number) =>
    setRows((rows) => {
      const next = [...rows];
      [next[index], next[index + offset]] = [next[index + offset], next[index]];
      return next;
    });
  const sectionKindOf = (questionId: number): "选择题" | "填空题" | "解答题" => {
    const raw = questions[questionId]?.preview_question_type || questions[questionId]?.question_type || "";
    if (raw === "选择题") return "选择题";
    if (raw === "填空题") return "填空题";
    return "解答题";
  };
  const formatScoreText = (value: number) =>
    Number(value.toFixed(9)).toString();
  const includeScores = settings.include_scores ?? false;
  const changeScore = (key: string, score: number | null) => {
    setRows((rows) =>
      rows.map((row) =>
        row.key === key
          ? {
              ...row,
              item: {
                ...row.item,
                question_id: row.questionId,
                answer_space: row.item?.answer_space ?? settings.answer_space,
                score: score ?? undefined,
                score_source: score === null ? undefined : "manual",
              },
            }
          : row,
      ),
    );
    if (score !== null) {
      setSettings((v) => (v.include_scores ? v : { ...v, include_scores: true }));
    }
  };
  const applySectionScore = (targetKind: "选择题" | "填空题", score: number | null) => {
    setRows((rows) =>
      rows.map((row) =>
        sectionKindOf(row.questionId) === targetKind
          ? {
              ...row,
              item: {
                ...row.item,
                question_id: row.questionId,
                answer_space: row.item?.answer_space ?? settings.answer_space,
                score: score ?? undefined,
                score_source: score === null ? undefined : "manual",
              },
            }
          : row,
      ),
    );
    if (score !== null) {
      setSettings((v) => (v.include_scores ? v : { ...v, include_scores: true }));
    }
  };
  const hasAnySourceScore = rows.some(({ questionId }) => questions[questionId]?.score != null);
  const fillSourceScores = () => {
    let filled = 0;
    setRows((rows) =>
      rows.map((row) => {
        const src = questions[row.questionId]?.score;
        if (src == null) return row;
        filled += 1;
        return {
          ...row,
          item: {
            ...row.item,
            question_id: row.questionId,
            answer_space: row.item?.answer_space ?? settings.answer_space,
            score: src,
            score_source: "manual",
          },
        };
      }),
    );
    setSettings((v) => ({ ...v, include_scores: true }));
    if (filled > 0) toast(`已按原卷分值填入 ${filled} 道题`);
  };
  const scores = rows.map(({ item }) =>
    item?.score_source === "manual" ? (item.score ?? null) : null);
  const total = scores.every((score) => score !== null)
    ? Number(scores.reduce<number>((sum, score) => sum + (score ?? 0), 0).toFixed(9)) : null;
  const scoredSum = Number(scores.reduce<number>((sum, score) => sum + (score ?? 0), 0).toFixed(9));
  const scoredCount = scores.filter((score) => score !== null).length;
  const sectionGroups = useMemo(() => {
    const buckets: Record<"选择题" | "填空题" | "解答题", { score: number | null }[]> = {
      选择题: [],
      填空题: [],
      解答题: [],
    };
    rows.forEach((row, idx) => {
      buckets[sectionKindOf(row.questionId)].push({ score: scores[idx] });
    });
    const ordinals = ["一", "二", "三"] as const;
    const activeKinds = (["选择题", "填空题", "解答题"] as const).filter(
      (kind) => buckets[kind].length > 0,
    );
    return activeKinds.map((kind, i) => {
      const groupRows = buckets[kind];
      const allScored = groupRows.every((r) => r.score !== null);
      const sum = allScored
        ? Number(groupRows.reduce((acc, r) => acc + (r.score ?? 0), 0).toFixed(9))
        : null;
      const first = groupRows[0]?.score ?? null;
      const uniform =
        kind !== "解答题" && allScored && first !== null && groupRows.every((r) => r.score === first)
          ? first
          : null;
      let heading = `${ordinals[i]}、${kind}`;
      if (sum !== null) {
        heading +=
          uniform !== null
            ? `（每题${formatScoreText(uniform)}分，共${formatScoreText(sum)}分）`
            : `（共${formatScoreText(sum)}分）`;
      }
      return { kind, count: groupRows.length, uniform, heading };
    });
  }, [rows, questions, scores]);
  const uniformKinds = new Set(
    sectionGroups.filter((g) => g.uniform !== null).map((g) => g.kind),
  );
  return (
    <>
      <div className="page-heading workspace-heading basket-page-heading">
        <h1>组卷题篮</h1>
      </div>
      <div className="builder-layout">
        <section className="panel basket-toolbar">
          <div className="basket-first-row">
            <Field label="试卷名称">
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="为这份试卷命名"
              />
            </Field>
            <span className="inline-stats">
              {ids.length} 道
              {!includeScores
                ? " · 不带分值"
                : total === null
                  ? scoredCount > 0
                    ? <> · 已标分 <b>{scoredSum}</b> 分（部分未标）</>
                    : " · 部分题目分值未标注"
                  : <> · 总分 <b>{total}</b> 分</>}
            </span>
            <Button className="primary" onClick={save} disabled={busy}>
              <Save size={17} /> 保存题篮
            </Button>
            {current && (
              <Button disabled={busy} onClick={() => void saveOperation.save(true)}>
                <CopyPlus size={17} /> 另存为
              </Button>
            )}
            <Button disabled={busy || !ids.length} onClick={download}>
              {busy ? <LoaderCircle size={17} className="spin" /> : <Download size={17} />}
              {" 生成并下载"}
            </Button>
          </div>
          <div className="basket-common">
            <Field label="已存题篮">
              <select
                value={current?.id || ""}
                disabled={busy}
                onChange={(e) => void pick(e.target.value)}
              >
                <option value="">新建题篮</option>
                {baskets.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name}
                  </option>
                ))}
              </select>
            </Field>
            {current && (
              <Button className="basket-delete" onClick={() => void removeBasket()} disabled={busy}>
                <Trash2 size={17} /> 删除题篮
              </Button>
            )}
            <Field label="文件格式">
              <select value={format} onChange={(e) => setFormat(e.target.value)}>
                <option value="docx">Word 文档 · DOCX</option>
                <option value="pdf">打印文档 · PDF</option>
                <option value="html">网页文档 · HTML</option>
              </select>
            </Field>
            <label className="answer-lines-field">
              <span>大题目标可写行数</span>
              <input
                aria-label="大题目标可写行数"
                type="number"
                min={0}
                max={30}
                step={1}
                value={settings.answer_space}
                onChange={(e) => changeAnswerLines(Number(e.target.value))}
              />
              <span>行</span>
            </label>
            {teacher && <AnswerLayoutSelect value={answerLayout} onChange={setAnswerLayout} />}
            <div className="basket-version">
              <div className="segmented">
                <button className={!teacher ? "active" : ""} onClick={() => setTeacher(false)}>
                  学生版
                </button>
                <button className={teacher ? "active" : ""} onClick={() => setTeacher(true)}>
                  教师版
                </button>
              </div>
            </div>
            <label className="placeholder-setting basket-score-toggle">
              <input
                type="checkbox"
                aria-label="导出带分值"
                checked={includeScores}
                disabled={format === "html"}
                onChange={(e) =>
                  setSettings((v) => ({ ...v, include_scores: e.target.checked }))
                }
              />
              <span>导出带分值</span>
            </label>
            <button
              className="text-link"
              onClick={() => {
                const el = settingsRef.current;
                if (el) el.open = !el.open;
              }}
            >
              <Settings size={15} /> 组卷设置
            </button>
          </div>
          {includeScores && format !== "html" && ids.length > 0 && (
            <div className="basket-score-bar" role="region" aria-label="分值设置与大题标题预览">
              {sectionGroups
                .filter((g) => g.kind === "选择题" || g.kind === "填空题")
                .map((g) => (
                  <label className="basket-section-score-input" key={g.kind}>
                    <span>{g.kind}每题</span>
                    <input
                      aria-label={`${g.kind}每题分值`}
                      type="number"
                      min={0}
                      max={1000}
                      step="any"
                      placeholder="统设"
                      value={g.uniform ?? ""}
                      onChange={(e) =>
                        applySectionScore(
                          g.kind as "选择题" | "填空题",
                          e.target.value === ""
                            ? null
                            : Math.min(1000, Math.max(0, Number(e.target.value))),
                        )
                      }
                    />
                    <span>分</span>
                  </label>
                ))}
              {hasAnySourceScore && (
                <button
                  type="button"
                  className="text-link basket-fill-source-scores"
                  onClick={fillSourceScores}
                >
                  按原卷填入
                </button>
              )}
              <div className="basket-score-preview">
                {sectionGroups.map((g) => (
                  <span className="basket-score-preview-tag" key={g.kind}>
                    {g.heading}
                  </span>
                ))}
              </div>
            </div>
          )}
          <p className="help-text">
            {ids.some((id) => questions[id]?.transcription_status === "pending")
              ? "本篮含文字化待处理题目，部分内容仍使用原稿图片，请先校对。"
              : ids.some((id) => questions[id]?.transcription_status === "structured_candidate")
                ? "本篮含自动提取题目，请在印发前核对公式和条件。"
                : ""}
          </p>
          <details ref={settingsRef} className="basket-settings">
            <summary>
              <Settings size={15} /> 组卷设置 · 分值、留白与占位
            </summary>
            <div className="basket-settings-grid">
              <div className="basket-settings-group">
                <label className="placeholder-setting">
                  <input
                    type="checkbox"
                    checked={settings.answer_placeholder ?? false}
                    disabled={format === "html"}
                    onChange={(e) =>
                      setSettings((v) => ({ ...v, answer_placeholder: e.target.checked }))
                    }
                  />
                  <span>添加答题占位符 ▲</span>
                </label>
                <p className="help-text">在答题括号和填空线中央添加▲，仅用于Word／PDF</p>
              </div>
              <div className="basket-settings-group">
                <Field label="答题空间">
                  <select
                    value={settings.space_mode ?? "auto"}
                    onChange={(e) =>
                      setSettings((v) => ({
                        ...v,
                        space_mode: e.target.value as "auto" | "manual",
                      }))
                    }
                  >
                    <option value="auto">按题型安排</option>
                    <option value="manual">逐题自定义留白</option>
                  </select>
                </Field>
                <p className="help-text">
                  自动模式以“大题目标可写行数”为目标，按图旁连续净宽和完整可写行数折算，每道大题只补足差额；选择、填空不追加空行。手动模式使用题目保存的行数。
                </p>
                <p className="help-text">
                  {teacher ? "含参考答案，便于备课与批改。" : "预留答题空间，适合课堂练习与测验。"}
                </p>
              </div>
              <button
                className="text-link clear-selection"
                disabled={!ids.length}
                onClick={() => void clearBasket()}
              >
                清空题篮
              </button>
            </div>
          </details>
        </section>
        <section className="panel">
          {ids.length === 0 ? (
            <Empty
              title="题篮还是空的"
              detail="在我的题库中勾选题目，然后回到这里编排试卷。"
              icon={<ClipboardList size={32} />}
            />
          ) : (
            <div className="basket-items">
              {rows.map(({ questionId: id, key }, i) => (
                <div className="basket-item" key={key}>
                  <span className="order-number">{String(i + 1).padStart(2, "0")}</span>
                  <div className="basket-item-content">
                    <div className="basket-item-heading">
                      <button
                        className="item-title"
                        onClick={() => open(id)}
                      >{`查看题目 ${id}`}</button>
                      <label className="basket-item-score">
                        {"分值 "}
                        <input
                          aria-label={`第${i + 1}题分值`}
                          type="number"
                          min={0}
                          max={1000}
                          step="any"
                          placeholder={questions[id]?.score != null ? `原${questions[id].score}分` : "未标注"}
                          value={scores[i] ?? ""}
                          onChange={(e) => changeScore(key, e.target.value === "" ? null : Math.min(1000, Math.max(0, Number(e.target.value))))}
                        />
                        {includeScores && uniformKinds.has(sectionKindOf(id)) && (
                          <span className="basket-score-merged-hint" title="该题型所有小题分值相同，导出时将合并标在段落大题标题（每题几分，共几分），小题不再重复标分">
                            标于大题
                          </span>
                        )}
                      </label>
                      <div className="reorder">
                        <button disabled={i === 0} aria-label="上移" onClick={() => move(i, -1)}>
                          <ArrowUp size={16} />
                        </button>
                        <button
                          disabled={i === ids.length - 1}
                          aria-label="下移"
                          onClick={() => move(i, 1)}
                        >
                          <ArrowDown size={16} />
                        </button>
                        <button
                          className="danger-text"
                          aria-label="移除题目"
                          onClick={() => setRows((rows) => rows.filter((row) => row.key !== key))}
                        >
                          <Trash2 size={16} />
                        </button>
                      </div>
                    </div>
                    {!!questions[id]?.preview_models?.length && (
                      <Tags values={questions[id]?.preview_models} />
                    )}
                    {questions[id]?.transcription_status === "pending" && (
                      <span className="tag amber-tag">文字化待处理 · 保留原稿</span>
                    )}
                    {questions[id]?.transcription_status === "structured_candidate" && (
                      <span className="tag amber-tag">已提取文字 · 待校对</span>
                    )}
                    {questions[id] ? (
                      visible ? (
                        <BasketQuestionPreview question={questions[id]} flushTop flushBottom />
                      ) : (
                        <div className="basket-question-preview" style={{ minHeight: 80 }} />
                      )
                    ) : questionErrors[id] ? (
                      <div className="error-panel" role="alert">
                        <span>{questionErrors[id]}</span>
                        <Button onClick={() => retryQuestion(id)}>重试题目 {id}</Button>
                      </div>
                    ) : (
                      <p className="muted">正在加载题干与题图…</p>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
          <div className="basket-summary">
            已编排 <b>{ids.length}</b>
            {" 道题目 "}
            <span>
              {!includeScores ? (
                "不带分值导出"
              ) : total === null ? (
                scoredCount > 0 ? (
                  <>已标分 <strong>{scoredSum}</strong> 分（部分题目未标分）</>
                ) : (
                  "部分题目分值未标注"
                )
              ) : (
                <>
                  总分 <strong>{total}</strong> 分
                </>
              )}
            </span>
          </div>
        </section>
      </div>
    </>
  );
}
