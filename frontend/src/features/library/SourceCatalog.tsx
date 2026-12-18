import { AnswerLayoutSelect } from "../../shared/AnswerLayoutSelect";
import type { AnswerLayout } from "../../shared/types";
import { exportFile, savedExportFiles, type ExportFormat } from "../../service";
import { CatalogCheck, CatalogTree, type CatalogNode } from "../../CatalogTree";
import { useQuestionCards, type QuestionStore } from "../../shared/useQuestionCards";
import { createCatalogCache } from "../../catalogCache";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Download, FolderOpen, LoaderCircle, Plus } from "lucide-react";
import type { Catalog } from "../../shared/types";
import {
  QUESTION_PAGE_SIZE,
  Button,
  QuestionCardHeader,
  Tags,
  QuestionRangePagination,
  Empty,
} from "../../shared/ui";
import { BasketQuestionPreview } from "../../components/Preview";

export type CatalogCacheHandle = ReturnType<typeof createCatalogCache<Catalog>>;

const emptyCatalog: Catalog = { sources: [], uncatalogued_count: 0 };

export function SourceCatalog({
  refresh,
  store,
  cache,
  visible = true,
  selected,
  append,
  onPractice,
  open,
  toast,
}: {
  refresh: number;
  store: QuestionStore;
  cache: CatalogCacheHandle;
  visible?: boolean;
  selected: number[];
  append: (ids: number[]) => void;
  open: (id: number) => void;
  onPractice: (id: number) => void;
  toast: (m: string, e?: boolean) => void;
}) {
  const [snapshot, setSnapshot] = useState<{ refresh: number; data: Catalog } | null>(null);
  const catalog = snapshot?.data ?? emptyCatalog;
  const ready = snapshot?.refresh === refresh;
  const [pickedSet, setPickedSet] = useState<ReadonlySet<number>>(() => new Set());
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [catalogRetry, setCatalogRetry] = useState(0);
  const [exporting, setExporting] = useState("");
  const [teacher, setTeacher] = useState(false);
  const [answerLayout, setAnswerLayout] = useState<AnswerLayout>("inline_full");
  const [answerLines, setAnswerLines] = useState(3);
  const [answerPlaceholder, setAnswerPlaceholder] = useState(false);
  const [activeId, setActiveId] = useState("");
  const [page, setPage] = useState(1);
  const nodes = useMemo(() => {
    const result = new Map<string, CatalogNode>();
    const visit = (node: CatalogNode) => {
      result.set(node.id, node);
      node.children.forEach(visit);
    };
    catalog.sources.forEach(visit);
    return result;
  }, [catalog]);
  const active = nodes.get(activeId) || catalog.sources[0];
  const visibleIds = active?.question_ids;
  const pages = Math.max(1, Math.ceil((visibleIds?.length || 0) / QUESTION_PAGE_SIZE));
  const currentPage = Math.min(page, pages);
  const pageIds = useMemo(
    () =>
      visibleIds?.slice((currentPage - 1) * QUESTION_PAGE_SIZE, currentPage * QUESTION_PAGE_SIZE) ||
      [],
    [visibleIds, currentPage],
  );
  useEffect(() => {
    if (!visible || ready) return;
    let cancelled = false;
    if (!snapshot) setLoading(true);
    setError("");
    cache
      .catalog()
      .then((data) => {
        if (!cancelled) {
          setSnapshot({ refresh, data });
          setLoading(false);
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setError(e.message);
          setLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [cache, visible, ready, refresh, catalogRetry]);
  useEffect(() => {
    if (ready) setPage((value) => Math.min(value, pages));
  }, [pages, ready]);
  const { questions, errors } = useQuestionCards(store, pageIds, visible && ready);
  const previewLoading = pageIds.some((id) => !questions[id] && !errors[id]);
  const previewError = Object.values(errors)[0] || "";
  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const catalogOrder = useMemo(() => {
    const order = new Map<number, number>();
    for (const source of catalog.sources) {
      for (const id of source.question_ids) if (!order.has(id)) order.set(id, order.size);
    }
    return order;
  }, [catalog.sources]);
  const ordered = useMemo(
    () =>
      [...pickedSet]
        .filter((id) => catalogOrder.has(id))
        .sort((a, b) => catalogOrder.get(a)! - catalogOrder.get(b)!),
    [catalogOrder, pickedSet],
  );
  const toggle = useCallback(
    (ids: number[]) =>
      setPickedSet((current) => {
        if (!ids.length) return current;
        const next = new Set(current);
        const remove = ids.every((id) => current.has(id));
        for (const id of ids) {
          if (remove) next.delete(id);
          else next.add(id);
        }
        return next;
      }),
    [],
  );
  const activate = useCallback((node: CatalogNode) => {
    setActiveId(node.id);
    setPage(1);
  }, []);
  const download = async (format: ExportFormat) => {
    setExporting(format);
    try {
      const saved = await exportFile({
        source: { kind: "catalog", question_ids: ordered },
        format,
        teacher,
        settings: {
          ...(teacher ? { answer_layout: answerLayout } : {}),
          space_mode: "auto",
          answer_space: answerLines,
          answer_placeholder: answerPlaceholder,
        },
      });
      if (saved) {
        const files = savedExportFiles(saved);
        toast(
          files.length > 1
            ? `已分别保存 ${files.length} 个文件`
            : "文件已保存：" + files[0].filename,
        );
      }
    } catch (e) {
      toast((e as Error).message, true);
    } finally {
      setExporting("");
    }
  };
  return (
    <section className="source-catalog">
      <div className="panel catalog-toolbar">
        <div>
          <h2>原资料目录</h2>
        </div>
        <div className="segmented">
          <button aria-pressed={!teacher} className={!teacher ? "active" : ""} onClick={() => setTeacher(false)}>学生版</button>
          <button aria-pressed={teacher} className={teacher ? "active" : ""} onClick={() => setTeacher(true)}>教师版</button>
        </div>
        {teacher && <AnswerLayoutSelect value={answerLayout} onChange={setAnswerLayout} />}
        <label className="answer-lines-field">
          <span>大题目标可写行数</span>
          <input
            aria-label="目录大题目标可写行数"
            type="number"
            min={0}
            max={30}
            step={1}
            value={answerLines}
            onChange={(e) =>
              setAnswerLines(Math.min(30, Math.max(0, Math.trunc(Number(e.target.value)))))
            }
          />
          <span>行</span>
        </label>
        <label className="placeholder-setting">
          <input
            type="checkbox"
            aria-label="目录添加答题占位符"
            checked={answerPlaceholder}
            disabled={!!exporting}
            onChange={(e) => setAnswerPlaceholder(e.target.checked)}
          />
          <span>添加答题占位符 ▲</span>
        </label>
        <Button disabled={!ordered.length} onClick={() => append(ordered)}>
          <Plus size={15} /> 追加题篮
        </Button>
        <Button disabled={!ordered.length || !!exporting} onClick={() => download("html")}>
          <Download size={15} /> {exporting === "html" ? "正在生成…" : "下载 HTML"}
        </Button>
        <Button disabled={!ordered.length || !!exporting} onClick={() => download("pdf")}>
          <Download size={15} /> {exporting === "pdf" ? "正在生成…" : "选题 PDF"}
        </Button>
        <Button disabled={!ordered.length || !!exporting} onClick={() => download("docx")}>
          <Download size={15} /> {exporting === "docx" ? "正在生成…" : "选题 Word"}
        </Button>
      </div>
      {!snapshot && (loading || !error) ? (
        <div className="loading">
          <LoaderCircle className="spin" /> 正在读取目录…
        </div>
      ) : error ? (
        <div className="error-panel" role="alert">
          {error}
          <Button onClick={() => setCatalogRetry((value) => value + 1)}>重新加载</Button>
        </div>
      ) : catalog.sources.length ? (
        <div className="catalog-layout">
          <CatalogTree
            sources={catalog.sources}
            picked={pickedSet}
            toggle={toggle}
            activate={activate}
            activeId={active?.id}
            selected={selectedSet}
          />
          <div className="catalog-question-list" aria-busy={previewLoading}>
            {previewError && (
              <div className="error-panel" role="alert">
                {previewError}
                <Button onClick={() => void store.retry(pageIds)}>重新加载</Button>
              </div>
            )}
            {visible && (
              <div className="question-grid">
                {pageIds.map((id) => {
                  const question = questions[id];
                  return (
                    <article className="question-card" key={id}>
                      {question ? (
                        <>
                          <QuestionCardHeader
                            question={question}
                            selection={
                              <CatalogCheck
                                total={1}
                                pickedCount={pickedSet.has(id) ? 1 : 0}
                                onChange={() => toggle([id])}
                                label={`目录勾选${id}`}
                              />
                            }
                            source={
                              [question.chapter, question.lesson].filter(Boolean).join(" / ") ||
                              active?.title ||
                              "待分类"
                            }
                            onPractice={() => onPractice(id)}
                            onOpen={() => open(id)}
                          />
                          <BasketQuestionPreview question={question} flushTop flushBottom />
                          {!!question.preview_models?.length && (
                            <div className="card-tags">
                              <Tags values={question.preview_models} />
                            </div>
                          )}
                        </>
                      ) : (
                        <div className="loading">
                          {previewLoading ? (
                            <>
                              <LoaderCircle className="spin" /> 正在加载题目…
                            </>
                          ) : (
                            "题目未加载"
                          )}
                        </div>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
            {visibleIds && (
              <QuestionRangePagination
                label="目录"
                page={currentPage}
                total={visibleIds.length}
                onChange={setPage}
              />
            )}
          </div>
        </div>
      ) : (
        <Empty
          title="暂无原资料目录"
          detail="导入包含原资料目录的数据包后，可在这里按目录选题。"
          icon={<FolderOpen size={28} />}
        />
      )}
      <p className="help-text">
        {catalog.uncatalogued_count > 0
          ? `另有 ${catalog.uncatalogued_count} 道题未编入目录，可在“题目列表”中查找。`
          : "所选题目按原资料顺序下载或追加。HTML 合并为一个文件；Word、PDF 按原课时分别保存。已有题篮选择会保留。"}
      </p>
    </section>
  );
}
