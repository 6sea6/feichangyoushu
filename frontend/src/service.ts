import type {RetrievalInfo,RetrievalPreview,RetrievalSidecar,SolutionReview,RecommendationFeedback} from './shared/retrievalTypes';
import type {CurriculumTree,QuestionCurriculum,CurriculumRequest,CurriculumLessonRequest} from './shared/curriculumTypes';
import {invoke as rawInvoke, isTauri} from '@tauri-apps/api/core';
import {listen, type UnlistenFn} from '@tauri-apps/api/event';
import type {
  TaxonomyTerm, LookupRequest, LookupResult, BatchTagRequest, AppInfo, AppState, AppliedContent, AppliedPackage, BackupRestorePreview, Basket, BasketPatch,
  Catalog, ContentConfirmation, ContentPreview, DesktopTask, ExportDownloadResult, ExportRequest,
  ExportResult, Meta, Mistake, MistakePatch, PackagePreview, Question, QuestionFilter, QuestionPage,
  Recommendations, RestoredWorkspace, ReviewPatch, SavedFile, ServiceError, MistakePractice, PracticePatch,
} from './shared/types';

export type {DesktopTask, ExportDownloadResult, ExportFormat, ExportRequest, ExportResult, ExportTaskProgress, SavedFile} from './shared/types';

type RecordChange = {ids?: number[]};
export type QuestionChange = RecordChange & {
  metadata?: boolean;
  catalog?: boolean;
  taxonomy?: boolean;
  curriculum?: boolean;
  recommendations?: boolean;
};
type LocalEvents = {
  'math-questions-changed': QuestionChange;
  'math-mistakes-changed': RecordChange;
  'math-baskets-changed': RecordChange;
  'math-export-saved': ExportResult;
};

function subscribe<K extends keyof LocalEvents>(event: K, listener: (detail: LocalEvents[K]) => void) {
  const handler = (message: Event) => listener((message as CustomEvent<LocalEvents[K]>).detail);
  window.addEventListener(event, handler);
  return () => window.removeEventListener(event, handler);
}
function announce<K extends keyof LocalEvents>(event: K, detail: LocalEvents[K]) {
  window.dispatchEvent(new CustomEvent(event, {detail}));
}
export const onQuestionsChanged = (handler: (change: QuestionChange) => void) => subscribe('math-questions-changed', handler);
export const onMistakesChanged = (handler: (change: RecordChange) => void) => subscribe('math-mistakes-changed', handler);
export const onBasketsChanged = (handler: (change: RecordChange) => void) => subscribe('math-baskets-changed', handler);
export const onExportSaved = (handler: (file: ExportResult) => void) => subscribe('math-export-saved', handler);
export function onWorkspaceReplaced(listener: () => void) {
  window.addEventListener('math-workspace-replaced', listener);
  return () => window.removeEventListener('math-workspace-replaced', listener);
}

let workspaceEpoch = 0;
let sessionPromise: Promise<string> | undefined;
export const workspaceGeneration = () => workspaceEpoch;

