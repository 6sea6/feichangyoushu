import { useCallback, useEffect, useMemo, useState } from "react";
import { commands, onWorkspaceReplaced } from "../../service";
import type { CurriculumNode } from "../../shared/curriculumTypes";

let cachedNodes: CurriculumNode[] | null = null;
let inflight: Promise<CurriculumNode[]> | null = null;
let generation = 0;

export function invalidateCurriculumCache() {
  generation++;
  cachedNodes = null;
  inflight = null;
}

onWorkspaceReplaced(() => {
  invalidateCurriculumCache();
});

function loadCurriculumNodes(): Promise<CurriculumNode[]> {
  if (cachedNodes) return Promise.resolve(cachedNodes);
  if (inflight) return inflight;
  const loadGen = generation;
  const req = commands
    .curriculum_tree({})
    .then((result) => {
      if (loadGen === generation) cachedNodes = result.nodes;
      return result.nodes;
    })
    .finally(() => {
      if (inflight === req) inflight = null;
    });
  inflight = req;
  return req;
}

export function useCurriculum() {
  const [nodes, setNodes] = useState<CurriculumNode[]>(() => cachedNodes ?? []);
  const [loading, setLoading] = useState(() => cachedNodes === null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    return onWorkspaceReplaced(() => {
      setNodes([]);
      setError("");
      setAttempt((n) => n + 1);
    });
  }, []);

  useEffect(() => {
    let alive = true;
    if (cachedNodes) {
      setNodes(cachedNodes);
      setLoading(false);
      setError("");
      return;
    }
    setLoading(true);
    setError("");
    loadCurriculumNodes().then(
      (list) => {
        if (!alive) return;
        setNodes(list);
        setError("");
        setLoading(false);
      },
      (err: Error) => {
        if (!alive) return;
        setError(err.message);
        setLoading(false);
      },
    );
    return () => {
      alive = false;
    };
  }, [attempt]);

  const retry = useCallback(() => {
    invalidateCurriculumCache();
    setAttempt((n) => n + 1);
  }, []);

  return { nodes, loading, error, retry };
}

export function nodeLabel(n: Pick<CurriculumNode, "code" | "title" | "optional">) {
  return `${n.code ? `${n.code} ` : ""}${n.title}${n.optional ? "（选学）" : ""}`;
}

export type CurriculumIndex = {
  editionId: string | undefined;
  byId: Map<string, CurriculumNode>;
  childrenByParent: Map<string, CurriculumNode[]>;
  pathOf: (id: string) => CurriculumNode[];
  fullPathLabel: (id: string) => string;
  isSelectableTarget: (id: string) => boolean;
};

export function buildCurriculumIndex(nodes: CurriculumNode[]): CurriculumIndex {
  const byId = new Map<string, CurriculumNode>();
  const childrenByParent = new Map<string, CurriculumNode[]>();
  let editionId: string | undefined;

  for (const node of nodes) {
    byId.set(node.id, node);
    if (node.kind === "edition" && !editionId) editionId = node.id;
    if (node.parent_id) {
      const siblings = childrenByParent.get(node.parent_id);
      if (siblings) siblings.push(node);
      else childrenByParent.set(node.parent_id, [node]);
    }
  }
  for (const list of childrenByParent.values()) {
    list.sort((a, b) => a.order - b.order);
  }

  const pathCache = new Map<string, CurriculumNode[]>();
  const pathOf = (id: string): CurriculumNode[] => {
    if (!id) return [];
    const hit = pathCache.get(id);
    if (hit) return hit;
    const chain: CurriculumNode[] = [];
    const seen = new Set<string>();
    let cur = byId.get(id);
    while (cur && cur.kind !== "edition" && !seen.has(cur.id)) {
      chain.unshift(cur);
      seen.add(cur.id);
      cur = cur.parent_id ? byId.get(cur.parent_id) : undefined;
    }
    pathCache.set(id, chain);
    return chain;
  };

  const fullPathLabel = (id: string): string => {
    const chain = pathOf(id);
    if (chain.length) return chain.map((n) => nodeLabel(n)).join(" › ");
    const node = byId.get(id);
    return node ? nodeLabel(node) : id;
  };

  const isSelectableTarget = (id: string): boolean => {
    const node = byId.get(id);
    return Boolean(node && node.kind !== "edition" && node.kind !== "volume");
  };

  return { editionId, byId, childrenByParent, pathOf, fullPathLabel, isSelectableTarget };
}

export function useCurriculumIndex(nodes: CurriculumNode[]): CurriculumIndex {
  return useMemo(() => buildCurriculumIndex(nodes), [nodes]);
}
