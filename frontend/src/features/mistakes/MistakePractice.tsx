import {RecommendationFeedbackButtons,RelatedPractice} from '../retrieval/RetrievalControls';
import {CurriculumBrowse} from '../curriculum/CurriculumControls';
import {useEffect, useRef, useState} from 'react';
import {flushSync} from 'react-dom';
import {Modal} from '../../Modal';
import {useSaveOperation} from '../../draftSave';
import {commands, onQuestionsChanged} from '../../service';
import type {MistakePractice, PracticeAssessment, PracticeFields, PracticeItem, PracticePatch, Question} from '../../shared/types';
import {assessmentLabels, ErrorContext, PracticeCoverage, QuestionPreview, relevantScopes} from './PracticeCoverage';
import {Button, Field} from '../../shared/ui';
import {coordinateUnsaved, useUnsavedChanges} from '../../unsavedChanges';
import './practice.css';

type Draft = {
  snapshot: MistakePractice; item?: PracticeItem; pick: boolean; replace?: PracticeItem;
  fields: PracticeFields & {assessment: PracticeAssessment; error_basis: string};
};

function QuestionPicker({snapshot, replaceId, onPick}: {
  snapshot: MistakePractice; replaceId?: number; onPick: (question: Question) => void;
}) {
  const [input, setInput] = useState('');
  const [search, setSearch] = useState<{text: string; page: number} | null>(null);
  const [result, setResult] = useState<{items: Question[]; total: number} | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const composingRef = useRef(false);
  const size = 8;
  useEffect(() => {
    if (!search) return;
    const controller = new AbortController();
    const {signal} = controller;
    setLoading(true); setError('');
    const filter = {q: search.text, page: search.page, page_size: size};
    async function load() {
      try {
        const data = await commands.questions_list({filter}, signal);
        if (!signal.aborted) setResult(data);
      } catch (e) {
        if (!signal.aborted) setError((e as Error).message);
      } finally {
        if (!signal.aborted) setLoading(false);
      }
    }
    void load();
    return () => controller.abort();
  }, [search]);
  return <section className="practice-picker" aria-label="选择本库题">
    <form className="practice-search" onSubmit={e => {
      e.preventDefault();
      if (composingRef.current) return;
      if (input.trim()) setSearch({text: input.trim(), page: 1});
    }}>
      <input aria-label="搜索题号、教材节名或模型" placeholder="搜索题号、教材节名或模型" value={input}
        onCompositionStart={() => { composingRef.current = true; }}
        onCompositionEnd={e => { composingRef.current = false; setInput(e.currentTarget.value); }}
        onKeyDown={e => {
          if (e.key === 'Enter' && (composingRef.current || e.nativeEvent.isComposing || e.keyCode === 229)) {
            e.preventDefault();
          }
        }}
        onChange={e => setInput(e.target.value)} />
      <Button type="submit" disabled={!input.trim()}>搜索题库</Button>
    </form>
    {error && <p className="note-error" role="alert">题库搜索失败：{error}</p>}
    {loading && !result && !error && <p role="status">正在搜索…</p>}
    {result && <div aria-busy={loading} style={loading ? {opacity: 0.62} : undefined}>
      {!result.items.length && <p>没有匹配的本库题。</p>}
      {result.items.map(q => {
        const reason = q.id === snapshot.question_id ? '原错题' : q.id === replaceId ? '待替换题'
          : snapshot.items.some(item => item.question_id === q.id && item.state === 'confirmed') ? '已确认' : '';
        return <div key={q.id} className="practice-search-result">
          <div><b>题 {q.id}</b> {q.plain_text?.slice(0, 110) || q.lesson}
            <QuestionPreview question={q} label={'题 ' + q.id} /></div>
          <Button disabled={!!reason} onClick={() => onPick(q)}>
            {reason || '选用此题'}
          </Button>
        </div>;
      })}
      {search && result.total > size && <div className="practice-actions">
        <Button disabled={search.page === 1} onClick={() => setSearch({...search, page: search.page - 1})}>上一页</Button>
        <span>{search.page} / {Math.ceil(result.total / size)}</span>
        <Button disabled={search.page * size >= result.total} onClick={() => setSearch({...search, page: search.page + 1})}>下一页</Button>
      </div>}
    </div>}
  </section>;
}