function invalidInput(message: string) {
  return Object.assign(new Error(message), {code: 'invalid_input'});
}
function assertCurrent(epoch: number) {
  if (epoch !== workspaceEpoch) {
    throw Object.assign(new Error('工作区已恢复，请重新打开编辑对象'), {code: 'workspace_session_changed'});
  }
}
function replaceWorkspace(result: RestoredWorkspace) {
  if (!result.workspace_session) throw new Error('恢复响应缺少工作区会话，请重启程序');
  workspaceEpoch++;
  sessionPromise = Promise.resolve(result.workspace_session);
  try { globalThis.localStorage?.setItem('qinghe-selection', '[]'); } catch { /* in-memory selection resets below */ }
  window.dispatchEvent(new Event('math-workspace-replaced'));
}
function serviceFailure(error: unknown) {
  const detail = error as ServiceError | null;
  const base = detail?.message || String(error);
  const errors = (detail?.details as {errors?: unknown[]} | undefined)?.errors;
  if (error instanceof Error && !errors?.length) return error;
  const issues = Array.isArray(errors) ? errors.map(value => {
    if (!value || typeof value !== 'object') return String(value);
    const issue = value as {id?: number; field?: string; message?: string};
    return `题 ${issue.id ?? '?'} · ${issue.field || '格式'}：${issue.message || '内容无效'}`;
  }) : [];
  return Object.assign(new Error([base, ...issues].join('\n')), {code: detail?.code, details: detail?.details});
}
const cancelled = () => new DOMException('请求已取消', 'AbortError');
function withAbortSignal<T>(request: () => Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return request();
  if (signal.aborted) return Promise.reject(cancelled());
  return new Promise((resolve, reject) => {
    const abort = () => reject(cancelled());
    signal.addEventListener('abort', abort, {once: true});
    request().then(resolve, reject).finally(() => signal.removeEventListener('abort', abort));
  });
}

type Operation = 'read' | 'write' | 'file' | 'lifecycle';
type CommandOptions<A, R> = {
  session?: true;
  validate?: (args: A) => void;
  success?: (result: R, args: A) => void;
  failure?: (error: unknown) => void;
};
async function execute<A extends Record<string, unknown>, R>(
  name: string, args: A, options: CommandOptions<A, R>, signal?: AbortSignal,
): Promise<R> {
  if (!isTauri()) throw invalidInput('此操作需要桌面工作空间');
  const epoch = workspaceEpoch;
  return withAbortSignal(async () => {
    try {
      options.validate?.(args);
      let payload: Record<string, unknown> = {...args};
      if (options.session) {
        sessionPromise ??= rawInvoke<string>('workspace_session').catch(error => {
          if (workspaceEpoch === epoch) sessionPromise = undefined;
          throw error;
        });
        const session = await sessionPromise;
        assertCurrent(epoch);
        if (signal?.aborted) throw cancelled();
        payload = {...args, workspaceSession: session};
      }
      const result = await rawInvoke<R>(name, payload);
      assertCurrent(epoch);
      // Once Rust commits, publish the change even if this caller stopped waiting.
      options.success?.(result, args);
      return result;
    } catch (error) {
      assertCurrent(epoch);
      options.failure?.(error);
      throw serviceFailure(error);
    }
  }, signal);
}
function command<A extends Record<string, unknown>, R>(kind: Operation, options: CommandOptions<A, R> = {}) {
  return {
    kind, session: !!options.session,
    bind: (name: string) => (args: A, signal?: AbortSignal) => execute(name, args, options, signal),
  };
}
type EmptyArgs = Record<string, never>;
function noArgs<R>(kind: Operation) {
  return {
    kind, session: false,
    bind: (name: string) => (args: EmptyArgs = {}, signal?: AbortSignal) => execute<EmptyArgs, R>(name, args, {}, signal),
  };
}

type Id = {id: number};
type PreviewId = {previewId: string};
type Ack = {ok: boolean};
type QuestionChanges = Partial<Pick<Question,
  'group' | 'chapter' | 'lesson' | 'latex' | 'notes' | 'reviewed' | 'answer_reviewed' |
  'source_image' | 'source_page_image' | 'ocr_text' | 'needs_image_review' | 'knowledge' |
  'methods' | 'difficulty' | 'stem_html' | 'answer_html' | 'pages' | 'print_layout'
