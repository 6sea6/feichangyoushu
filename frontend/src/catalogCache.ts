// Scoped to one catalogue revision and workspace. Failed reads remain retryable.
export function createCatalogCache<Catalog, Question extends { id: number }>(
  readCatalog: () => Promise<Catalog>,
  readQuestion: (id: number) => Promise<Question>,
  readQuestionBatch?: (ids: number[]) => Promise<Question[]>,
) {
  let catalogRequest: Promise<Catalog> | undefined;
  const questions = new Map<number, Question>();
  const pending = new Map<number, Promise<Question>>();
  const versions = new Map<number, number>();
  const queue: (() => Promise<void>)[] = [];
  let clearEpoch = 0;
  let running = 0;
  const versionOf = (id: number) => (versions.get(id) ?? 0) + clearEpoch;
  const cacheQuestion = (item: Question, expectedVersion: number) => {
    if (versionOf(item.id) !== expectedVersion) return;
    questions.set(item.id, item);
    // Keep at most eight preview pages; revisiting does not grow memory without limit.
    while (questions.size > 128) questions.delete(questions.keys().next().value!);
  };
  const peek = (id: number) => {
    const value = questions.get(id);
    if (value !== undefined) {
      questions.delete(id);
      questions.set(id, value);
    }
    return value;
  };
  const pump = () => {
    while (running < 4 && queue.length) {
      const run = queue.shift()!;
      running++;
      void run().finally(() => {
        running--;
        pump();
      });
    }
  };
  const question = (id: number): Promise<Question> => {
    const value = peek(id);
    if (value !== undefined) return Promise.resolve(value);
    const existing = pending.get(id);
    if (existing) return existing;
    const expectedVersion = versionOf(id);
    const request = new Promise<Question>((resolve, reject) => {
      queue.push(async () => {
        try {
          const loaded = await readQuestion(id);
          cacheQuestion(loaded, expectedVersion);
          resolve(loaded);
        } catch (error) {
          reject(error);
        } finally {
          if (pending.get(id) === request) pending.delete(id);
        }
      });
    });
    pending.set(id, request);
    pump();
    return request;
  };
  const loadQuestions = async (ids: number[]): Promise<Record<number, Question>> => {
    const unique = Array.from(new Set(ids));
    const result: Record<number, Question> = {};
    const missing: number[] = [];
    const inflight: [number, Promise<Question>][] = [];
    for (const id of unique) {
      const cached = peek(id);
      if (cached !== undefined) {
        result[id] = cached;
        continue;
      }
      const existing = pending.get(id);
      if (existing) {
        inflight.push([id, existing]);
        continue;
      }
      missing.push(id);
    }
    if (missing.length) {
      if (readQuestionBatch) {
        const expectedVersions = new Map(missing.map(id => [id, versionOf(id)]));
        const batchPromise = readQuestionBatch(missing).then(items => new Map(items.map(item => [item.id, item])));
        for (const id of missing) {
          const expectedVersion = expectedVersions.get(id)!;
          const itemPromise = batchPromise.then(byId => {
            const found = byId.get(id);
            if (!found) throw new Error(`题目 ${id} 不存在或已被删除`);
            cacheQuestion(found, expectedVersion);
            return found;
          });
          pending.set(id, itemPromise);
          inflight.push([id, itemPromise]);
          void itemPromise.catch(() => {}).finally(() => {
            if (pending.get(id) === itemPromise) pending.delete(id);
          });
        }
      } else {
        for (const id of missing) {
          inflight.push([id, question(id)]);
        }
      }
    }
    const loaded = await Promise.all(
      inflight.map(async ([id, promise]) => [id, await promise] as const),
    );
    for (const [id, item] of loaded) {
      result[id] = item;
    }
    return result;
  };
  const invalidateCatalog = () => {
    catalogRequest = undefined;
  };
  const invalidateQuestions = (ids?: number[]) => {
    if (!ids) {
      clearEpoch++;
      questions.clear();
      pending.clear();
      versions.clear();
      return;
    }
    for (const id of ids) {
      versions.set(id, (versions.get(id) ?? 0) + 1);
      questions.delete(id);
      pending.delete(id);
    }
  };
  const clear = () => {
    invalidateCatalog();
    invalidateQuestions();
  };
  return {
    catalog() {
      if (!catalogRequest) {
        catalogRequest = readCatalog().catch(error => {
          catalogRequest = undefined;
          throw error;
        });
      }
      return catalogRequest;
    },
    peek,
    question,
    questions: loadQuestions,
    invalidateCatalog,
    invalidateQuestions,
    clear,
  };
}