function PracticeEditor({draft, original, onClose, onSaved, onReload}: {
  draft: Draft; original: Question; onClose: () => void; onSaved: (list: MistakePractice) => void;
  onReload: () => void;
}) {
  const {snapshot, item, replace} = draft;
  const [chosen, setChosen] = useState<Question | null>(draft.pick ? null : item?.question ?? null);
  const [picking, setPicking] = useState(draft.pick);
  const [fields, setFields] = useState(draft.fields);
  const [error, setError] = useState('');
  const revision = chosen?.id === item?.question_id && item ? item.candidate_revision : chosen?.revision;
  const valid = !!chosen && revision != null && !!fields.original_scope.trim() &&
    !!fields.candidate_scope.trim() && (fields.assessment === 'mismatch' || !!fields.step.trim()) &&
    (fields.assessment === 'unassessed' || !!fields.error_basis.trim());
  const dirty = (draft.pick && !!chosen) || Object.keys(fields).some(
    key => fields[key as keyof typeof fields] !== draft.fields[key as keyof typeof fields],
  );
  const op = useSaveOperation(async () => {
    if (!valid || !chosen || revision == null) {
      setError('请填写配练范围和共同步骤，判断错因对应程度时还需要填写依据。');
      return false;
    }
    setError('');
    try {
      const data = await commands.mistake_practice_update({mistakeId: snapshot.mistake_id, patch: {
        ...fields, state: 'confirmed', question_id: chosen.id, expected_version: snapshot.version,
        mistake_token: snapshot.mistake_token, original_revision: snapshot.original_revision,
        candidate_revision: revision, expected_error_context: snapshot.error_context_token,
        ...(replace && {replace_question_id: replace.question_id, replace_revision: replace.candidate_revision}),
      }});
      if (op.alive.current) flushSync(() => { onSaved(data); onClose(); });
      return true;
    } catch (e) {
      if (op.alive.current) setError((e as Error).message);
      return false;
    }
  });
  const draftKey = 'mistake-practice:' + snapshot.mistake_id;
  useUnsavedChanges(draftKey, !!dirty, op.save, onClose, () => op.pending.current);
  const close = () => void coordinateUnsaved(onClose, key => key === draftKey);
  const title = replace ? '替换推荐题' : draft.pick ? '从本库添加类题' : '校订推荐题';
  return <Modal title={title} onClose={close} closable={!op.saving} wide>
    <div className="practice-editor">
      <ErrorContext context={snapshot.error_context} />
      <QuestionPreview question={original} label={'原错题 ' + original.id} />
      {replace && <p>将替换题 {replace.question_id}，确认后原推荐可在“已移除”中恢复。</p>}
      {picking ? <QuestionPicker snapshot={snapshot} replaceId={replace?.question_id} onPick={q => {
        if (chosen && q.id !== chosen.id) setFields({...fields, candidate_scope:'整题', step:'', assessment:'unassessed', error_basis:''});
        setChosen(q); setPicking(false); setError('');
      }} /> : chosen && <div className="practice-choice">
        <strong>候选题 {chosen.id}</strong>
        <QuestionPreview key={chosen.id} question={chosen} label={'候选题 ' + chosen.id} />
        {draft.pick && <Button disabled={op.saving} onClick={() => setPicking(true)}>重新选题</Button>}
      </div>}
      {item && <PracticeCoverage item={item} />}
      <div className="practice-fields">
        <Field label="原错题范围"><input maxLength={200} value={fields.original_scope} placeholder="整题或第（2）问"
          onChange={e => setFields({...fields, original_scope: e.target.value})} disabled={op.saving} /></Field>
        <Field label="候选题范围"><input maxLength={200} value={fields.candidate_scope} placeholder="整题或第（1）问"
          onChange={e => setFields({...fields, candidate_scope: e.target.value})} disabled={op.saving} /></Field>
      </div>
      <Field label={fields.assessment === 'mismatch' ? '共同关键步骤（可留空）' : '共同关键步骤'}><textarea rows={3} maxLength={1000} value={fields.step} disabled={op.saving}
        placeholder="写下这两道题共同练习的具体步骤" onChange={e => setFields({...fields, step: e.target.value})} /></Field>
      {item?.assessment_stale && <p className="practice-status changed">原有错因判断待复核　{assessmentLabels[item.assessment ?? 'unassessed']}　{item.error_basis}</p>}
      <Field label="与本次错因的对应程度"><select disabled={op.saving} value={fields.assessment}
        onChange={e => setFields({...fields, assessment: e.target.value as PracticeAssessment})}>
        {Object.entries(assessmentLabels).map(([value, label]) => <option value={value} key={value}>{label}</option>)}
      </select></Field>
      <Field label={fields.assessment === 'unassessed' ? '错因判断依据（选填）' : '错因判断依据（必填）'}>
        <textarea rows={2} maxLength={1000} value={fields.error_basis} disabled={op.saving}
          placeholder="学生错在哪一步？候选的哪些问能练到，哪些仍需补练？"
          onChange={e => setFields({...fields, error_basis:e.target.value})} />
      </Field>
      {error && <div className="error-panel" role="alert">保存失败：{error}
        <Button onClick={() => { onClose(); onReload(); }}>放弃草稿并重新读取</Button>
      </div>}
      <div className="practice-actions">
        <Button disabled={op.saving} onClick={close}>返回</Button>
        <Button className="primary" disabled={op.saving || picking || !valid} onClick={() => void op.save()}>
          {op.saving ? '正在保存…' : '确认并保存'}
        </Button>
      </div>
    </div>
  </Modal>;
}