>>;
const positiveId = (id: number) => Number.isSafeInteger(id) && id > 0;
function checkId({id}: Id) {
  if (!positiveId(id)) throw invalidInput('记录编号必须为正整数');
}
function checkIds(ids: number[]) {
  if (!Array.isArray(ids) || !ids.every(positiveId)) throw invalidInput('题目编号必须为正整数列表');
}
function checkToken({previewId}: PreviewId) {
  if (typeof previewId !== 'string' || !previewId.trim()) throw invalidInput('预览标识无效，请重新选择文件并预览');
}
function checkUuid(value: string) {
  if (!/^[a-f0-9]{32}$/.test(value)) throw invalidInput('标识无效');
}
function checkExport({request}: {request: ExportRequest}) {
  if (!['html', 'docx', 'pdf', 'native_pdf'].includes(request.format)) throw invalidInput('导出格式无效');
  if (request.source.kind === 'catalog') {
    checkIds(request.source.question_ids);
    if (!request.source.question_ids.length) throw invalidInput('请选择有效题目');
  } else if (request.source.kind === 'basket') {
    checkId({id: request.source.basket_id});
  } else {
    throw invalidInput('不支持的导出来源');
  }
}
export function savedExportFiles(result: ExportDownloadResult): ExportResult[] {
  return 'files' in result ? result.files : [result];
}
function announceExports(files: ExportResult[]) {
  for (const file of files) announce('math-export-saved', file);
}
function announcePartialExports(error: unknown) {
  const partial = (error as ServiceError)?.details as {saved_files?: ExportResult[]} | undefined;
  if (Array.isArray(partial?.saved_files)) announceExports(partial.saved_files);
}

// Keep these projections aligned with Workspace::metadata and course_catalog::navigation_record.
const metadataFields = new Set(['group', 'chapter', 'lesson', 'knowledge', 'methods', 'question_type', 'type', 'notes']);
const catalogFields = new Set(['source_key', 'package_source_key', 'course_id', 'catalog_path', 'catalog_source', 'group',
  'chapter', 'lesson', 'section', 'source_group', 'source_chapter', 'source_lesson', 'source_section', 'number']);
function questionUpdated(_: Question, args: Id & {changes: QuestionChanges}) {
  const fields = Object.keys(args.changes);
  announce('math-questions-changed', {ids: [args.id], metadata: fields.some(key => metadataFields.has(key)),
    catalog: fields.some(key => catalogFields.has(key))});
}
const basketChanged = (record: Id) => announce('math-baskets-changed', {ids: [record.id]});
const mistakeChanged = (record: Id) => announce('math-mistakes-changed', {ids: [record.id]});

