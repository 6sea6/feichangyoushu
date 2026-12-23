import {SolutionDraftPanel,TeacherAnswerPreview,RecommendationFeedbackButtons,RelatedPractice} from '../retrieval/RetrievalControls';
import {CurriculumBrowse,QuestionPlacement} from '../curriculum/CurriculumControls';
import { useUnsavedChanges, coordinateUnsaved } from "../../unsavedChanges";
import { Modal } from "../../Modal";
import { useSaveOperation, mergeAcknowledged } from "../../draftSave";
import { flushSync } from "react-dom";
import { commands, onQuestionsChanged } from "../../service";
import { useEffect, useRef, useState } from "react";
import {
  ArrowRight,
  BookOpen,
  ClipboardList,
  Download,
  LoaderCircle,
  Plus,
  Save,
} from "lucide-react";
import { recommendationLabels, type Question } from "../../shared/types";
import { Tags, Button, Field, difficultyName, ListInput } from "../../shared/ui";
import { Preview } from "../../components/Preview";
import { downloadTemplate } from "../content/downloadTemplate";

function mathBlock(rows: string[]) {
  return '<math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mrow><mo stretchy="true" fence="true" form="prefix">{</mo><mtable columnalign="left">' +
    rows.map(row => '<mtr><mtd><mrow>' + row + '</mrow></mtd></mtr>').join('') + '</mtable></mrow></math>';
}

const answerTemplates = [
  ['简答+详析分层','<div class="answer-key"><p></p></div><div class="answer-solution"><p>解：</p></div>'],
  ['三行全等左大括号',mathBlock(['<mi>A</mi><mi>B</mi><mo>=</mo><mi>D</mi><mi>E</mi>', '<mo>∠</mo><mi>B</mi><mo>=</mo><mo>∠</mo><mi>E</mi>', '<mi>B</mi><mi>C</mi><mo>=</mo><mi>E</mi><mi>F</mi>'])],
  ['二元方程组',mathBlock(['<mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>3</mn>','<mi>x</mi><mo>−</mo><mi>y</mi><mo>=</mo><mn>1</mn>'])],
  ['∵/∴ 推理阶梯','<p>∵ </p><p>∴ </p>'],
  ['分式方程检验块','<p>检验：当 </p><p>所以原方程的解为 </p>'],
] as const;

