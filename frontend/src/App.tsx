import { createNoticeStore, NoticeBanner } from "./NoticeBanner";
import WindowTopbar from "./WindowTopbar";
import DesktopTasks from "./DesktopTasks";
import { coordinateUnsaved, subscribeObjectSwitch } from "./unsavedChanges";
import { Modal } from "./Modal";
import { askChoice, ChoiceDialogHost } from "./choiceDialog";
import { appendQuestions, newBasketRow, type BasketRow } from "./basketDraft";
import { onQuestionsChanged, onWorkspaceReplaced, commands } from "./service";
import { createQuestionStore } from "./shared/questionStore";
import { createCatalogCache } from "./catalogCache";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import {
  BookOpen,
  ChevronLeft,
  ChevronRight,
  ClipboardList,
  FileUp,
  FolderTree,
  Leaf,
  ListChecks,
  Settings,
} from "lucide-react";
import type { Question, Meta } from "./shared/types";
import { cx } from "./shared/ui";
import { Library } from "./features/library/Library";
import { QuestionEditor } from "./features/editor/QuestionEditor";
import { Baskets } from "./features/basket/Baskets";
import { Mistakes } from "./features/mistakes/Mistakes";
import { Imports } from "./features/import/Imports";
import { CurriculumWorkspace } from "./features/curriculum/CurriculumWorkspace";
import { ContentWorkspace } from "./features/content/ContentWorkspace";
import { SettingsView } from "./features/settings/SettingsView";
export { QuestionEditor } from "./features/editor/QuestionEditor";

type View = "library" | "basket" | "mistakes" | "import" | "content" | "taxonomy" | "settings";

const emptyMeta: Meta = {
  question_types: ["选择题", "填空题", "解答题", "综合题", "待判断"],
  groups: [],
  chapters: [],
  lessons: [],
  knowledge: [],
  methods: [],
};

function ObjectSwitchDialog() {
  const [request, setRequest] =
    useState<Parameters<Parameters<typeof subscribeObjectSwitch>[0]>[0]>(null);
  useEffect(() => subscribeObjectSwitch(setRequest), []);
  if (!request) return null;
  return (
    <Modal
      title="处理未保存修改"
      closable={!request.busy}
      onClose={() => {
        if (!request.busy) request.choose("cancel");
      }}
    >
      <p>{request.message}</p>
      <div className="modal-actions">
        <button
          className="btn"
          data-autofocus
          disabled={request.busy}
          onClick={() => request.choose("cancel")}
        >
          取消
        </button>
        <button
          className="btn danger"
          disabled={request.busy}
          onClick={() => request.choose("discard")}
        >
          放弃修改并继续
        </button>
        <button
          className="btn primary"
          disabled={request.busy}
          onClick={() => request.choose("save")}
        >
          保存并继续
        </button>
      </div>
    </Modal>
  );
}

export default function App() {
  const [generation, setGeneration] = useState(0);
  useEffect(() => onWorkspaceReplaced(() => setGeneration((value) => value + 1)), []);
  return (
    <>
      <WorkspaceApp key={generation} restored={generation > 0} />
      <ObjectSwitchDialog />
      <ChoiceDialogHost />
    </>
  );
}

const LibraryView = memo(Library);

const BasketView = memo(Baskets);

const MistakesView = memo(Mistakes);

const ImportView = memo(Imports);

const ContentView = memo(ContentWorkspace);

const BackupView = memo(SettingsView);

const TasksView = memo(DesktopTasks);

const Topbar = memo(WindowTopbar);

