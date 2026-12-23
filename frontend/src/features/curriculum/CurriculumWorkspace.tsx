import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, ChevronRight, RefreshCw, Search, X } from "lucide-react";
import { askChoice } from "../../choiceDialog";
import { commands, onQuestionsChanged } from "../../service";
import type { CurriculumNode, QuestionCurriculum } from "../../shared/curriculumTypes";
import type { Question } from "../../shared/types";
import { Button, Empty, cx } from "../../shared/ui";
import { QuestionPreview } from "../mistakes/PracticeCoverage";
import { RetrievalImport } from "../retrieval/RetrievalControls";
import {
  CurriculumPicker,
  PlacementText,
  nodeLabel,
  useCurriculum,
  useCurriculumIndex,
} from "./CurriculumControls";
import "./curriculum.css";

const PAGE_SIZE = 20;

function trimPeriod(text: string) {
  return text.replace(/[。．.\s]+$/u, "");
}

function sourcePathText(q: Pick<Question, "chapter" | "lesson">) {
  const parts = [q.chapter, q.lesson].map((s) => (s || "").trim()).filter(Boolean);
  return parts.length ? parts.join(" / ") : "未标来源课时";
}

export function CurriculumWorkspace({
  visible = true,
  open,
}: {
  visible?: boolean;
  open?: (id: number) => void;
}) {
  const { nodes, loading: treeLoading, error: treeError, retry: retryTree } = useCurriculum();
  const index = useCurriculumIndex(nodes);

  const [node, setNode] = useState("");
  const [queue, setQueue] = useState(true);
  const [filterNode, setFilterNode] = useState("");
  const [treeInput, setTreeInput] = useState("");
  const [treeQuery, setTreeQuery] = useState("");
  const treeComposingRef = useRef(false);
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set());

  const [items, setItems] = useState<Question[]>([]);
  const [infos, setInfos] = useState<Record<number, QuestionCurriculum>>({});
  const [infoErrors, setInfoErrors] = useState<Record<number, string>>({});
  const [selected, setSelected] = useState<number[]>([]);
  const [page, setPage] = useState(1);
  const [pageInput, setPageInput] = useState("1");
  const [total, setTotal] = useState(0);

  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [refresh, setRefresh] = useState(0);

  const selectAllRef = useRef<HTMLInputElement>(null);
  const loadedKeyRef = useRef("");

  useEffect(() => {
    return onQuestionsChanged((change) => {
      if (change.taxonomy || change.recommendations) return;
      setRefresh((n) => n + 1);
    });
  }, []);

  useEffect(() => {
    setPageInput(String(page));
  }, [page]);

  // Auto-expand ancestor path whenever filterNode changes.
  useEffect(() => {
    if (!filterNode) return;
    const chain = index.pathOf(filterNode);
    if (!chain.length) return;
    setExpanded((prev) => {
      const next = new Set(prev);
      for (const n of chain) {
        if ((index.childrenByParent.get(n.id)?.length ?? 0) > 0) next.add(n.id);
      }
      return next;
    });
  }, [filterNode, index]);

  const queryKey = `${queue ? 1 : 0}|${filterNode}|${page}|${refresh}`;

  useEffect(() => {
    if (!visible) return;
    const controller = new AbortController();
    setLoading(true);
    setError("");
    setSelected([]);
    setInfoErrors({});
    if (loadedKeyRef.current !== queryKey) {
      setInfos({});
    }
    commands
      .questions_list(
        {
          filter: {
            curriculum_unassigned: queue,
            curriculum_node: filterNode,
            page,
            page_size: PAGE_SIZE,
          },
        },
        controller.signal,
      )
      .then(async (result) => {
        if (controller.signal.aborted) return;
        const lastPage = Math.max(1, Math.ceil(result.total / (result.page_size || PAGE_SIZE)));
        if (page > lastPage) {
          setTotal(result.total);
          setItems([]);
          setInfos({});
          setPage(lastPage);
          return;
        }
        loadedKeyRef.current = queryKey;
        setItems(result.items);
        setTotal(result.total);
        const settled = await Promise.allSettled(
          result.items.map((q) => commands.curriculum_question({ id: q.id }, controller.signal)),
        );
        if (controller.signal.aborted) return;
        const nextInfos: Record<number, QuestionCurriculum> = {};
        const nextErrors: Record<number, string> = {};
        result.items.forEach((q, idx) => {
          const entry = settled[idx];
          if (entry.status === "fulfilled") nextInfos[q.id] = entry.value;
          else nextErrors[q.id] = (entry.reason as Error)?.message || "读取归位信息失败";
        });
        setInfos(nextInfos);
        setInfoErrors(nextErrors);
      })
      .catch((err: Error) => {
        if (controller.signal.aborted) return;
        setItems([]);
        setInfos({});
        setInfoErrors({});
        setError(err.message);
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [visible, queue, filterNode, page, refresh, queryKey]);

  const retryInfo = useCallback(async (id: number) => {
    setInfoErrors((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    try {
      const value = await commands.curriculum_question({ id });
      setInfos((prev) => ({ ...prev, [id]: value }));
    } catch (e) {
      setInfoErrors((prev) => ({ ...prev, [id]: (e as Error).message }));
    }
  }, []);

  const selectableIds = useMemo(
    () => items.filter((q) => Boolean(infos[q.id])).map((q) => q.id),
    [items, infos],
  );
  const allChecked = selectableIds.length > 0 && selectableIds.every((id) => selected.includes(id));
  const someChecked = selected.length > 0 && !allChecked;

  useEffect(() => {
    if (selectAllRef.current) selectAllRef.current.indeterminate = someChecked;
  }, [someChecked]);

  const valid = index.isSelectableTarget(node);
  const targetIsVolume = Boolean(node && !valid);
  const singleSelectedQuestion =
    selected.length === 1 ? items.find((q) => q.id === selected[0]) : undefined;
  const singleSelectedInfo = selected.length === 1 ? infos[selected[0]] : undefined;
  const totalPages = Math.max(1, Math.ceil(total / PAGE_SIZE));

  const switchMode = (nextQueue: boolean) => {
    if (queue === nextQueue) return;
    setQueue(nextQueue);
    setPage(1);
    setMessage("");
  };

  const selectFilterNode = (nextId: string, fromTree = false) => {
    setFilterNode(nextId);
    setPage(1);
    setMessage("");
    if (fromTree) {
      if (nextId) setQueue(false);
      return;
    }
    // When picking a concrete section/activity/summary in browse picker while in queue mode,
    // automatically switch to browse mode so users do not hit a guaranteed empty intersection.
    const picked = nextId ? index.byId.get(nextId) : undefined;
    if (picked && picked.kind !== "edition" && picked.kind !== "volume" && picked.kind !== "chapter") {
      setQueue(false);
    }
  };

  const toggleExpand = (id: string) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  async function apply(lesson = false, reset = false) {
    const chosen = selected.map((id) => infos[id]);
    if (!chosen.length || chosen.some((i) => !i)) return;
    if (lesson) {
      const targetPath = node ? index.fullPathLabel(node) : "";
      const lessonDesc = singleSelectedQuestion
        ? sourcePathText(singleSelectedQuestion)
        : chosen[0].lesson_key;
      const choice = await askChoice(
        reset ? "确认恢复来源课时自动归位" : "确认按来源课时批量默认归位",
        reset ? (
          <p>
            将清除来源课时「<strong>{lessonDesc}</strong>」的手动默认绑定，恢复该课时下所有题目的自动归位（已单独明确归位的题目不受影响）。是否继续？
          </p>
        ) : (
          <p>
            将把来源课时「<strong>{lessonDesc}</strong>」下的全部题目默认归位至「
            <strong>{targetPath}</strong>」（已单独明确归位的题目保持原单题归属不变）。是否继续？
          </p>
        ),
        [{ id: "confirm", label: reset ? "确认恢复整课自动归位" : "确认批量归位整课", tone: "primary" }],
      );
      if (choice !== "confirm") return;
    }
    setBusy(true);
    setError("");
    setMessage("");
    try {
      let result: { ok: boolean; count: number };
      if (lesson) {
        const i = chosen[0];
        result = await commands.curriculum_bind_lesson({
          request: {
            question_id: i.question_id,
            source_key: i.source_key,
            expected_revision: i.question_revision,
            lesson_key: i.lesson_key,
            expected_binding_revision: i.lesson_revision,
            node_ids: reset ? [] : [node],
            reset,
          },
        });
      } else {
        result = await commands.curriculum_place({
          request: {
            targets: chosen.map((i) => ({
              id: i.question_id,
              source_key: i.source_key,
              expected_revision: i.question_revision,
              expected_binding_revision: i.binding_revision,
            })),
            scope: "整题",
            node_ids: reset ? [] : [node],
            reset,
          },
        });
      }
      if (reset) {
        setMessage(
          lesson
            ? `已恢复来源课时的自动归位，共影响 ${result.count} 道题；题目正文和旧标签保持原样。`
            : `已恢复 ${result.count} 道题的课时继承，题目正文和旧标签保持原样。`,
        );
      } else {
        setMessage(
          lesson
            ? `已更新来源课时默认归位，共保存 ${result.count} 道题的教材归属；题目正文和旧标签保持原样。`
            : `已保存 ${result.count} 道题的教材归属，题目正文和旧标签保持原样。`,
        );
      }
    } catch (e) {
      setError(`${trimPeriod((e as Error).message)}。请刷新后重新勾选。`);
    } finally {
      setBusy(false);
    }
  }

  const jumpPage = () => {
    const target = Number(pageInput);
    if (pageInput.trim() && Number.isInteger(target)) {
      const clamped = Math.min(totalPages, Math.max(1, target));
      setPage(clamped);
      setPageInput(String(clamped));
      setMessage("");
    } else {
      setPageInput(String(page));
    }
  };

  const trimmedTreeQuery = treeQuery.trim().toLowerCase();

  const matchingNodeSet = useMemo(() => {
    if (!trimmedTreeQuery) return null;
    const matched = new Set<string>();
    const visit = (id: string): boolean => {
      const n = index.byId.get(id);
      if (!n) return false;
      const selfHit =
        nodeLabel(n).toLowerCase().includes(trimmedTreeQuery) ||
        (n.printed_page != null && String(n.printed_page).includes(trimmedTreeQuery));
      const children = index.childrenByParent.get(id) ?? [];
      let childHit = false;
      for (const child of children) {
        if (visit(child.id)) childHit = true;
      }
      if (selfHit || childHit) {
        matched.add(id);
        return true;
      }
      return false;
    };
    if (index.editionId) visit(index.editionId);
    return matched;
  }, [index, trimmedTreeQuery]);

  const renderBranch = (parentId: string): React.ReactNode => {
    const children = index.childrenByParent.get(parentId) ?? [];
    const visibleChildren = matchingNodeSet
      ? children.filter((n) => matchingNodeSet.has(n.id))
      : children;
    if (!visibleChildren.length) return null;
    return (
      <ul className="curriculum-tree-list">
        {visibleChildren.map((n: CurriculumNode) => {
          const sub = index.childrenByParent.get(n.id) ?? [];
          const hasChildren = sub.length > 0;
          const isOpen = trimmedTreeQuery ? true : expanded.has(n.id);
          const isActive = filterNode === n.id;
          return (
            <li key={n.id} className="curriculum-tree-item">
              <div className={cx("curriculum-tree-row", isActive && "active")}>
                {hasChildren ? (
                  <button
                    type="button"
                    className="curriculum-tree-toggle"
                    aria-expanded={isOpen}
                    aria-label={`${isOpen ? "收起" : "展开"} ${nodeLabel(n)}`}
                    onClick={() => toggleExpand(n.id)}
                  >
                    {isOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                  </button>
                ) : (
                  <span className="curriculum-tree-leaf-dot" aria-hidden="true" />
                )}
                <button
                  type="button"
                  className="curriculum-tree-node"
                  aria-current={isActive ? "true" : undefined}
                  onClick={() => {
                    selectFilterNode(n.id, true);
                    if (hasChildren) {
                      setExpanded((prev) => new Set(prev).add(n.id));
                    }
                  }}
                >
                  <span className="curriculum-tree-title">{nodeLabel(n)}</span>
                  {n.printed_page != null && (
                    <span className="curriculum-page-badge" title={`教材第 ${n.printed_page} 页 · 实书核验`}>
                      P.{n.printed_page}
                    </span>
                  )}
                </button>
              </div>
              {hasChildren && isOpen && (
                <div className="curriculum-tree-children">{renderBranch(n.id)}</div>
              )}
            </li>
          );
        })}
      </ul>
    );
  };

  const renderPageControls = () =>
    totalPages > 1 || page > 1 ? (
      <div className="page-controls">
        <Button
          disabled={loading || busy || page <= 1}
          onClick={() => {
            setPage((p) => Math.max(1, p - 1));
            setMessage("");
          }}
        >
          上一页
        </Button>
        <span>第</span>
        <input
          aria-label="跳转页码"
          value={pageInput}
          onChange={(e) => setPageInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === "Enter") jumpPage();
          }}
        />
        <span>/ {totalPages} 页</span>
        <Button className="page-jump" disabled={loading || busy} onClick={jumpPage}>
          跳转
        </Button>
        <Button
          disabled={loading || busy || page >= totalPages}
          onClick={() => {
            setPage((p) => Math.min(totalPages, p + 1));
            setMessage("");
          }}
        >
          下一页
        </Button>
      </div>
    ) : null;

  const renderPagination = () =>
    totalPages > 1 || page > 1 ? (
      <div className="pagination curriculum-pagination">
        <span className="muted">
          共 {total} 题 · 第 {page} / {totalPages} 页
        </span>
        {renderPageControls()}
      </div>
    ) : null;

  return (
    <section className="curriculum-workspace">
      <div className="page-heading workspace-heading">
        <div>
          <h1>教材内容与归位</h1>
          <p className="muted">
            课时练习按教材自然归位，综合卷与待细分题可在此统一确认；课时来源目录与旧标签仍然保留。
          </p>
        </div>
        <div className="curriculum-header-actions">
          <Button
            disabled={loading || busy}
            onClick={() => {
              setMessage("");
              setRefresh((n) => n + 1);
            }}
          >
            <RefreshCw size={14} /> 刷新
          </Button>
        </div>
      </div>

      <div className="curriculum-columns">
        <aside className="panel curriculum-tree-panel" aria-label="人教版教材树">
          <div className="curriculum-tree-head">
            <h2>人教版教材目录</h2>
            <button
              type="button"
              className={cx("curriculum-all-btn", !filterNode && "active")}
              aria-current={!filterNode ? "true" : undefined}
              onClick={() => selectFilterNode("", true)}
            >
              全部教材
            </button>
          </div>
          <div className="curriculum-tree-search">
            <Search size={14} />
            <input
              aria-label="搜索教材目录"
              placeholder="搜索章节、小节或页码…"
              value={treeInput}
              onCompositionStart={() => {
                treeComposingRef.current = true;
              }}
              onCompositionEnd={(e) => {
                treeComposingRef.current = false;
                const next = e.currentTarget.value;
                setTreeInput(next);
                setTreeQuery(next);
              }}
              onChange={(e) => {
                const next = e.target.value;
                setTreeInput(next);
                if (!treeComposingRef.current) setTreeQuery(next);
              }}
            />
            {treeInput && (
              <button
                type="button"
                className="curriculum-clear-btn"
                aria-label="清空目录搜索"
                onClick={() => {
                  setTreeInput("");
                  setTreeQuery("");
                }}
              >
                <X size={14} />
              </button>
            )}
          </div>
          {treeLoading && !nodes.length && <p role="status" className="muted">正在读取教材目录…</p>}
          {treeError && (
            <div role="alert" className="error-panel">
              {treeError} <Button onClick={retryTree}>重试</Button>
            </div>
          )}
          <div className="curriculum-tree-scroll">
            {index.editionId && renderBranch(index.editionId)}
            {trimmedTreeQuery && matchingNodeSet && matchingNodeSet.size <= 1 && (
              <p className="muted">未找到匹配的教材章节。</p>
            )}
          </div>
          <p className="curriculum-tree-footnote">按提供的六册实书核验，部分版权页信息不完整。</p>
        </aside>

        <section className="curriculum-work-area">
          <div className="panel curriculum-filter-panel">
            <div className="curriculum-mode-bar">
              <div className="curriculum-mode-tabs" role="tablist" aria-label="归位视图模式">
                <button
                  type="button"
                  role="tab"
                  aria-selected={queue}
                  className={cx(queue && "active")}
                  onClick={() => switchMode(true)}
                >
                  待归位队列
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={!queue}
                  className={cx(!queue && "active")}
                  onClick={() => switchMode(false)}
                >
                  按教材浏览
                </button>
              </div>
              <label className="curriculum-queue-check">
                <input
                  type="checkbox"
                  checked={queue}
                  onChange={(e) => switchMode(e.target.checked)}
                />
                <span>仅看综合卷及未明确归属题</span>
              </label>
            </div>

            <CurriculumPicker
              nodes={nodes}
              value={filterNode}
              onChange={(n) => selectFilterNode(n, false)}
              label="浏览教材范围"
              showLabel
            />

            {filterNode && (
              <div className="curriculum-active-scope">
                <span>
                  当前范围：<strong>{index.fullPathLabel(filterNode)}</strong>
                </span>
                <div className="curriculum-scope-actions">
                  {index.isSelectableTarget(filterNode) && (
                    <button
                      type="button"
                      className="text-link"
                      onClick={() => setNode(filterNode)}
                    >
                      设为归位目标
                    </button>
                  )}
                  <button
                    type="button"
                    className="text-link"
                    onClick={() => selectFilterNode("", false)}
                  >
                    清除范围
                  </button>
                </div>
              </div>
            )}
          </div>

          <fieldset className="panel curriculum-action-panel" disabled={busy || loading}>
            <legend>勾选题目的归位目标</legend>
            <CurriculumPicker
              nodes={nodes}
              value={node}
              onChange={setNode}
              label="归位目标"
              showLabel
            />
            {targetIsVolume && (
              <p className="curriculum-hint">
                请选择到具体的章、节或实践活动节点（不可直接归位到册次）。
              </p>
            )}
            <div className="curriculum-primary-actions">
              <Button
                className="primary"
                disabled={!selected.length || !valid}
                onClick={() => void apply(false, false)}
              >
                归位所选题（{selected.length}）
              </Button>
              <Button disabled={!selected.length} onClick={() => void apply(false, true)}>
                恢复所选题的课时继承
              </Button>
              {selected.length > 0 && (
                <button type="button" className="text-link" onClick={() => setSelected([])}>
                  清空已选
                </button>
              )}
            </div>
            <details className="curriculum-lesson-ops">
              <summary>
                按来源课时批量操作
                {singleSelectedQuestion
                  ? `（当前来源课时：${sourcePathText(singleSelectedQuestion)}）`
                  : "（勾选单道题后可用，影响整课时）"}
              </summary>
              <p className="muted">
                以下操作会更新同一来源课时下的全部题目默认归位（已单独明确归位的题目不受影响），执行前会二次确认。
              </p>
              <div className="curriculum-lesson-buttons">
                <Button
                  disabled={selected.length !== 1 || !valid || !singleSelectedInfo}
                  onClick={() => void apply(true, false)}
                >
                  将所选题的来源课时默认归位
                </Button>
                <Button
                  disabled={selected.length !== 1 || !singleSelectedInfo}
                  onClick={() => void apply(true, true)}
                >
                  恢复来源课时自动归位
                </Button>
              </div>
            </details>
          </fieldset>

          {error && (
            <div role="alert" className="error-panel">
              {error}{" "}
              <Button onClick={() => setRefresh((n) => n + 1)}>重试</Button>
            </div>
          )}
          {message && (
            <div role="status" className="curriculum-status-banner">
              {message}
            </div>
          )}

          <div className="curriculum-list-toolbar">
            <div className="curriculum-toolbar-left">
              <label className="curriculum-select-all">
                <input
                  ref={selectAllRef}
                  type="checkbox"
                  disabled={loading || busy || !selectableIds.length}
                  checked={allChecked}
                  onChange={(e) => setSelected(e.target.checked ? selectableIds : [])}
                />
                <span>全选本页</span>
              </label>
              <span className="muted">
                共 {total} 题
                {selected.length > 0 ? ` · 已选 ${selected.length} 题` : ""}
              </span>
            </div>
            {renderPageControls()}
          </div>

          {loading && !items.length ? (
            <p role="status" className="loading">
              正在读取归位状态…
            </p>
          ) : !items.length ? (
            <Empty
              title={
                queue
                  ? filterNode
                    ? "当前范围内没有待归位题目"
                    : "暂无待归位题目"
                  : "当前教材范围内暂无题目"
              }
              detail={
                queue
                  ? "可清除教材范围，或切换到「按教材浏览」查看已归位题目。"
                  : "可在左侧切换其他章节，或切换到「待归位队列」为综合卷归位。"
              }
            />
          ) : (
            <div className="curriculum-cards">
              {items.map((q) => {
                const info = infos[q.id];
                const cardErr = infoErrors[q.id];
                const isChecked = selected.includes(q.id);
                const snippet = (q.plain_text || "").trim();
                return (
                  <article key={q.id} className={cx("curriculum-card", isChecked && "selected")}>
                    <div className="curriculum-card-head">
                      <label className="curriculum-card-check">
                        <input
                          type="checkbox"
                          disabled={busy || !info}
                          checked={isChecked}
                          onChange={(e) =>
                            setSelected(
                              e.target.checked
                                ? [...selected, q.id]
                                : selected.filter((id) => id !== q.id),
                            )
                          }
                        />
                        <span className="curriculum-card-title">
                          <strong>题 {q.id}</strong>
                          <span className="curriculum-card-source">{sourcePathText(q)}</span>
                        </span>
                      </label>
                      {open && (
                        <Button className="curriculum-open-btn" onClick={() => open(q.id)}>
                          查看题目
                        </Button>
                      )}
                    </div>
                    {snippet && (
                      <p className="curriculum-snippet">
                        {snippet.length > 160 ? `${snippet.slice(0, 160)}…` : snippet}
                      </p>
                    )}
                    {info ? (
                      <PlacementText info={info} nodes={nodes} />
                    ) : cardErr ? (
                      <div role="alert" className="curriculum-card-error">
                        <span>归位信息读取失败：{cardErr}</span>
                        <Button onClick={() => void retryInfo(q.id)}>重试</Button>
                      </div>
                    ) : (
                      <p className="muted">正在读取归位信息…</p>
                    )}
                    <QuestionPreview question={q} label={`题 ${q.id}`} />
                  </article>
                );
              })}
            </div>
          )}

          {renderPagination()}
        </section>
      </div>

      <section className="curriculum-utilities" aria-label="离线检索与辅助工具">
        <div className="panel curriculum-utility-card">
          <RetrievalImport />
        </div>
      </section>
    </section>
  );
}
