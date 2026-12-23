import {RecommendationFeedbackButtons,RelatedPractice} from '../retrieval/RetrievalControls';
import {CurriculumBrowse} from '../curriculum/CurriculumControls';
import { useEffect, useState } from "react";
import { Modal } from "../../Modal";
import { commands } from "../../service";
import { Button } from "../../shared/ui";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import type { Question } from "../../shared/types";
import { PracticeCoverage, QuestionPreview } from "../mistakes/PracticeCoverage";
import "../mistakes/practice.css";

const groups = ["全部", "巩固", "同类", "提升"] as const;
type Props = {
  questionId: number;
  store: QuestionStore;
  refresh: number;
  selected: number[];
  append: (ids: number[]) => void;
  onClose: () => void;
  onEdit: (id: number) => void;
};

export function LibraryPracticePanel({ questionId, store, refresh, selected, append, onClose, onEdit }: Props) {
  const { questions, errors } = useQuestionCards(store, [questionId], true);
  const original = questions[questionId];
  const [group, setGroup] = useState("全部");
  const [items, setItems] = useState<Question[] | null>(null);
  const [references, setReferences] = useState<Question[] | undefined>(undefined);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setItems(null);
    setReferences(undefined);
    setError("");
    commands.recommendations_list({ questionId, limit: 12 }, controller.signal).then(
      result => {
        if (!controller.signal.aborted) {
          setItems(result.items);
          setReferences(result.references || []);
        }
      },
      reason => { if (!controller.signal.aborted) setError(reason.message); },
    );
    return () => controller.abort();
  }, [questionId, refresh, retry]);

  const visible = items?.filter(q => group === "全部" || q.recommendation_group === group);
  return (
    <Modal title={`相似练习 · 题 ${questionId}`} wide onClose={onClose}>
      <div className="practice-panel">
        {original && <QuestionPreview question={original} label={`原题 ${questionId}`} />}
        {errors[questionId] && <div role="alert" className="error-panel">
          原题读取失败：{errors[questionId]} <Button onClick={() => void store.retry([questionId])}>重新读取原题</Button>
        </div>}
        <div className="practice-toolbar">
          <label>难度分组 <select aria-label="难度分组" value={group} onChange={e => setGroup(e.target.value)}>
            {groups.map(value => <option key={value}>{value}</option>)}
          </select></label>
        </div>
        {error ? <div role="alert" className="error-panel">
          读取推荐失败：{error} <Button onClick={() => setRetry(n => n + 1)}>重新读取</Button>
        </div> : !items && <p role="status">正在查找相似练习…</p>}
        {visible?.length === 0 && <p>{items?.length ? `当前推荐中没有“${group}”练习。` : "有效目标与结构证据不足，暂不推荐。可主动浏览同教材内容。"}</p>}
        {visible?.map(q => (
          <article className="practice-candidate" key={q.id} aria-label={`推荐题 ${q.id}`}>
            <header><strong>题 {q.id}</strong><span className="practice-status">{q.recommendation_group}</span></header>
            <PracticeCoverage item={q} showConfirmed />
            <QuestionPreview question={q} label={`候选题 ${q.id}`} />
            <RecommendationFeedbackButtons original={questionId} candidate={q.id} originalScope={q.original_scope} candidateScope={q.candidate_scope}/>
            <div className="practice-actions">
              <Button disabled={selected.includes(q.id)} onClick={() => append([q.id])}>
                {selected.includes(q.id) ? "整题已入题篮" : "整题加入题篮"}
              </Button>
              <Button onClick={() => onEdit(q.id)}>编辑题目</Button>
            </div>
          </article>
        ))}
        <RelatedPractice id={questionId} onOpen={onEdit} references={references} />
        <CurriculumBrowse
          id={questionId}
          onOpen={onEdit}
          selected={selected}
          onAdd={(id) => {
            if (!selected.includes(id)) append([id]);
          }}
        />
      </div>
    </Modal>
  );
}