function WorkspaceApp({ restored }: { restored: boolean }) {
  const [libraryMounted, setLibraryMounted] = useState(!restored);
  const [view, setView] = useState<View>(restored ? "settings" : "library");
  const [mistakesMounted, setMistakesMounted] = useState(false);
  const [detailGeneration, setDetailGeneration] = useState(0);
  const openRun = useRef(0);
  const [basketMounted, setBasketMounted] = useState(false);
  const [basketGeneration, setBasketGeneration] = useState(0);
  const [importMounted, setImportMounted] = useState(false);
  const [contentMounted, setContentMounted] = useState(false);
  const [taxonomyMounted, setTaxonomyMounted] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [meta, setMeta] = useState<Meta>(emptyMeta);
  const [rows, setRows] = useState<BasketRow[]>(() => {
    if (restored) return [];
    try {
      const ids: unknown = JSON.parse(localStorage.getItem("qinghe-selection") || "[]");
      return Array.isArray(ids)
        ? ids.filter((id) => Number.isSafeInteger(id) && id > 0).map(newBasketRow)
        : [];
    } catch {
      return [];
    }
  });
  const selected = useMemo(() => rows.map((row) => row.questionId), [rows]);
  const [detail, setDetail] = useState<Question | null>(null);
  const [noticeStore] = useState(() => createNoticeStore(restored));
  const toast = noticeStore.toast;
  const [questionVersion, setQuestionVersion] = useState(0);
  const [catalogVersion, setCatalogVersion] = useState(0);
  const [metaVersion, setMetaVersion] = useState(0);
  const [mistakeVersion, setMistakeVersion] = useState(0);
  const [countVersion, setCountVersion] = useState(0);
  const [mistakeCount, setMistakeCount] = useState(0);
  const [connected, setConnected] = useState(false);
  const catalogCache = useMemo(() => createCatalogCache(() => commands.catalog_get()), []);
  const store = useMemo(
    () =>
      createQuestionStore<Question>(
        (id) => commands.question_get({ id }),
        (ids) => commands.questions_get_many({ ids }),
      ),
    [],
  );
  useLayoutEffect(
    () =>
      onWorkspaceReplaced(() => {
        openRun.current++;
        store.dispose();
        catalogCache.invalidateCatalog();
      }),
    [store, catalogCache],
  );
  useEffect(() => {
    if (view === "library") setLibraryMounted(true);
    if (view === "basket") setBasketMounted(true);
    if (view === "mistakes") setMistakesMounted(true);
    if (view === "import") setImportMounted(true);
    if (view === "content") setContentMounted(true);
    if (view === "taxonomy") setTaxonomyMounted(true);
  }, [view]);
  useEffect(
    () =>
      onQuestionsChanged((change) => {
        if (!change.taxonomy && !change.recommendations) {
          if (!change.curriculum) store.invalidate(change.ids);
          setQuestionVersion((value) => value + 1);
        }
        if (change.catalog !== false) {
          catalogCache.invalidateCatalog();
          setCatalogVersion((value) => value + 1);
        }
        if (change.metadata !== false) setMetaVersion((value) => value + 1);
      }),
    [catalogCache, store],
  );
  useEffect(
    () => () => {
      openRun.current++;
    },
    [],
  );
  const countRevision = useRef(0);
  const updateMistakeCount = useCallback((count: number) => {
    countRevision.current++;
    setMistakeCount(count);
  }, []);
  const loadedMetaVersion = useRef(-1);
  useEffect(() => {
    const controller = new AbortController();
    const countAtStart = countRevision.current;
    commands
      .metadata_get({}, controller.signal)
      .then((result) => {
        if (controller.signal.aborted) return;
        if (loadedMetaVersion.current !== metaVersion) {
          loadedMetaVersion.current = metaVersion;
          setMeta({ ...emptyMeta, ...result });
        }
        if (countAtStart === countRevision.current) setMistakeCount(result.counts?.mistakes ?? 0);
        setConnected(true);
      })
      .catch((error) => {
        if (!controller.signal.aborted) {
          setConnected(false);
          toast(error.message, true);
        }
      });
    return () => controller.abort();
  }, [metaVersion, countVersion, toast]);
  const onMistakesChanged = useCallback(() => {
    setMistakeVersion((value) => value + 1);
    if (view !== "mistakes") setCountVersion((value) => value + 1);
  }, [view]);
  useEffect(() => {
    try {
      localStorage.setItem("qinghe-selection", JSON.stringify(selected));
    } catch {
      /* Selections still work for this session. */
    }
  }, [selected]);
  const navigate = useCallback((next: View) => {
    void coordinateUnsaved(
      () => setView(next),
      (key) => key.startsWith("mistake:"),
    );
  }, []);
  const onImport = useCallback(() => navigate("import"), [navigate]);
  const append = useCallback(
    (ids: number[]) => {
      setRows((rows) => appendQuestions(rows, ids));
      toast("已追加到题篮");
    },
    [toast],
  );
  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);
  const addQuestionsToBasket = useCallback(
    (ids: number[]) => {
      const missing = [...new Set(ids)].filter((id) => !selectedRef.current.includes(id));
      if (!missing.length) {
        toast(ids.length === 1 ? "该题已在题篮中" : "所选题目均已在题篮中");
        return;
      }
      setRows((rows) => appendQuestions(rows, missing));
      toast(ids.length === 1 ? "已加入题篮" : "已将 " + missing.length + " 道题加入题篮");
    },
    [toast],
  );
  const addToBasket = useCallback(
    (id: number) => addQuestionsToBasket([id]),
    [addQuestionsToBasket],
  );
  const buildMistakePaper = useCallback(
    async (ids: number[]) => {
      const selected = selectedRef.current;
      const unique = Array.from(new Set(ids));
      if (!unique.length) return;
      let mode: "replace" | "append" = "replace";
      if (selected.length) {
        const choice = await askChoice(
          "错题组卷",
          `题篮中已有 ${selected.length} 道题。要把这 ${unique.length} 道错题追加到题篮，还是用它们替换当前题篮？`,
          [
            { id: "append", label: "追加到题篮", tone: "primary" },
            { id: "replace", label: "替换题篮", tone: "danger" },
          ],
        );
        if (!choice) return;
        mode = choice;
      }
      if (mode === "append") {
        void coordinateUnsaved(
          () => {
            addQuestionsToBasket(unique);
            setView("basket");
          },
          (key) => key.startsWith("mistake:"),
        );
        return;
      }
      void coordinateUnsaved(
        () => {
          setRows(unique.map(newBasketRow));
          setBasketGeneration((value) => value + 1);
          setView("basket");
          toast(`已用 ${unique.length} 道错题新建题篮，可继续编排并保存`);
        },
        (key) => key === "basket" || key.startsWith("mistake:"),
      );
    },
    [addQuestionsToBasket, toast],
  );
  const toggle = useCallback(
    (id: number) =>
      setRows((rows) =>
        rows.some((row) => row.questionId === id)
          ? rows.filter((row) => row.questionId !== id)
          : [...rows, newBasketRow(id)],
      ),
    [],
  );
  const open = useCallback(
    (id: number) => {
      const request = ++openRun.current;
      void coordinateUnsaved(
        () => {
          void store
            .detail(id)
            .then((question) => {
              if (request !== openRun.current) return;
              void coordinateUnsaved(
                () => {
                  if (request !== openRun.current) return;
                  setDetailGeneration((value) => value + 1);
                  setDetail(question);
                },
                (key) => key === "editor",
              );
            })
            .catch((e) => {
              if (request === openRun.current) toast((e as Error).message, true);
            });
        },
        (key) => key === "editor",
      );
    },
    [toast, store],
  );
  const nav: { id: View; title: string; icon: ReactNode; subtitle?: string }[] = [
    { id: "library", title: "我的题库", icon: <BookOpen size={20} /> },
    { id: "basket", title: "组卷题篮", icon: <ClipboardList size={20} /> },
    { id: "mistakes", title: "错题本", icon: <ListChecks size={20} /> },
    { id: "import", title: "资料导入", icon: <FileUp size={20} /> },
    { id: "taxonomy", title: "教材内容与归位", icon: <FolderTree size={20} /> },
    { id: "settings", title: "设置与备份", icon: <Settings size={20} /> },
  ];
  return (
    <div
      className={cx(
        "app",
        sidebarCollapsed && "sidebar-collapsed",
        (view === "library" || view === "basket" || view === "mistakes" || view === "taxonomy") &&
          "compact-workspace",
      )}
    >
      <aside className="sidebar">
        <button
          className="sidebar-toggle"
          aria-label={sidebarCollapsed ? "展开侧栏" : "折叠侧栏"}
          onClick={() => setSidebarCollapsed((v) => !v)}
        >
          {sidebarCollapsed ? <ChevronRight size={18} /> : <ChevronLeft size={18} />}
        </button>
        <a
          className="brand"
          href="#"
          onClick={(e) => {
            e.preventDefault();
            navigate("library");
          }}
        >
          <span className="brand-icon">
            <Leaf size={26} />
          </span>
          <span>
            斐常有数<small>数学教学工作台</small>
          </span>
        </a>
        <div className="workspace-label">我的工作空间</div>
        <nav>
          {nav.map((n) => (
            <button
              key={n.id}
              aria-label={n.title}
              title={n.title}
              className={cx("nav-item", view === n.id && "active")}
              onClick={() => navigate(n.id)}
            >
              {n.icon}
              <span>{n.title}</span>
              {n.id === "basket" && <b>{selected.length}</b>}
              {n.id === "mistakes" && <b>{mistakeCount}</b>}
            </button>
          ))}
        </nav>
        <div className="sidebar-footer">
          <span className={cx("dot", connected && "online")} />
          {connected ? "本地工作区已连接" : "等待工作区连接"}
          <small>斐常有数 · 1.0</small>
        </div>
      </aside>
      <div className="main">
        <Topbar page={nav.find((n) => n.id === view)?.title || "内容填写"} onError={toast} />
        <main className="content">
          {meta.workspace_warnings?.map((warning, index) => (
            <div className="error-panel" role="alert" key={`${warning.code}:${index}`}>
              {warning.message}
            </div>
          ))}
          {(view === "library" || libraryMounted) && (
            <div hidden={view !== "library"}>
              <LibraryView
                visible={view === "library"}
                meta={meta}
                refresh={questionVersion}
                catalogVersion={catalogVersion}
                cache={catalogCache}
                store={store}
                selected={selected}
                toggle={toggle}
                open={open}
                toast={toast}
                onImport={onImport}
                append={append}
              />
            </div>
          )}
          {(view === "basket" || basketMounted) && (
            <div hidden={view !== "basket"}>
              <BasketView
                key={basketGeneration}
                store={store}
                visible={view === "basket"}
                rows={rows}
                setRows={setRows}
                open={open}
                toast={toast}
              />
            </div>
          )}
          {(view === "mistakes" || mistakesMounted) && (
            <div hidden={view !== "mistakes"}>
              <MistakesView
                store={store}
                visible={view === "mistakes"}
                open={open}
                toast={toast}
                refresh={mistakeVersion}
                onCount={updateMistakeCount}
                selected={selected}
                onAdd={addToBasket}
                onAddMany={addQuestionsToBasket}
                onBuild={buildMistakePaper}
              />
            </div>
          )}
          {(view === "import" || importMounted) && (
            <div hidden={view !== "import"}>
              <ImportView toast={toast} />
            </div>
          )}
          {(view === "content" || contentMounted) && (
            <div hidden={view !== "content"}>
              <ContentView selected={selected} toast={toast} />
            </div>
          )}
          {(view === "taxonomy" || taxonomyMounted) && (
            <div hidden={view !== "taxonomy"}>
              <CurriculumWorkspace visible={view === "taxonomy"} open={open} />
            </div>
          )}
          {view === "settings" && <BackupView toast={toast} />}
        </main>
        <footer className="footer">
          每一道好题，都值得认真保存。<span>斐常有数 · 为数学课堂而设计</span>
        </footer>
      </div>
      <NoticeBanner store={noticeStore} />
      {detail && (
        <QuestionEditor
          key={detailGeneration}
          question={detail}
          selected={selected}
          onAdd={addToBasket}
          onOpen={open}
          onClose={() => setDetail(null)}
          toast={toast}
          onMistakesChanged={onMistakesChanged}
          onSaved={(saved) => {
            store.rememberDetail(saved);
            setDetail(saved);
          }}
        />
      )}
      <TasksView navigate={navigate} toast={toast} />
    </div>
  );
}