export function MistakePracticePanel({mistakeId, original, basketIds, onAdd, onClose, onEditQuestion}: {
  mistakeId: number; original: Question; basketIds: Set<number>; onAdd: (id: number) => void; onClose: () => void;
  onEditQuestion: (id: number) => void;
}) {
  const [list, setList] = useState<MistakePractice | null>(null);
  const [loadError, setLoadError] = useState('');
  const [updateError, setUpdateError] = useState('');
  const [draft, setDraft] = useState<Draft | null>(null);
  const [scope, setScope] = useState('');
  const [refresh, setRefresh] = useState(0);
  const latest = useRef(0);
  const reload = () => setRefresh(count => count + 1);
  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (change.taxonomy || change.curriculum || change.recommendations) return;
        reload();
      }),
    [],
  );
  useEffect(() => {
    const run = ++latest.current, controller = new AbortController();
    setLoadError(''); setList(null); setUpdateError('');
    void commands.mistake_practice_list({mistakeId}, controller.signal).then(data => {
      if (run === latest.current && !controller.signal.aborted) setList(data);
    }, e => {
      if (run === latest.current && !controller.signal.aborted) setLoadError(e.message);
    });
    return () => controller.abort();
  }, [mistakeId, refresh]);
  function receive(data: MistakePractice) {
    latest.current++;
    setList(data); setUpdateError(''); setLoadError('');
  }
  const change = useSaveOperation(async (item: PracticeItem, state: PracticePatch['state']) => {
    if (!list) return;
    setUpdateError('');
    try {
      const result = await commands.mistake_practice_update({mistakeId, patch: {
        question_id: item.question_id, state, expected_version: list.version, mistake_token: list.mistake_token,
        original_revision: list.original_revision, candidate_revision: item.candidate_revision,
        original_scope: item.original_scope, candidate_scope: item.candidate_scope, step: item.step,
      }});
      if (change.alive.current) receive(result);
    } catch (e) {
      if (change.alive.current) setUpdateError((e as Error).message);
    }
  });
  const visible = list?.items.filter(item => item.state !== 'hidden' && !item.missing) ?? [];
  const mismatches = visible.filter(item => item.assessment === 'mismatch' && !item.needs_review);
  const items = visible.filter(item => !mismatches.includes(item));
  const removed = list?.items.filter(item => item.state === 'hidden' || item.missing) ?? [];
  const originalScopes = list?.original_scopes ?? [];
  const scopes = [...new Set([...originalScopes, ...items.flatMap(item => relevantScopes(item))])];
  const active = scopes.includes(scope) ? scope : '';
  const scopedItems = active ? items.filter(item => relevantScopes(item).includes(active)) : items;
  const openEditor = (pick: boolean, item?: PracticeItem) => {
    if (!list) return;
    const previous = !pick && !item?.assessment_stale ? item : undefined;
    setDraft({snapshot: list, item: pick ? undefined : item, pick, replace: pick ? item : undefined,
      fields: {original_scope: (pick ? active : item?.original_scope) || '整题', candidate_scope: pick ? '整题' : item?.candidate_scope || '整题',
        step: pick ? '' : item?.step || '', assessment: previous?.assessment ?? 'unassessed', error_basis: previous?.error_basis ?? ''}});
  };
  return <>
    <Modal title={'相似练习 · 错题 ' + original.id} wide closable={!change.saving} onClose={onClose}>
      <div className="practice-panel">
        <QuestionPreview question={original} label={'原错题 ' + original.id} />
        <ErrorContext context={list?.error_context} />
        <div className="practice-toolbar">
          {scopes.length > 0 && <label>原错题范围 <select value={active} onChange={e => setScope(e.target.value)}>
            <option value="">整题查看 · 全部范围</option>
            {scopes.map(value => <option key={value}>{value}</option>)}
          </select></label>}
          <Button disabled={!list || change.saving} onClick={() => openEditor(true)}>从本库添加类题</Button>
        </div>
        {loadError ? <div role="alert" className="error-panel">读取推荐失败：{loadError} <Button onClick={reload}>重新读取</Button></div>
          : !list && <p role="status">正在查找相似练习…</p>}
        {updateError && <div className="error-panel" role="alert">更新推荐失败：{updateError} <Button onClick={reload}>重新读取</Button></div>}
        {list && !scopedItems.length && <p>{active || '当前'}有效同类证据不足，暂不推荐。可主动浏览同教材内容或从本库选择。</p>}
        {scopedItems.map(item =>
          <article className="practice-candidate" key={item.question_id} aria-label={'推荐题 ' + item.question_id}>
            <header><strong>题 {item.question_id}</strong>
              <span className={'practice-status' + (item.needs_review ? ' changed' : '')}>
                {item.assessment_stale ? '错因判断待复核' : item.needs_review ? '题目已更新，待复核' : item.state === 'confirmed' ? '教师已确认' : '自动推荐，待核对'}
              </span></header>
            <PracticeCoverage item={item} />
            {item.source === 'teacher' && <div className="practice-note">
              <p><b>教师布置范围</b>　原题{item.original_scope} → 候选{item.candidate_scope}</p>
              <p>{item.step}</p>
            </div>}
            <div className="practice-note">
              <b>{item.assessment_stale ? '上次错因判断' : '与本次错因的对应程度'}</b>　{assessmentLabels[item.assessment ?? 'unassessed']}
              {item.error_basis && <p>{item.error_basis}</p>}
            </div>
            {item.question && <QuestionPreview question={item.question} label={'候选题 ' + item.question_id} />}
            <RecommendationFeedbackButtons original={original.id} candidate={item.question_id} originalScope={item.original_scope} candidateScope={item.candidate_scope}/>
            <div className="practice-actions">
              <Button disabled={change.saving || !item.question || basketIds.has(item.question_id)} onClick={() => onAdd(item.question_id)}>
                {basketIds.has(item.question_id) ? '整题已入题篮' : '整题加入题篮'}</Button>
              <Button disabled={change.saving} onClick={() => openEditor(false, item)}>
                {item.state === 'confirmed' && !item.needs_review ? '编辑推荐' : '核对并确认'}</Button>
              <Button disabled={change.saving} onClick={() => openEditor(true, item)}>替换</Button>
              <Button disabled={change.saving || !item.question} onClick={() => onEditQuestion(item.question_id)}>编辑题目</Button>
              <Button disabled={change.saving} onClick={() => void change.save(item, 'hidden')}>移除推荐</Button>
            </div>
          </article>)}
        {!!mismatches.length && <details className="practice-removed"><summary>教师判定不对应本次错因（{mismatches.length}）</summary>
          {mismatches.map(item => <div key={item.question_id} className="practice-search-result">
            <div><b>题 {item.question_id} · {item.candidate_scope}</b><p>{item.error_basis}</p></div>
            <Button disabled={change.saving} onClick={() => openEditor(false, item)}>重新判断</Button>
          </div>)}
        </details>}
        {removed.length > 0 && <details className="practice-removed"><summary>已移除或失效（{removed.length}）</summary>
          {removed.map(item => <div key={item.question_id} className="practice-search-result">
            <span>题 {item.question_id} · {item.missing ? '候选题已删除' : item.candidate_scope}</span>
            {item.missing ? <Button disabled={change.saving} onClick={() => void change.save(item, 'auto')}>清除失效记录</Button>
              : <Button disabled={change.saving} onClick={() => {
                if (item.restore_state === 'confirmed' && item.needs_review) openEditor(false, item);
                else void change.save(item, item.restore_state ?? 'auto');
              }}>恢复推荐</Button>}
          </div>)}
        </details>}
        <RelatedPractice id={original.id} onOpen={onEditQuestion} />
        <CurriculumBrowse
          id={original.id}
          onOpen={onEditQuestion}
          onAdd={onAdd}
          selected={[...basketIds]}
        />
      </div>
    </Modal>
    {draft && <PracticeEditor original={original} draft={draft} onClose={() => setDraft(null)} onSaved={receive} onReload={reload} />}
  </>;
}