const definitions = {
  retrieval_anchors: noArgs<Record<string,unknown>[]>('read'),
  retrieval_question: command<Id,RetrievalInfo>('read',{validate:checkId}),
  retrieval_preview: noArgs<RetrievalPreview|null>('file'),
  retrieval_apply: command<{sidecar:RetrievalSidecar;token:string},{applied:number;unchanged:number}>('write',{
    session:true,
    success:()=>announce('math-questions-changed',{recommendations:true,catalog:false,metadata:false}),
  }),
  solution_review: command<{request:SolutionReview},{ok:boolean;state:string}>('write',{
    session:true,
    success:(_,a)=>announce('math-questions-changed',{ids:[a.request.id],catalog:false,metadata:false}),
  }),
  recommendation_feedback: command<{request:RecommendationFeedback},{ok:boolean}>('write',{
    session:true,
    success:(_,a)=>{
      const ids=[a.request?.original,a.request?.candidate].filter((id):id is number=>typeof id==='number');
      announce('math-questions-changed',{ids:ids.length?ids:undefined,recommendations:true,catalog:false,metadata:false});
    },
  }),
  curriculum_tree: noArgs<CurriculumTree>('read'),
  curriculum_question: command<Id,QuestionCurriculum>('read',{validate:checkId}),
  curriculum_browse: command<Id & {limit:number},{items:Question[];message:string}>('read',{validate:checkId}),
  curriculum_place: command<{request:CurriculumRequest},{ok:boolean;count:number}>('write',{
    session:true,
    success:(_,a)=>{
      const ids=Array.isArray(a.request?.targets)?a.request.targets.map(t=>t.id):undefined;
      announce('math-questions-changed',{ids,curriculum:true,catalog:true,metadata:false});
    },
  }),
  curriculum_bind_lesson: command<{request:CurriculumLessonRequest},{ok:boolean;count:number}>('write',{
    session:true,
    success:()=>announce('math-questions-changed',{curriculum:true,catalog:true,metadata:false}),
  }),
  taxonomy_list: noArgs<TaxonomyTerm[]>('read'),
  taxonomy_create: command<{term: TaxonomyTerm}, Ack>('write', {session: true, success: () => announce('math-questions-changed', {taxonomy:true, catalog:false, metadata:false})}),
  taxonomy_update: command<{termId: string; term: TaxonomyTerm}, Ack>('write', {session: true, success: () => announce('math-questions-changed', {taxonomy:true, catalog:false, metadata:false})}),
  taxonomy_reverse_lookup: command<{request: LookupRequest}, LookupResult>('read', {session:true}),
  questions_batch_tag: command<{request: BatchTagRequest}, {changed_ids:number[]}>('write', {session:true, success: result => {
    if (result.changed_ids.length) announce('math-questions-changed', {ids:result.changed_ids, metadata:true, catalog:false});
  }}),
  app_info: noArgs<AppInfo>('read'),
  workspace_session: noArgs<string>('read'),
  metadata_get: noArgs<Meta>('read'),
  catalog_get: noArgs<Catalog>('read'),
  questions_list: command<{filter: QuestionFilter}, QuestionPage>('read'),
  question_get: command<Id, Question>('read', {validate: checkId}),
  questions_get_many: command<{ids: number[]}, Question[]>('read', {validate: ({ids}) => checkIds(ids)}),
  recommendations_list: command<{questionId: number; limit: number}, Recommendations>('read', {
    validate: ({questionId, limit}) => {
      checkId({id: questionId});
      if (!Number.isSafeInteger(limit)) throw invalidInput('推荐数量必须为整数');
    },
  }),
  question_create: command<{changes: QuestionChanges}, Question>('write', {
    session: true, success: ({id}) => announce('math-questions-changed', {ids: [id]}),
  }),
  question_update: command<Id & {expectedRevision: number; changes: QuestionChanges}, Question>('write', {
    session: true, success: questionUpdated,
    validate: args => {
      checkId(args);
      if (!positiveId(args.expectedRevision)) throw invalidInput('保存题目必须提供有效的版本号，请重新打开后保存');
    },
  }),
  question_delete: command<Id, Ack>('write', {
    session: true, validate: checkId, success: (_, {id}) => announce('math-questions-changed', {ids: [id]}),
  }),
  baskets_list: noArgs<Basket[]>('read'),
  baskets_get: command<Id, Basket>('read', {session: true, validate: checkId}),
  baskets_questions: command<Id, Question[]>('read', {validate: checkId}),
  baskets_create: command<{patch: BasketPatch}, Basket>('write', {session: true, success: basketChanged}),
  baskets_update: command<Id & {patch: BasketPatch}, Basket>('write', {session: true, validate: checkId, success: basketChanged}),
  baskets_delete: command<Id, Ack>('write', {session: true, validate: checkId, success: (_, args) => basketChanged(args)}),
  mistakes_list: command<{status: string}, Mistake[]>('read'),
  mistake_practice_list: command<{mistakeId: number}, MistakePractice>('read', {session: true}),
  mistake_practice_update: command<{mistakeId: number; patch: PracticePatch}, MistakePractice>('write', {session: true}),
  mistakes_get: command<Id, Mistake>('read', {session: true, validate: checkId}),
  mistakes_create: command<{patch: MistakePatch & {question_id: number}}, Mistake>('write', {session: true, success: mistakeChanged}),
  mistakes_update: command<Id & {patch: MistakePatch}, Mistake>('write', {session: true, validate: checkId, success: mistakeChanged}),
  mistake_review: command<Id & {patch: ReviewPatch}, Mistake>('write', {session: true, validate: checkId, success: mistakeChanged}),
  mistakes_delete: command<Id, Ack>('write', {session: true, validate: checkId, success: (_, args) => mistakeChanged(args)}),
  package_preview: noArgs<PackagePreview | null>('file'),
  package_apply: command<PreviewId & {useIncoming: string[]}, AppliedPackage>('write', {
    session: true, validate: checkToken, success: () => announce('math-questions-changed', {}),
  }),
  package_cancel: command<PreviewId, void>('write', {validate: checkToken}),
  content_template_export: command<{questionIds: number[]}, SavedFile & {count: number} | null>('file', {
    validate: ({questionIds}) => checkIds(questionIds),
  }),
  content_preview: noArgs<ContentPreview | null>('file'),
  content_apply: command<{patch: ContentConfirmation}, AppliedContent>('write', {
    session: true, success: (result, {patch}) => announce('math-questions-changed', {
      ids: result.question_ids ?? patch.reviewed_ids, metadata: true, catalog: false,
    }),
  }),
  content_cancel: command<PreviewId, void>('write', {validate: checkToken}),
  library_export: noArgs<(SavedFile & {count: number; assets: number; originals: number}) | null>('file'),
  original_download: command<{courseId: string; originalId: string}, SavedFile & {sha256: string} | null>('file'),
  backup_create: noArgs<SavedFile | null>('file'),
  backup_restore_preview: noArgs<BackupRestorePreview | null>('file'),
  backup_restore_apply: command<PreviewId, RestoredWorkspace>('write', {session: true, validate: checkToken, success: replaceWorkspace}),
  backup_restore_cancel: command<PreviewId, void>('write', {validate: checkToken}),
  export_start: command<{request: ExportRequest}, ExportDownloadResult | null>('file', {
    session: true, validate: checkExport, success: result => { if (result) announceExports(savedExportFiles(result)); }, failure: announcePartialExports,
  }),
  export_open: command<{outputId: string}, void>('file', {validate: ({outputId}) => checkUuid(outputId)}),
  tasks_list: noArgs<DesktopTask[]>('read'),
  task_cancel: command<{id: string}, void>('lifecycle', {validate: ({id}) => checkUuid(id)}),
  unsaved_state: command<{dirty: boolean}, void>('lifecycle'),
  app_state: noArgs<AppState>('read'),
  app_exit: noArgs<void>('lifecycle'),
};

