import {useEffect, useLayoutEffect, useMemo, useReducer, useRef} from 'react';
import type {Question} from './types';
import type {createQuestionStore} from './questionStore';

export type QuestionStore = ReturnType<typeof createQuestionStore<Question>>;

// Scores, row keys and display order have no bearing on which records must load.
export function useQuestionCards(store: QuestionStore, ids: readonly number[], load: boolean, evictRemoved = false) {
  const key = [...new Set(ids)].sort((a, b) => a - b).join(',');
  const members = useMemo(() => key ? key.split(',').map(Number) : [], [key]);
  const retain = useMemo(() => store.selection(evictRemoved), [store, evictRemoved]);
  const [version, refresh] = useReducer((value: number) => value + 1, 0);
  const activeSelection = useRef<typeof retain | null>(null);
  useLayoutEffect(() => {
    activeSelection.current = retain;
    return () => {
      activeSelection.current = null;
      // React can detach and reattach the same effects within one commit.
      // A real unmount releases its selection after that commit settles.
      queueMicrotask(() => { if (activeSelection.current !== retain) retain([]); });
    };
  }, [retain]);
  useLayoutEffect(() => {
    retain(members);
    const watched = new Set(members);
    const unsubscribe = store.subscribe(changed => {
      if (watched.size && (!changed || changed.some(id => watched.has(id)))) refresh();
    });
    refresh();
    return unsubscribe;
  }, [store, retain, members]);
  useEffect(() => {
    if (load && members.length) void store.loadCards(members);
  }, [store, members, load, version]);
  const questions: Record<number, Question> = {};
  const errors: Record<number, string> = {};
  for (const id of members) {
    const question = store.peek(id);
    if (question) questions[id] = question;
    const error = store.error(id);
    if (error) errors[id] = error;
  }
  return {questions, errors};
}