export function QuestionEditor({
  question,
  selected,
  onAdd,
  onClose,
  onSaved,
  toast,
  onOpen,
  onMistakesChanged,
}: {
  question: Question;
  selected: number[];
  onAdd: (id: number) => void;
  onClose: () => void;
  onSaved: (q: Question) => void;
  toast: (m: string, e?: boolean) => void;
  onOpen: (id: number) => void;
  onMistakesChanged: () => void;
}) {
  const [baseline, setBaseline] = useState(question);
  const creating = baseline.id === 0;
  const [draft, setDraft] = useState<Question>(question);
  const draftRef = useRef(draft);
  const answerInput = useRef<HTMLTextAreaElement>(null);
  const usedAnswerCaret = useRef(false);
  draftRef.current = draft;
  const baselineRef = useRef(baseline);
  baselineRef.current = baseline;
  const [tab, setTab] = useState<"preview" | "edit" | "answer" | "notes">(
    creating ? "edit" : "preview",
  );
  const [recommendations, setRecommendations] = useState<Question[]>([]);
  const [recommendationRefs, setRecommendationRefs] = useState<Question[] | undefined>(undefined);
  const [mistakeState, setMistakeState] = useState<"idle" | "adding" | "added">("idle");
  const [recommendationRefresh, refreshRecommendations] = useState(0);
  const [recommendationStatus, setRecommendationStatus] = useState("");
  const [modelLabels, setModelLabels] = useState<string[]>(() => question.preview_models ?? []);
  useEffect(() => {
    if (creating || question.id < 1) {
      setModelLabels([]);
      return;
    }
    const controller = new AbortController();
    commands.retrieval_question({ id: question.id }, controller.signal).then(
      (info) => {
        if (!controller.signal.aborted && Array.isArray(info.model_labels)) {
          setModelLabels(info.model_labels);
        }
      },
      () => {},
    );
    return () => controller.abort();
  }, [creating, question.id, question.revision, recommendationRefresh]);
  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.curriculum || change.recommendations) return;
        if (!change.ids || change.ids.includes(question.id)) refreshRecommendations((n) => n + 1);
      }),
    [question.id],
  );
  useEffect(() => {
    if (tab !== "notes" || question.id < 1) return;
    const controller = new AbortController();
    setRecommendations([]);
    setRecommendationRefs(undefined);
    setRecommendationStatus("正在查找整题参考…");
    commands.recommendations_list({questionId: question.id, limit: 12}, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        setRecommendations(result.items);
        setRecommendationRefs(result.references || []);
        setRecommendationStatus("当前没有达到推荐条件的题目。");
      }
    }, e => {
      if (!controller.signal.aborted) setRecommendationStatus("读取推荐失败：" + (e as Error).message);
    });
    return () => controller.abort();
  }, [tab, question.id, question.revision, recommendationRefresh]);
  const update = <K extends keyof Question>(key: K, value: Question[K]) =>
    setDraft((d) => ({ ...d, [key]: value }));
  const operation = useSaveOperation(async () => {
    const submitted = draftRef.current;
    const base = baselineRef.current;
    const creating = base.id === 0;
    try {
      const patch = Object.fromEntries(
        Object.entries(submitted).filter(
          ([key, value]) => JSON.stringify(value) !== JSON.stringify(base[key as keyof Question]),
        ),
      );
      if (!creating && !base.revision) throw new Error("缺少题目版本，请重新打开题目后保存");
      const result = creating
        ? await commands.question_create({ changes: patch })
        : await commands.question_update({
            id: base.id,
            expectedRevision: base.revision!,
            changes: patch,
          });
      if (!operation.alive.current) return false;
      flushSync(() => {
        setBaseline(result);
        setDraft((current) => mergeAcknowledged(submitted, current, result));
        onSaved(result);
      });
      toast(creating ? "题目已创建" : "题目修改已保存");
      return true;
    } catch (e) {
      if (operation.alive.current) toast((e as Error).message, true);
      return false;
    }
  });
  const { save, saving } = operation;
  const dirty = JSON.stringify(draft) !== JSON.stringify(baseline);
  useUnsavedChanges(
    "editor",
    dirty,
    save,
    () => setDraft(baselineRef.current),
    () => operation.pending.current,
  );
  const closeEditor = () => {
    void coordinateUnsaved(onClose, (key) => key === "editor");
  };
  const addMistake = async () => {
    if (mistakeState !== "idle") return;
    setMistakeState("adding");
    try {
      await commands.mistakes_create({ patch: { question_id: question.id } });
      setMistakeState("added");
      onMistakesChanged();
      toast("已加入错题本");
    } catch (e) {
      setMistakeState("idle");
      toast((e as Error).message, true);
    }
  };
  return (
    <Modal title={creating ? "手工创建题目" : "题目详情"} wide onClose={closeEditor}>
      <div className="detail-header">
        <div>
          <span className="eyebrow">QUESTION {String(question.id).padStart(4, "0")}</span>
          <Tags values={modelLabels} />
        </div>
        <div className="detail-buttons">
          <Button className="primary" disabled={creating} onClick={() => onAdd(question.id)}>
            <ClipboardList size={16} /> {selected.includes(question.id) ? "已入题篮" : "加入题篮"}
          </Button>
          <Button disabled={creating} onClick={() => downloadTemplate([question.id], toast)}>
            <Download size={16} /> 导出填写模板
          </Button>
          <Button disabled={creating || mistakeState !== "idle"} onClick={addMistake}>
            {mistakeState === "adding" ? (
              <LoaderCircle size={16} className="spin" />
            ) : (
              <Plus size={16} />
            )}{" "}
            {mistakeState === "added"
              ? "已加入错题本"
              : mistakeState === "adding"
                ? "正在加入…"
                : "加入错题本"}
          </Button>
        </div>
      </div>
      {!creating && <QuestionPlacement id={question.id}/>}
      <div className="tabs">
        {(
          [
            ["preview", "题目预览"],
            ["edit", "内容与分类"],
            ["answer", "答案与 LaTeX"],
            ["notes", "教学笔记"],
          ] as const
        ).map(([id, name]) => (
          <button className={tab === id ? "active" : ""} key={id} onClick={() => setTab(id)}>
            {name}
          </button>
        ))}
      </div>
      {tab === "preview" && (
        <div className="detail-preview">
          <Preview question={draft} autoHeight />
          {draft.answer_html && (
            <details>
              <summary>展开参考答案</summary>
              <Preview html={draft.answer_html} answer title="答案预览" />
            </details>
          )}
          {!creating && !draft.answer_html?.trim() && !dirty && <TeacherAnswerPreview id={draft.id}/> }
          {draft.transcription_status && (
            <p className="help-text">
              文字化状态：
              {draft.transcription_status === "pending"
                ? "待校对，保留原始题目"
                : draft.transcription_status === "reviewed"
                  ? "已核对"
                  : draft.transcription_status === "original_text"
                    ? "原生文字"
                    : "已提取，待核对"}
              {draft.transcription_warnings?.length
                ? "；" + draft.transcription_warnings.join("；")
                : ""}
            </p>
          )}
          {draft.source_pages && (
            <details>
              <summary>查看来源原稿</summary>
              {draft.source_pages.map((p, i) => (
                <Preview
                  key={p.id || i}
                  html={p.html}
                  height={350}
                  title={`来源原稿第${i + 1}页`}
                />
              ))}
            </details>
          )}
          <div className="source-line">
            来源：{question.source_key || "本地题库"} · 版本 {question.revision || 1}
          </div>
        </div>
      )}
      {tab === "edit" && (
        <div className="form-grid">
          <Field label="难度">
            <select
              value={draft.difficulty || ""}
              onChange={(e) => update("difficulty", Number(e.target.value))}
            >
              {!draft.difficulty && (
                <option value="" disabled>
                  未标注
                </option>
              )}
              {[1, 2, 3, 4, 5].map((n) => (
                <option key={n} value={n}>
                  {n} · {difficultyName(n)}
                </option>
              ))}
            </select>
          </Field>
          {(["group", "chapter", "lesson"] as const).map((key, i) => (
            <Field key={key} label={["分组", "章节", "课时"][i]}>
              <input value={draft[key] || ""} onChange={(e) => update(key, e.target.value)} />
            </Field>
          ))}
          <Field label="解题方法" hint="多个方法用逗号或顿号分隔">
            <ListInput values={draft.methods || []} onChange={(v) => update("methods", v)} />
          </Field>
          {draft.pages?.length ? (
            draft.pages.map((p, i) => (
              <div className="full" key={p.id || i}>
                <Field label={draft.pages!.length === 1 ? "题干 HTML" : `第 ${i + 1} 页 HTML`}>
                  <textarea
                    className="code-input"
                    rows={5}
                    value={p.html}
                    onChange={(e) =>
                      update(
                        "pages",
                        draft.pages!.map((v, j) => (j === i ? { ...v, html: e.target.value } : v)),
                      )
                    }
                  />
                </Field>
              </div>
            ))
          ) : (
            <div className="full">
              <Field label="题干 HTML">
                <textarea
                  className="code-input"
                  rows={8}
                  value={draft.stem_html || ""}
                  onChange={(e) => update("stem_html", e.target.value)}
                />
              </Field>
            </div>
          )}
          <label className="check-label full">
            <input
              type="checkbox"
              checked={draft.reviewed || false}
              onChange={(e) => update("reviewed", e.target.checked)}
            />
            {" 已人工核对题目内容"}
          </label>
        </div>
      )}
      {!creating && tab === "answer" && <SolutionDraftPanel question={baseline} disabled={dirty||operation.saving} onSaved={q=>{setBaseline(q);setDraft(q);onSaved(q);}}/>}
      {tab === "answer" && (
        <div className="stack">
          <div role="group" aria-label="插入答案模板" style={{display:"flex",flexWrap:"wrap",gap:6}}>
            {answerTemplates.map(([label, html]) => <Button key={label} onClick={() => {
              const input = answerInput.current;
              if (!input) return;
              const start = usedAnswerCaret.current ? input.selectionStart : input.value.length;
              const end = usedAnswerCaret.current ? input.selectionEnd : start;
              flushSync(() => update("answer_html", input.value.slice(0,start) + html + input.value.slice(end)));
              input.focus();
              input.setSelectionRange(start + html.length,start + html.length);
            }}>{label}</Button>)}
          </div>
          <Field label="参考答案 HTML">
            <textarea
              rows={8}
              className="code-input"
              value={draft.answer_html || ""}
              ref={answerInput}
              onFocus={() => { usedAnswerCaret.current = true; }}
              onChange={(e) => update("answer_html", e.target.value)}
            />
          </Field>
          <Preview html={draft.answer_html} answer title="答案编辑预览" />
          <Field label="LaTeX 源码" hint="保存公式源码，便于后续排版与校对。">
            <textarea
              rows={5}
              className="code-input"
              value={draft.latex || ""}
              onChange={(e) => update("latex", e.target.value)}
            />
          </Field>
        </div>
      )}
      {tab === "notes" && (
        <div className="stack">
          <Field label="教学笔记" hint="记录讲解思路、易错提醒或课堂反馈。">
            <textarea
              rows={9}
              value={draft.notes || ""}
              onChange={(e) => update("notes", e.target.value)}
              placeholder="例如：先引导学生寻找等量关系，再讨论两种解法…"
            />
          </Field>
          <h4>相似练习</h4>
          {recommendations.length ? (
            recommendations.slice(0, 5).map((r) => (
              <div key={r.id}><button className="recommendation" onClick={() => onOpen(r.id)}>
                <BookOpen size={17} />
                <div>
                  <b>查看题目 {r.id}</b>
                  <Tags values={r.preview_models} />
                  <small className="recommendation-reason">
                    {r.original_scope && `${r.original_scope} → ${r.candidate_scope} · `}{r.recommendation_group} · {r.recommendation_tier && recommendationLabels[r.recommendation_tier]} · {r.recommendation_reason}
                  </small>
                </div>
                <span>
                  {difficultyName(r.difficulty)} <ArrowRight size={13} />
                </span>
              </button><RecommendationFeedbackButtons original={question.id} candidate={r.id} originalScope={r.original_scope} candidateScope={r.candidate_scope}/></div>
            ))
          ) : (
            <p className="muted">
              {recommendationStatus}
            </p>
          )}
        </div>
      )}
      {tab === "notes" && !creating && (
        <>
          <RelatedPractice id={question.id} onOpen={onOpen} references={recommendationRefs} />
          <CurriculumBrowse id={question.id} onOpen={onOpen} onAdd={onAdd} selected={selected} />
        </>
      )}
      <div className="modal-actions">
        <span className="muted">修改会保存在本机题库</span>
        <Button onClick={closeEditor}>关闭</Button>
        <Button className="primary" disabled={saving} onClick={save}>
          {saving ? <LoaderCircle size={16} className="spin" /> : <Save size={16} />} 保存修改
        </Button>
      </div>
    </Modal>
  );
}