type Definitions = typeof definitions;
type Commands = {[K in keyof Definitions]: ReturnType<Definitions[K]['bind']>};
// Object.entries loses the key/function relationship. Each method binds the same registry key used for its IPC name.
export const commands = Object.fromEntries(Object.entries(definitions).map(([name, spec]) => [name, spec.bind(name)])) as Commands;
export const commandMetadata = Object.fromEntries(Object.entries(definitions).map(([name, {kind, session}]) => [name, {kind, session}])) as
  Record<keyof Definitions, {kind: Operation; session: boolean}>;

export const backupCreate = commands.backup_create;
export const libraryExport = commands.library_export;
export const isCancelled = (error: unknown) => (error as ServiceError)?.code === 'cancelled';
export async function exportFile(request: ExportRequest) {
  try { return await commands.export_start({request}); }
  catch (error) { if (isCancelled(error)) return null; throw error; }
}
export const openExport = (outputId: string) => commands.export_open({outputId});
export const tasksList = commands.tasks_list;
export const taskCancel = (id: string) => commands.task_cancel({id});
export const setUnsavedState = (dirty: boolean) => commands.unsaved_state({dirty});
export const applicationState = commands.app_state;
export const exitApplication = commands.app_exit;
export function onTaskProgress(handler: (task: DesktopTask) => void): Promise<UnlistenFn> {
  return listen<DesktopTask>('task-progress', event => handler(event.payload));
}
export function onCloseRequested(handler: () => void): Promise<UnlistenFn> {
  return listen<AppState>('close-requested', handler);
}
