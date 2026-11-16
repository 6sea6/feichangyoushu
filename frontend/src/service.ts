import { invoke as rawInvoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

type ServiceError = { code?: string; message?: string; details?: unknown };

let workspaceEpoch = 0;
export function workspaceGeneration(){return workspaceEpoch;}
let sessionPromise: Promise<string> | undefined;
const sessionCommands = new Set(['question_create','question_update','question_delete','baskets_get','baskets_create','baskets_update','baskets_delete','mistakes_get','mistakes_create','mistakes_update','mistakes_delete','mistake_review','package_apply','content_apply','backup_restore_apply']);
export type QuestionChange = { ids?: number[] };
export function onQuestionsChanged(listener: (change: QuestionChange)=>void) {
  const handler=(event:Event)=>listener((event as CustomEvent<QuestionChange>).detail);
  window.addEventListener('math-questions-changed',handler);
  return ()=>window.removeEventListener('math-questions-changed',handler);
}
function announceQuestions(change:QuestionChange) {
  window.dispatchEvent?.(new CustomEvent('math-questions-changed',{detail:change}));
}
export function onWorkspaceReplaced(listener:()=>void) {
  window.addEventListener('math-workspace-replaced',listener);
  return ()=>window.removeEventListener('math-workspace-replaced',listener);
}
function staleWorkspace() {return Object.assign(new Error('工作区已恢复，请重新打开编辑对象'),{code:'workspace_session_changed'});}
async function invoke<T>(command:string,args?:Record<string,unknown>):Promise<T> {
  const epoch=workspaceEpoch;
  const session=sessionCommands.has(command)
    ? await (sessionPromise??=rawInvoke<string>('workspace_session').catch(error=>{sessionPromise=undefined;throw error;})) : undefined;
  if(epoch!==workspaceEpoch)throw staleWorkspace();
  const result=await rawInvoke<T>(command,session===undefined?args:{...args,workspaceSession:session});
  if(epoch!==workspaceEpoch)throw staleWorkspace();
  if(command==='backup_restore_apply') {
    const next=(result as {workspace_session?:string})?.workspace_session;
    if(!next)throw new Error('恢复响应缺少工作区会话，请重启程序');
    sessionPromise=Promise.resolve(next);workspaceEpoch++;
    try{globalThis.localStorage?.setItem('qinghe-selection','[]');}catch{/* A storage failure cannot retain the previous UI session. */}
    window.dispatchEvent?.(new Event('math-workspace-replaced'));
  } else if(['question_create','question_update','question_delete'].includes(command)) {
    const id=Number((result as {id?:number})?.id??args?.id);
    announceQuestions({ids:Number.isSafeInteger(id)?[id]:undefined});
  } else if(command==='package_apply'||command==='content_apply')announceQuestions({});
  return result;
}


function invalidInput(message: string): Error & ServiceError {
  return Object.assign(new Error(message), { code: 'invalid_input' });
}

function requestPatch(init?: RequestInit): Record<string, unknown> {
  if (typeof init?.body !== 'string') throw invalidInput('请求内容必须为 JSON 对象');
  let value: unknown;
  try {
    value = JSON.parse(init.body);
  } catch {
    throw invalidInput('请求内容不是有效的 JSON');
  }
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    throw invalidInput('请求内容必须为 JSON 对象');
  }
  return value as Record<string, unknown>;
}

function recordId(value: string | null): number {
  if (value === null || !/^[0-9]+$/.test(value)) throw invalidInput('记录编号必须为正整数');
  const identity = Number(value);
  if (!Number.isSafeInteger(identity) || identity < 1) throw invalidInput('记录编号必须为正整数');
  return identity;
}

function previewId(patch: Record<string, unknown>): string {
  if (typeof patch.preview_id !== 'string' || !patch.preview_id.trim()) {
    throw invalidInput('预览标识无效，请重新选择文件并预览');
  }
  return patch.preview_id;
}

function errorMessage(error: unknown): string {
  const detail = error as ServiceError;
  const message = error instanceof Error ? error.message : detail?.message || String(error);
  const errors = (detail?.details as { errors?: unknown[] } | undefined)?.errors;
  if (!Array.isArray(errors) || !errors.length) return message;
  return message + '\n' + errors.map(value => {
    if (!value || typeof value !== 'object') return String(value);
    const issue = value as { id?: unknown; field?: string; message?: string };
    return `题 ${issue.id ?? '?'} · ${issue.field || '格式'}：${issue.message || '内容无效'}`;
  }).join('\n');
}

function serviceFailure(error: unknown): Error & ServiceError {
  const message = errorMessage(error);
  if (error instanceof Error && message === error.message) return error;
  const detail = error as ServiceError;
  return Object.assign(new Error(message), { code: detail?.code, details: detail?.details });
}

