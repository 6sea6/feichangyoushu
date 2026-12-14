import { useCallback, useEffect, useState } from "react";
import { commands, onQuestionsChanged, onWorkspaceReplaced } from "../../service";
import type { TaxonomyTerm, TermKind } from "../../shared/types";

export const kindNames: Record<TermKind, string> = {
  domain: "领域",
  topic: "大知识点",
  subtopic: "细考点",
  method_group: "方法分组",
  method: "解题方法",
};

export const parentKinds: Partial<Record<TermKind, TermKind>> = {
  topic: "domain",
  subtopic: "topic",
  method: "method_group",
};

export function description(t: TaxonomyTerm) {
  return [
    t.kind === "method" ? (t.weight_tier === "weak" ? "弱方法" : "强方法") : kindNames[t.kind],
    t.curriculum_tier && (t.curriculum_tier === "core" ? "核心" : "拓展"),
  ]
    .filter(Boolean)
    .join(" · ");
}

export function enabled(t: TaxonomyTerm, terms: TaxonomyTerm[]): boolean {
  if (!t.active) return false;
  if (!t.parent_id) return true;
  const parent = terms.find((p) => p.id === t.parent_id);
  return !!parent && enabled(parent, terms);
}

export function matches(t: TaxonomyTerm, q: string) {
  const needle = q.trim().toLowerCase();
  if (!needle) return true;
  return [t.name, t.id, ...t.aliases, ...t.former_names].some((s) =>
    s.toLowerCase().includes(needle),
  );
}

let cachedTerms: TaxonomyTerm[] | null = null;
let inflightTerms: Promise<TaxonomyTerm[]> | null = null;
let termsGen = 0;

export function invalidateTermsCache() {
  termsGen++;
  cachedTerms = null;
  inflightTerms = null;
}

onWorkspaceReplaced(() => {
  invalidateTermsCache();
});

onQuestionsChanged((change) => {
  if (change.taxonomy) invalidateTermsCache();
});

function loadTerms(): Promise<TaxonomyTerm[]> {
  if (cachedTerms) return Promise.resolve(cachedTerms);
  if (inflightTerms) return inflightTerms;
  const loadGen = termsGen;
  const req = commands
    .taxonomy_list({})
    .then((list) => {
      if (loadGen === termsGen) cachedTerms = list;
      return list;
    })
    .finally(() => {
      if (inflightTerms === req) inflightTerms = null;
    });
  inflightTerms = req;
  return req;
}

export function useTerms() {
  const [terms, setTerms] = useState<TaxonomyTerm[]>(() => cachedTerms ?? []);
  const [error, setError] = useState("");
  const [version, refresh] = useState(0);

  useEffect(() => {
    const offChanged = onQuestionsChanged((e) => {
      if (e.taxonomy) {
        invalidateTermsCache();
        refresh((i) => i + 1);
      }
    });
    const offReplaced = onWorkspaceReplaced(() => {
      invalidateTermsCache();
      setTerms([]);
      refresh((i) => i + 1);
    });
    return () => {
      offChanged();
      offReplaced();
    };
  }, []);

  useEffect(() => {
    let alive = true;
    loadTerms().then(
      (result) => {
        if (!alive) return;
        setTerms(result);
        setError("");
      },
      (err: Error) => {
        if (!alive) return;
        setError(err.message);
      },
    );
    return () => {
      alive = false;
    };
  }, [version]);

  const retry = useCallback(() => {
    invalidateTermsCache();
    refresh((i) => i + 1);
  }, []);

  return { terms, error, retry };
}
