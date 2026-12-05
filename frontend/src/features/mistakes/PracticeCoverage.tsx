import {useState} from 'react';
import {BasketQuestionPreview} from '../../components/Preview';
import {recommendationLabels} from '../../shared/types';
import type {PracticeAssessment, PracticeErrorContext, PracticeItem, Question} from '../../shared/types';

export const assessmentLabels: Record<PracticeAssessment, string> = {
  unassessed: '尚未判断', full: '完全对应', partial: '部分对应', mismatch: '不对应',
};

export function ErrorContext({context}: {context?: PracticeErrorContext}) {
  if (!context) return null;
  const notes = context.review_notes.filter(Boolean);
  return <section className="practice-error-context" aria-label="本次错题记录">
    <strong>本次错题记录</strong>
    {context.cause && <p>已记错因　{context.cause}</p>}
    {context.notes && <p>笔记　{context.notes}</p>}
    {notes.length > 0 && <details><summary>复习记录（{notes.length}）</summary>
      <ul>{notes.map((note, i) => <li key={i}>{note}</li>)}</ul>
    </details>}
    {!context.cause && !context.notes && !notes.length && <p>暂无错因或笔记，可结合学生作答核对。</p>}
  </section>;
}

export function relevantScopes(item: PracticeItem) {
  return item.original_scope.split(/[、，,]/).map(scope => scope.trim()).filter(Boolean);
}

export function QuestionPreview({question, label}: {question: Question; label: string}) {
  const [expanded, setExpanded] = useState(false);
  return <div>
    <button type="button" className="practice-preview-link" aria-expanded={expanded}
      onClick={() => setExpanded(!expanded)}>{expanded ? '收起' : '预览'}{label}</button>
    {expanded && <BasketQuestionPreview question={question} />}
  </div>;
}

export function PracticeCoverage({item, showConfirmed = false}: {
  item: Pick<Question, 'recommendation_tier' | 'recommendation_reason' | 'original_scope' | 'candidate_scope'>; showConfirmed?: boolean;
}) {
  const label = item.recommendation_tier && recommendationLabels[item.recommendation_tier];
  return <section className="practice-coverage" aria-label="推荐依据">
    {label && (showConfirmed || item.recommendation_tier !== 'confirmed') && <strong className="practice-tier">{label}</strong>}
    {item.original_scope && <p>原题{item.original_scope} → 候选{item.candidate_scope}</p>}
    {item.recommendation_reason && <p>{item.recommendation_reason}</p>}
  </section>;
}