async function nativeCommand<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) throw invalidInput('此文件操作需要桌面工作空间');
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw serviceFailure(error);
  }
}

function withAbortSignal<T>(request: () => Promise<T>, signal?: AbortSignal | null): Promise<T> {
  if (!signal) return request();
  if (signal.aborted) return Promise.reject(new DOMException('请求已取消', 'AbortError'));
  return new Promise<T>((resolve, reject) => {
    let settled = false;
    const finish = (complete: () => void) => {
      if (settled) return;
      settled = true;
      signal.removeEventListener('abort', abort);
      complete();
    };
    const abort = () => finish(() => reject(new DOMException('请求已取消', 'AbortError')));
    signal.addEventListener('abort', abort, { once: true });
    if (signal.aborted) {
      abort();
      return;
    }
    try {
      request().then(
        value => finish(() => resolve(value)),
        error => finish(() => reject(error)),
      );
    } catch (error) {
      finish(() => reject(error));
    }
  });
}

async function desktopRequest<T>(path: string, init?: RequestInit): Promise<T> {
  const url = new URL(path, 'https://application.invalid');
  const method = (init?.method || 'GET').toUpperCase();
  try {
    if (!path.startsWith('/') || url.origin !== 'https://application.invalid') {
      throw invalidInput('桌面请求仅支持应用内业务入口');
    }
    if (method === 'GET' && url.pathname === '/health') return await invoke<T>('app_info');
    if (method === 'GET' && url.pathname === '/meta') return await invoke<T>('metadata_get');
    if (method === 'GET' && url.pathname === '/catalog') return await invoke<T>('catalog_get');
    if (method === 'POST' && url.pathname === '/packages/preview') {
      if (init?.body != null) throw invalidInput('桌面数据包须通过本机文件选择器打开');
      return await invoke<T>('package_preview');
    }
    if (method === 'POST' && url.pathname === '/packages/apply') {
      const patch = requestPatch(init);
      const token = previewId(patch);
      if (!Array.isArray(patch.use_incoming) || !patch.use_incoming.every(value => typeof value === 'string')) {
        throw invalidInput('新版题目选择必须为题目编号列表');
      }
      return await invoke<T>('package_apply', { previewId: token, useIncoming: patch.use_incoming });
    }
    if (method === 'POST' && url.pathname === '/packages/cancel') {
      return await invoke<T>('package_cancel', { previewId: previewId(requestPatch(init)) });
    }
    if (method === 'POST' && url.pathname === '/content/preview') {
      if (init?.body != null) throw invalidInput('桌面填写文件须通过本机文件选择器打开');
      return await invoke<T>('content_preview');
    }
    if (method === 'POST' && url.pathname === '/content/apply') {
      return await invoke<T>('content_apply', { patch: requestPatch(init) });
    }
    if (method === 'POST' && url.pathname === '/content/cancel') {
      return await invoke<T>('content_cancel', { previewId: previewId(requestPatch(init)) });
    }
    if (method === 'POST' && url.pathname === '/backup') {
      if (init?.body != null) throw invalidInput('桌面备份须通过本机保存对话框创建');
      return await invoke<T>('backup_create');
    }
    if (method === 'POST' && url.pathname === '/restore/preview') {
      if (init?.body != null) throw invalidInput('桌面备份须通过本机文件选择器打开');
      return await invoke<T>('backup_restore_preview');
    }
    if (method === 'POST' && url.pathname === '/restore/apply') {
      return await invoke<T>('backup_restore_apply', { previewId: previewId(requestPatch(init)) });
    }
    if (method === 'POST' && url.pathname === '/restore/cancel') {
      return await invoke<T>('backup_restore_cancel', { previewId: previewId(requestPatch(init)) });
    }
    if (method === 'GET' && url.pathname === '/questions') {
      const filter: Record<string, string | number> = Object.fromEntries(url.searchParams);
      for (const field of ['page', 'page_size', 'difficulty']) {
        if (filter[field] !== undefined && filter[field] !== '') filter[field] = Number(filter[field]);
        else delete filter[field];
      }
      return await invoke<T>('questions_list', { filter });
    }
    if(method==='POST'&&url.pathname==='/questions'){
      return await invoke<T>('question_create',{changes:requestPatch(init)});
    }
    if (method === 'POST' && url.pathname === '/questions/batch') {
      const ids = requestPatch(init).ids;
      if (!Array.isArray(ids) || !ids.every(id => typeof id === 'number' && Number.isSafeInteger(id) && id > 0)) {
        throw invalidInput('题目批量查询编号无效');
      }
      return await invoke<T>('questions_get_many', { ids });
    }
    const question = /^\/questions\/([0-9]+)$/.exec(url.pathname);
    if (method === 'GET' && question) return await invoke<T>('question_get', { id: recordId(question[1]) });
    if (method === 'PATCH' && question) {
      const { expected_revision: expectedRevision, ...changes } = requestPatch(init);
      if (typeof expectedRevision !== 'number' || !Number.isSafeInteger(expectedRevision) || expectedRevision < 1) {
        throw invalidInput('保存题目必须提供有效的版本号，请重新打开后保存');
      }
      return await invoke<T>('question_update', { id: recordId(question[1]), expectedRevision, changes });
    }
    if (method === 'DELETE' && question) return await invoke<T>('question_delete', { id: recordId(question[1]) });
    if (method === 'GET' && url.pathname === '/recommendations') {
      const questionId = recordId(url.searchParams.get('question_id'));
      const limitText = url.searchParams.get('limit');
      const limit = limitText === null ? 12 : Number(limitText);
      if (limitText !== null && (!/^-?[0-9]+$/.test(limitText) || !Number.isSafeInteger(limit))) {
        throw invalidInput('推荐数量必须为整数');
      }
      return await invoke<T>('recommendations_list', { questionId, limit });
    }
    if (method === 'GET' && url.pathname === '/baskets') return await invoke<T>('baskets_list');
    if (method === 'POST' && url.pathname === '/baskets') {
      return await invoke<T>('baskets_create', { patch: requestPatch(init) });
    }
    const basketQuestions = /^\/baskets\/([0-9]+)\/questions$/.exec(url.pathname);
    if (method === 'GET' && basketQuestions) {
      return await invoke<T>('baskets_questions', { id: recordId(basketQuestions[1]) });
    }
    const basket = /^\/baskets\/([0-9]+)$/.exec(url.pathname);
    if (method === 'GET' && basket) return await invoke<T>('baskets_get', { id: recordId(basket[1]) });
    if (method === 'PATCH' && basket) {
      return await invoke<T>('baskets_update', { id: recordId(basket[1]), patch: requestPatch(init) });
    }
    if (method === 'DELETE' && basket) return await invoke<T>('baskets_delete', { id: recordId(basket[1]) });

    if (method === 'GET' && url.pathname === '/mistakes') {
      return await invoke<T>('mistakes_list', { status: url.searchParams.get('status') || '' });
    }
    if (method === 'POST' && url.pathname === '/mistakes') {
      return await invoke<T>('mistakes_create', { patch: requestPatch(init) });
    }
    const mistake = /^\/mistakes\/([0-9]+)$/.exec(url.pathname);
    if (method === 'GET' && mistake) return await invoke<T>('mistakes_get', { id: recordId(mistake[1]) });
    if (method === 'PATCH' && mistake) {
      return await invoke<T>('mistakes_update', { id: recordId(mistake[1]), patch: requestPatch(init) });
    }
    if (method === 'DELETE' && mistake) return await invoke<T>('mistakes_delete', { id: recordId(mistake[1]) });
    const review = /^\/mistakes\/([0-9]+)\/reviews$/.exec(url.pathname);
    if (method === 'POST' && review) {
      return await invoke<T>('mistake_review', { id: recordId(review[1]), patch: requestPatch(init) });
    }
    throw new Error('此入口尚未通过桌面迁移验收，当前原型暂不可用。');
  } catch (error) {
    throw serviceFailure(error);
  }
}

