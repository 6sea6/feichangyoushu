type RecordVersion = { id: number; revision?: number };

type Entry<Q> = {
  revision: number;
  card?: Q;
  detail?: Q;
  error?: string;
  pendingCards?: Promise<void>;
  pendingDetail?: Promise<Q>;
};

// A card carries the computed preview type. Only question_get and a successful
// editor save supply the complete record, including original pages and LaTeX.
export function createQuestionStore<Q extends RecordVersion>(
  readDetail: (id: number) => Promise<Q>,
  readCards: (ids: number[]) => Promise<Q[]>,
) {
  const entries = new Map<number, Entry<Q>>();
  const pins = new Map<number, number>();
  const evictAfterRelease = new Set<number>();
  const listeners = new Set<(ids?: readonly number[]) => void>();
  // List and mistake queries only learn which IDs they contain when they finish.
  const snapshots = new Set<Map<number, 'changed' | 'released'>>();
  let disposed = false;
  const notify = (ids?: readonly number[]) => { for (const listener of listeners) listener(ids); };
  const changed = () => new Error('题目或工作区已更新，请重新读取');
  function entry(id: number) {
    const existing = entries.get(id);
    if (existing) entries.delete(id);
    const value = existing ?? { revision: -1 };
    entries.set(id, value);
    return value;
  }
  function trim() {
    if (entries.size <= pins.size + 128) return;
    for (const [id, item] of entries) {
      if (!pins.has(id) && !item.pendingCards && !item.pendingDetail) entries.delete(id);
      if (entries.size <= pins.size + 128) break;
    }
  }
  function merge(item: Entry<Q>, value: Q, kind: 'card' | 'detail') {
    const revision = value.revision ?? 0;
    if (revision < item.revision) return;
    if (revision > item.revision) {
      item.revision = revision;
      item.card = undefined;
      item.detail = undefined;
    }
    item[kind] ??= value;
    if (kind === 'card') item.error = undefined;
  }
  function detail(id: number): Promise<Q> {
    if (disposed) return Promise.reject(changed());
    const item = entry(id);
    if (item.detail) return Promise.resolve(item.detail);
    if (item.pendingDetail) return item.pendingDetail;
    const pending = readDetail(id).then(value => {
      if (entries.get(id) !== item || value.id !== id) throw changed();
      const card = item.card;
      merge(item, value, 'detail');
      if (card !== item.card) notify([id]);
      if (!item.detail) throw changed();
      return item.detail;
    }).finally(() => { item.pendingDetail = undefined; trim(); });
    item.pendingDetail = pending;
    return pending;
  }
  function loadCards(ids: readonly number[]): Promise<void> {
    if (disposed) return Promise.resolve();
    const missing = new Map<number, Entry<Q>>();
    const pending = new Set<Promise<void>>();
    for (const id of new Set(ids)) {
      const item = entry(id);
      if (item.card || item.error) continue;
      if (item.pendingCards) pending.add(item.pendingCards);
      else missing.set(id, item);
    }
    if (missing.size) {
      const finish = (rows: Q[], error?: string) => {
        const byId = new Map(rows.map(row => [row.id, row]));
        const updated: number[] = [];
        for (const [id, item] of missing) {
          if (entries.get(id) !== item) continue;
          item.pendingCards = undefined;
          const row = byId.get(id);
          if (row) merge(item, row, 'card');
          if (!item.card) item.error = error ?? (row ? changed().message : '题目不存在');
          updated.push(id);
        }
        if (updated.length) notify(updated);
        trim();
      };
      const batch = readCards([...missing.keys()]).then(
        rows => finish(rows), error => finish([], error instanceof Error ? error.message : String(error)),
      );
      for (const item of missing.values()) item.pendingCards = batch;
      pending.add(batch);
    }
    return Promise.all(pending).then(() => {});
  }
  // Protect late results of list/mistake requests from reintroducing an ID
  // invalidated or released while that query was running.
  async function readSnapshot<T>(read: () => Promise<T>, cards: (result: T) => readonly Q[]): Promise<T> {
    if (disposed) throw changed();
    const invalidated = new Map<number, 'changed' | 'released'>();
    snapshots.add(invalidated);
    try {
      const result = await read();
      if (!snapshots.has(invalidated)) throw changed();
      const rows = cards(result);
      // A list arriving behind a newer full read cannot supply a usable card
      // for that revision. Keep the caller's previous page until it retries.
      if (rows.some(row => {
        const item = entries.get(row.id);
        return invalidated.get(row.id) === 'changed' || (item && !item.card && item.revision > (row.revision ?? 0));
      })) throw changed();
      const updated: number[] = [];
      for (const row of rows) {
        if (invalidated.has(row.id)) continue;
        const item = entry(row.id);
        const previous = item.card;
        merge(item, row, 'card');
        if (item.card !== previous) updated.push(row.id);
      }
      if (updated.length) notify(updated);
      trim();
      return result;
    } finally { snapshots.delete(invalidated); }
  }
  function drop(id: number, reason: 'changed' | 'released') {
    entries.delete(id);
    for (const snapshot of snapshots) {
      if (reason === 'changed' || !snapshot.has(id)) snapshot.set(id, reason);
    }
  }
  function invalidate(ids?: readonly number[]) {
    if (ids) for (const id of ids) drop(id, 'changed');
    else { entries.clear(); snapshots.clear(); }
    notify(ids);
  }
  // Keep active pages (including large baskets) resident. A basket releases
  // removed IDs immediately unless another mounted view still needs them.
  function selection(evictRemoved = false) {
    let held = new Set<number>();
    return (ids: readonly number[]) => {
      if (disposed) return;
      const next = new Set(ids);
      for (const id of held) if (!next.has(id)) {
        const count = (pins.get(id) ?? 1) - 1;
        if (evictRemoved) evictAfterRelease.add(id);
        if (count) pins.set(id, count);
        else {
          pins.delete(id);
          if (evictAfterRelease.delete(id)) drop(id, 'released');
        }
      }
      for (const id of next) if (!held.has(id)) pins.set(id, (pins.get(id) ?? 0) + 1);
      held = next;
      trim();
    };
  }
  return {
    detail, loadCards, readSnapshot, invalidate, selection,
    dispose() {
      disposed = true;
      entries.clear();
      snapshots.clear();
      pins.clear();
      evictAfterRelease.clear();
      listeners.clear();
    },
    peek: (id: number) => entries.get(id)?.card,
    error: (id: number) => entries.get(id)?.error,
    retry(ids: readonly number[]) {
      for (const id of ids) {
        const item = entries.get(id);
        if (item) item.error = undefined;
      }
      return loadCards(ids);
    },
    rememberDetail(value: Q) {
      if (disposed) return;
      const item = entry(value.id);
      const previous = item.card;
      merge(item, value, 'detail');
      if (previous !== item.card) notify([value.id]);
      trim();
    },
    subscribe(listener: (ids?: readonly number[]) => void) {
      if (disposed) return () => {};
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
  };
}
