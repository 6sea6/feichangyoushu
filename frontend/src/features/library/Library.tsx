import {CurriculumPicker,useCurriculum} from '../curriculum/CurriculumControls';
import '../curriculum/curriculum.css';
import { commands } from "../../service";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, LoaderCircle, Plus, Search, X } from "lucide-react";
import type { Question, Meta } from "../../shared/types";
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
  const [filters, setFilters] = useState<Record<string, string>>({
    question_type: "",
    chapter: "",
    lesson: "",
    knowledge: "", curriculum_node: "",
    method: "",
    difficulty: "",
  });
  const [page, setPage] = useState(1);
  const [pageInput, setPageInput] = useState("1");
  const [data, setData] = useState<{
    items: Question[];
    total: number;
    page: number;
    page_size: number;
  }>({ items: [], total: 0, page: 1, page_size: QUESTION_PAGE_SIZE });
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
  const hasCurrentPage = loadedKey === listKey;
  const listVisible = visible && libraryView === "questions";
  const loadedRequest = useRef<{ key: string; version: number; retry: number } | null>(null);

  useEffect(() => {
    setHydratedCount(4);
  }, [listKey]);
  useEffect(() => {
    if (!listVisible || !hasCurrentPage || hydratedCount >= data.items.length) return;
    const frame = requestAnimationFrame(() =>
      setHydratedCount((c) => Math.min(data.items.length, c + 4)),
    );
    return () => cancelAnimationFrame(frame);
  }, [listVisible, hasCurrentPage, hydratedCount, data.items.length]);
  useEffect(() => {
    if (q === query) return;
    const t = setTimeout(() => {
      setQuery(q);
      setPage(1);
    }, 300);
    return () => clearTimeout(t);
  }, [q, query]);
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
              <div className="search-input">
                <Search size={18} />
                <input
                  aria-label="搜索题目"
                  value={q}
                  onChange={(e) => setQ(e.target.value)}
                  placeholder="搜索题号、题干或关键词"
                />
                {q && (
                  <button aria-label="清空搜索" onClick={() => setQ("")}>
                    <X size={16} />
                  </button>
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
              <details className="more-filters">
                <summary>
                  更多筛选
                  {[filters.knowledge, filters.chapter, filters.lesson, filters.method].filter(Boolean).length > 0 &&
                    " · 已启用"}
                </summary>
                <div className="filter-row">
                  <Select value={filters.knowledge} onChange={v=>filter("knowledge",v)} options={meta.knowledge} placeholder="旧知识点（兼容）"/>
                  <Select
                    value={filters.chapter}
                    onChange={(v) => filter("chapter", v)}
                    options={meta.chapters}
                    placeholder="全部章节"
                  />
                  <Select
                    value={filters.lesson}
                    onChange={(v) => filter("lesson", v)}
                    options={meta.lessons}
                    placeholder="全部课时"
                  />
                  <Select
                    value={filters.method}
                    onChange={(v) => filter("method", v)}
                    options={meta.methods}
                    placeholder="全部方法"
                  />
                </div>
              </details>
              {active > 0 && (
                <button
                  className="text-link"
                  onClick={() => {
                    setFilters({
                      question_type: "",
                      chapter: "",
                      lesson: "",
                      knowledge: "", curriculum_node: "",
                      method: "",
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
          {!hasCurrentPage ? (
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
                  : "导入课程 ZIP 数据包，再标注知识点与答案。"
              }
            />
          ) : (
            <div className="question-grid" aria-busy={loading}>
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
                    {question.knowledge?.length > 0 && (
                      <div className="card-tags">
                        <Tags values={question.knowledge} />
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