async function legacyRequest<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch('/api' + path, {
    ...init,
    headers: init?.body instanceof FormData ? init.headers : { 'Content-Type': 'application/json', ...init?.headers },
  });
  if (!response.ok) {
    let message = `请求失败（${response.status}）`;
    try {
      const data = await response.json();
      message = typeof data.detail === 'string' ? data.detail : data.detail?.message
        ? data.detail.message + (data.detail.errors?.length ? '\n' + data.detail.errors.map((error: { id?: number; field?: string; message: string }) => `题 ${error.id ?? '?'} · ${error.field || '格式'}：${error.message}`).join('\n') : '')
        : JSON.stringify(data.detail || data.error || message);
    } catch { /* response may be text */ }
    throw new Error(message);
  }
  if (response.status === 204) return undefined as T;
  return response.json();
}

export function api<T>(path: string, init?: RequestInit): Promise<T> {
  return isTauri()
    ? withAbortSignal(() => desktopRequest<T>(path, init), init?.signal)
    : legacyRequest<T>(path, init);
}

export function isDesktop(): boolean {
  return isTauri();
}

export type SavedFile = { filename: string; bytes: number; count?: number };

export async function contentTemplateExport(questionIds: number[] = []): Promise<SavedFile | null> {
  if (!Array.isArray(questionIds) || questionIds.some(id => !Number.isSafeInteger(id) || id < 1)) {
    throw invalidInput('模板题号必须为正整数');
  }
  return nativeCommand('content_template_export', { questionIds });
}

