import {CurriculumPicker,useCurriculum} from '../curriculum/CurriculumControls';
import '../curriculum/curriculum.css';
import { commands } from "../../service";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, LoaderCircle, Plus, Search, X } from "lucide-react";
import type { Question, Meta, SearchSuggestion } from "../../shared/types";
import {
  QUESTION_PAGE_SIZE,
  Button,
  Select,
  difficultyName,
  Empty,
  cx,
  QuestionCardHeader,
  Tags,
} from "../../shared/ui";
import { BasketQuestionPreview } from "../../components/Preview";
import { type CatalogCacheHandle, SourceCatalog } from "./SourceCatalog";

import { LibraryPracticePanel } from "./LibraryPracticePanel";

export function Library({
  meta,
  refresh,
  catalogVersion,
  cache,
  store,
  selected,
  toggle,
  open,
  toast,
  onImport,
  append,
  visible,
}: {
  meta: Meta;
  refresh: number;
  catalogVersion: number;
  cache: CatalogCacheHandle;
  store: QuestionStore;
  selected: number[];
  toggle: (id: number) => void;
  open: (id: number) => void;
  toast: (m: string, e?: boolean) => void;
  onImport: () => void;
  append: (ids: number[]) => void;
  visible: boolean;
}) {
  const [practiceId, setPracticeId] = useState<number | null>(null);
  const [catalogMounted, setCatalogMounted] = useState(false);
  const [retry, setRetry] = useState(0);
  const [loadedKey, setLoadedKey] = useState<string>();
  const [libraryView, setLibraryView] = useState<"questions" | "catalog">("questions");
  const [q, setQ] = useState("");
  const [query, setQuery] = useState("");
  const [suggestOpen, setSuggestOpen] = useState(false);
  const [activeSuggest, setActiveSuggest] = useState(-1);
  const searchBoxRef = useRef<HTMLDivElement | null>(null);
  const composingRef = useRef(false);
  const debounceTimerRef = useRef<number | null>(null);
  const [filters, setFilters] = useState<Record<string, string>>({
    question_type: "",
    curriculum_node: "",
    difficulty: "",
  });
  const [page, setPage] = useState(1);
  const [pageInput, setPageInput] = useState("1");
  const [data, setData] = useState<{
    items: Question[];
    total: number;
    page: number;
    page_size: number;
    suggestions?: SearchSuggestion[];
  }>({ items: [], total: 0, page: 1, page_size: QUESTION_PAGE_SIZE, suggestions: [] });
  const [hydratedCount, setHydratedCount] = useState(4);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  useEffect(() => {
    if (libraryView === "catalog") setCatalogMounted(true);
  }, [libraryView]);
  const curriculum = useCurriculum();
  const filterParams = useMemo(() => {
    const { difficulty, ...text } = filters;
    return {
      ...text,
      q: query,
      page,
      page_size: QUESTION_PAGE_SIZE,
      difficulty: difficulty ? Number(difficulty) : undefined,
    };
  }, [query, page, filters]);
  const listKey = JSON.stringify(filterParams);
  const { questions: listed } = useQuestionCards(
    store,
    data.items.map((item) => item.id),
    false,
  );
  const hasEverLoaded = loadedKey !== undefined;
  const hasCurrentPage = loadedKey === listKey;
  const isRefreshing = hasEverLoaded && (loading || !hasCurrentPage);
  const listVisible = visible && libraryView === "questions";
  const loadedRequest = useRef<{ key: string; version: number; retry: number } | null>(null);

  useEffect(() => {
    if (!listVisible || !hasEverLoaded || hydratedCount >= data.items.length) return;
    const frame = requestAnimationFrame(() =>
      setHydratedCount((c) => Math.min(data.items.length, c + 4)),
    );
    return () => cancelAnimationFrame(frame);
  }, [listVisible, hasEverLoaded, hydratedCount, data.items.length]);
  const cancelPendingSearch = () => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
  };
  const scheduleCommit = (nextValue: string) => {
    cancelPendingSearch();
    if (composingRef.current || nextValue === query) return;
    debounceTimerRef.current = window.setTimeout(() => {
      debounceTimerRef.current = null;
      setQuery(nextValue);
      setPage(1);
    }, 400);
  };
  const commitNow = (nextValue: string) => {
    cancelPendingSearch();
    setQuery(nextValue);
    setPage(1);
  };
  useEffect(() => cancelPendingSearch, []);
  useEffect(() => {
    if (!suggestOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (searchBoxRef.current && !searchBoxRef.current.contains(event.target as Node)) {
        setSuggestOpen(false);
        setActiveSuggest(-1);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    return () => document.removeEventListener("mousedown", onPointerDown);
  }, [suggestOpen]);
  const suggestions =
    !composingRef.current && q.trim().length > 0 && query === q && loadedKey === listKey
      ? (data.suggestions ?? [])
      : [];
  useEffect(() => {
    setActiveSuggest(-1);
  }, [query, suggestions.length]);
  const applySuggestion = (item: SearchSuggestion) => {
    cancelPendingSearch();
    const trimmedEnd = q.trimEnd();
    const lastSpace = Math.max(trimmedEnd.lastIndexOf(" "), trimmedEnd.lastIndexOf("\u3000"));
    if (item.kind === "curriculum" && lastSpace < 0) {
      setFilters((f) => ({ ...f, curriculum_node: item.id }));
      setQ("");
      setQuery("");
      setPage(1);
      setSuggestOpen(false);
      setActiveSuggest(-1);
      return;
    }
    const next = lastSpace >= 0 ? `${trimmedEnd.slice(0, lastSpace + 1)}${item.label}` : item.label;
    setQ(next);
    setQuery(next);
    setPage(1);
    setSuggestOpen(false);
    setActiveSuggest(-1);
  };
  useEffect(() => {
    const last = loadedRequest.current;
    if (!listVisible) return;
    if (last?.key === listKey && last.version === refresh && last.retry === retry) {
      setLoading(false);
      setError("");
      return;
    }
    const controller = new AbortController();
    setLoading(true);
    setError("");
    store
      .readSnapshot(
        () => commands.questions_list({ filter: filterParams }, controller.signal),
        (result) => result.items,
      )
      .then((result) => {
        if (controller.signal.aborted) return;
        loadedRequest.current = { key: listKey, version: refresh, retry };
        setData(result);
        setLoadedKey(listKey);
        const lastPage = Math.max(1, Math.ceil(result.total / result.page_size));
        if (page > lastPage) setPage(lastPage);
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(e.message);
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [store, listVisible, listKey, filterParams, page, refresh, retry]);
  useEffect(() => {
    setPageInput(String(page));
  }, [page]);
  const totalPages = Math.max(1, Math.ceil(data.total / data.page_size));
  const jumpPage = () => {
    const target = Number(pageInput);
    if (pageInput.trim() && Number.isInteger(target)) {
      const next = Math.min(totalPages, Math.max(1, target));
      setPage(next);
      setPageInput(String(next));
    } else setPageInput(String(page));
  };
  const filter = (key: string, value: string) => {
    setFilters((f) => ({ ...f, [key]: value }));
    setPage(1);
  };
  const active = Object.values(filters).filter(Boolean).length;
  return (
    <>
      {visible && practiceId !== null && (
        <LibraryPracticePanel
          key={practiceId}
          questionId={practiceId}
          store={store}
          refresh={refresh}
          selected={selected}
          append={append}
          onClose={() => setPracticeId(null)}
          onEdit={(id) => { setPracticeId(null); open(id); }}
        />
      )}
      <div className="page-heading workspace-heading">
        <h1>我的题库</h1>
        <div className="inline-stats">
          共 <b>{meta.counts?.questions ?? meta.counts?.total ?? data.total}</b> 道
        </div>
        <Button className="primary" onClick={onImport}>
          <Plus size={17} /> 导入题目
        </Button>
      </div>
      <div className="library-view-tabs" role="group" aria-label="题库视图">
        <button
          className={libraryView === "questions" ? "active" : ""}
          onClick={() => setLibraryView("questions")}
        >
          题目列表
        </button>
        <button
          className={libraryView === "catalog" ? "active" : ""}
          onClick={() => setLibraryView("catalog")}
        >
          原资料目录
        </button>
      </div>
      {(libraryView === "catalog" || catalogMounted) && (
        <div hidden={libraryView !== "catalog"}>
          <SourceCatalog
            onPractice={setPracticeId}
            visible={visible && libraryView === "catalog"}
            refresh={catalogVersion}
            store={store}
            cache={cache}
            selected={selected}
            append={append}
            open={open}
            toast={toast}
          />
        </div>
      )}
      {libraryView === "questions" && visible && (
        <>
          <section className="filter-panel compact-filters">
            <div className="primary-filters">
              <div className="search-input" ref={searchBoxRef}>
                <Search size={18} />
                <input
                  aria-label="搜索题目"
                  aria-expanded={suggestOpen && suggestions.length > 0}
                  aria-autocomplete="list"
                  value={q}
                  onFocus={() => { if (!composingRef.current && q.trim()) setSuggestOpen(true); }}
                  onCompositionStart={() => {
                    composingRef.current = true;
                    cancelPendingSearch();
                    setSuggestOpen(false);
                    setActiveSuggest(-1);
                  }}
                  onCompositionEnd={(e) => {
                    composingRef.current = false;
                    const next = e.currentTarget.value;
                    setQ(next);
                    setSuggestOpen(next.trim().length > 0);
                    scheduleCommit(next);
                  }}
                  onChange={(e) => {
                    const next = e.target.value;
                    setQ(next);
                    if (composingRef.current) return;
                    setSuggestOpen(next.trim().length > 0);
                    scheduleCommit(next);
                  }}
                  onKeyDown={(e) => {
                    if (composingRef.current || e.nativeEvent.isComposing || e.keyCode === 229) return;
                    if (e.key === "ArrowDown" && suggestOpen && suggestions.length > 0) {
                      e.preventDefault();
                      setActiveSuggest((i) => (i + 1) % suggestions.length);
                    } else if (e.key === "ArrowUp" && suggestOpen && suggestions.length > 0) {
                      e.preventDefault();
                      setActiveSuggest((i) => (i <= 0 ? suggestions.length - 1 : i - 1));
                    } else if (e.key === "Enter") {
                      e.preventDefault();
                      if (suggestOpen && activeSuggest >= 0 && suggestions[activeSuggest]) {
                        applySuggestion(suggestions[activeSuggest]);
                      } else {
                        commitNow(q);
                      }
                    } else if (e.key === "Escape") {
                      setSuggestOpen(false);
                      setActiveSuggest(-1);
                    }
                  }}
                  placeholder="搜索题号、教材节名或模型"
                />
                {isRefreshing && q.trim().length > 0 && (
                  <LoaderCircle size={15} className="spin search-spinner" aria-hidden="true" />
                )}
                {q && (
                  <button
                    aria-label="清空搜索"
                    onClick={() => {
                      cancelPendingSearch();
                      setQ("");
                      setQuery("");
                      setPage(1);
                      setSuggestOpen(false);
                      setActiveSuggest(-1);
                    }}
                  >
                    <X size={16} />
                  </button>
                )}
                {suggestOpen && suggestions.length > 0 && (
                  <div className="search-suggestions" role="listbox" aria-label="搜索建议">
                    {suggestions.map((item, idx) => (
                      <button
                        key={`${item.kind}:${item.id}`}
                        type="button"
                        role="option"
                        aria-selected={idx === activeSuggest}
                        className={cx("search-suggestion-item", idx === activeSuggest && "active")}
                        onMouseDown={(e) => {
                          e.preventDefault();
                          applySuggestion(item);
                        }}
                      >
                        <span className={cx("search-suggestion-kind", item.kind)}>
                          {item.kind === "model" ? "模型" : "教材"}
                        </span>
                        <span className="search-suggestion-display">{item.display}</span>
                        <span className="search-suggestion-count">{item.count} 题</span>
                      </button>
                    ))}
                  </div>
                )}
              </div>
              <Select
                value={filters.question_type}
                onChange={(v) => filter("question_type", v)}
                options={meta.question_types}
                placeholder="全部题型"
              />
              <CurriculumPicker
                nodes={curriculum.nodes}
                value={filters.curriculum_node}
                onChange={(v) => filter("curriculum_node", v)}
                compact
              />
              {curriculum.error && <span role="alert">{curriculum.error}</span>}
              <select
                aria-label="全部难度"
                value={filters.difficulty}
                onChange={(e) => filter("difficulty", e.target.value)}
              >
                <option value="">全部难度</option>
                {[1, 2, 3, 4, 5].map((n) => (
                  <option key={n} value={n}>
                    {n} · {difficultyName(n)}
                  </option>
                ))}
              </select>
              {active > 0 && (
                <button
                  className="text-link"
                  onClick={() => {
                    setFilters({
                      question_type: "",
                      curriculum_node: "",
                      difficulty: "",
                    });
                    setPage(1);
                  }}
                >
                  重置
                </button>
              )}
            </div>
          </section>
          <div className="list-heading">
            <h2>
              题目列表 <span>{data.total}</span>
            </h2>
          </div>
          {error && (
            <div className="error-panel" role="alert">
              {error}
              <Button onClick={() => setRetry((value) => value + 1)}>检查连接</Button>
            </div>
          )}
          {!hasEverLoaded ? (
            error ? null : (
              <div className="loading">
                <LoaderCircle className="spin" /> 正在加载题目…
              </div>
            )
          ) : data.items.length === 0 ? (
            <Empty
              title={query || active ? "没有找到匹配的题目" : "开始建立你的题库"}
              detail={
                query || active
                  ? "试试更简短的关键词，或调整筛选条件。"
                  : "导入课程 ZIP 数据包，再完善教材归位与答案。"
              }
            />
          ) : (
            <div className={cx("question-grid", isRefreshing && "refreshing")} aria-busy={isRefreshing}>
              {data.items
                .map((item) => listed[item.id] ?? item)
                .map((question, index) => (
                  <article
                    className={cx("question-card", selected.includes(question.id) && "selected")}
                    key={question.id}
                  >
                    <QuestionCardHeader
                      question={question}
                      selection={
                        <label className="checkbox">
                          <input
                            aria-label={`选中题目${question.id}`}
                            type="checkbox"
                            checked={selected.includes(question.id)}
                            onChange={() => toggle(question.id)}
                          />
                          <span />
                        </label>
                      }
                      source={
                        [question.group, question.chapter, question.lesson]
                          .filter(Boolean)
                          .join(" / ") || "待分类"
                      }
                      onPractice={() => setPracticeId(question.id)}
                      onOpen={() => open(question.id)}
                    />
                    {index < hydratedCount ? (
                      <BasketQuestionPreview question={question} flushTop flushBottom />
                    ) : (
                      <div className="basket-question-preview" style={{ minHeight: 96 }} />
                    )}
                    {!!question.preview_models?.length && (
                      <div className="card-tags">
                        <Tags values={question.preview_models} />
                      </div>
                    )}
                  </article>
                ))}
            </div>
          )}
          <div className="pagination">
            <span>
              {query || active ? "筛选结果" : "列表"}
              {"第 "}
              {data.total ? (data.page - 1) * data.page_size + 1 : 0}–
              {data.total ? (data.page - 1) * data.page_size + data.items.length : 0}
              {" 题 · 共 "}
              {data.total} 题
            </span>
            <form
              className="page-controls"
              noValidate
              onSubmit={(e) => {
                e.preventDefault();
                jumpPage();
              }}
            >
              <button
                type="button"
                aria-label="上一页"
                disabled={page <= 1 || loading}
                onClick={() => setPage((p) => p - 1)}
              >
                <ChevronLeft size={17} />
              </button>
              <input
                aria-label="跳转页码"
                type="number"
                min="1"
                max={totalPages}
                step="1"
                value={pageInput}
                onChange={(e) => setPageInput(e.target.value)}
                disabled={loading}
              />
              <span>/ {totalPages} 页</span>
              <button className="page-jump" type="submit" disabled={loading}>
                跳转
              </button>
              <button
                type="button"
                aria-label="下一页"
                disabled={page >= totalPages || loading}
                onClick={() => setPage((p) => p + 1)}
              >
                <ChevronRight size={17} />
              </button>
            </form>
          </div>
        </>
      )}
    </>
  );
}