export function contentPreviewOpen<T>(): Promise<T | null> {
  return nativeCommand('content_preview');
}

export function backupCreate(): Promise<SavedFile | null> {
  return nativeCommand('backup_create');
}

export function libraryExport(): Promise<SavedFile | null> {
  return nativeCommand('library_export');
}

export function backupRestorePreviewOpen<T>(): Promise<T | null> {
  return nativeCommand('backup_restore_preview');
}

export type ExportFormat = 'html' | 'docx' | 'pdf';
export type ExportRequest = {
  source: { kind: 'catalog'; question_ids: number[] }
    | { kind: 'basket'; basket_id: number; draft?: Record<string, unknown> };
  format: ExportFormat;
  teacher?: boolean;
  title?: string;
  settings?: Record<string, unknown>;
};
export type ExportResult = SavedFile & { output_id:string;saved_path: string; questions: number; image_body_question_ids?: number[] };
export type ExportDownloadResult = ExportResult | { files:ExportResult[];questions:number };
export function savedExportFiles(result:ExportDownloadResult):ExportResult[]{return 'files' in result?result.files:[result];}
function announceExports(files:ExportResult[]){
  if(typeof window.dispatchEvent==='function')for(const file of files)window.dispatchEvent(new CustomEvent('math-export-saved',{detail:file}));
}
export function exportFile(request: ExportRequest): Promise<ExportDownloadResult | null> {
  if (!isDesktop()) throw invalidInput('旧网页导出已停用，请使用当前 Rust 桌面版');
  // The backend accepts the former PDF value for retrying saved tasks.
  if (!['html', 'docx', 'pdf', 'native_pdf'].includes(request.format)) throw invalidInput('导出格式无效');
  if (request.source.kind === 'catalog') {
    if (!request.source.question_ids.length || request.source.question_ids.some(id => !Number.isSafeInteger(id) || id < 1)) throw invalidInput('请选择有效题目');
  } else if (request.source.kind === 'basket') {
    recordId(String(request.source.basket_id));
  } else {
    throw invalidInput('不支持的导出来源，快照功能已移除');
  }
  return nativeCommand<ExportDownloadResult|null>('export_start', { request }).then(result=>{if(result)announceExports(savedExportFiles(result));return result;}).catch(error=>{
    const partial=(error as ServiceError)?.details as {saved_files?:ExportResult[]}|undefined;
    if(Array.isArray(partial?.saved_files))announceExports(partial.saved_files);
    if(isCancelled(error))return null;throw error;
  });
}
export function isCancelled(error:unknown){return(error as ServiceError)?.code==='cancelled';}
export function openExport(outputId:string):Promise<void>{if(!/^[a-f0-9]{32}$/.test(outputId))throw invalidInput('成果标识无效');return nativeCommand('export_open',{outputId});}

export type ExportTaskProgress={format:'docx'|'pdf'|'html';completed_files:number;total_files:number;current_file:number;filename:string;items_done:number;items_total:number};
export type DesktopTask={id:number;task_id:string;kind:string;request:unknown;status:'queued'|'running'|'succeeded'|'failed'|'cancelled';stage:string;progress:number;can_cancel:boolean;error?:ServiceError;export_progress?:ExportTaskProgress};
// Active snapshot only; this session's failures are retained from task-progress events.
export function tasksList():Promise<DesktopTask[]>{return nativeCommand('tasks_list');}
export function taskCancel(id:string):Promise<void>{if(!/^[a-f0-9]{32}$/.test(id))throw invalidInput('任务编号无效');return nativeCommand('task_cancel',{id});}
export function setUnsavedState(dirty:boolean):Promise<void>{return nativeCommand('unsaved_state',{dirty});}
export function applicationState():Promise<{busy:boolean;dirty:boolean}>{return nativeCommand('app_state');}
export function exitApplication():Promise<void>{return nativeCommand('app_exit');}
export function onTaskProgress(handler:(task:DesktopTask)=>void):Promise<UnlistenFn>{return listen<DesktopTask>('task-progress',event=>handler(event.payload));}
export function onCloseRequested(handler:()=>void):Promise<UnlistenFn>{return listen('close-requested',handler);}

export async function getQuestionsBatch<T extends { id: number }>(ids: number[]): Promise<T[]> {
  if (!ids.length) return [];
  if (isDesktop()) {
    return await api<T[]>('/questions/batch', { method: 'POST', body: JSON.stringify({ ids }) });
  }
  return await Promise.all(ids.map(id => api<T>(`/questions/${id}`)));
}
