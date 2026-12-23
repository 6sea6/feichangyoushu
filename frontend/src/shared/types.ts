import type {Basket, PaperSettings} from '../basketDraft';
import type {CatalogNode} from '../CatalogTree';
import type {PreviewQuestion} from '../continuousPreview';
import type {ImportStructure} from '../ImportStructurePreview';
import type {EdgeTier} from './retrievalTypes';

export type {Basket} from '../basketDraft';

export const recommendationLabels = {
  confirmed: '教师已确认', focused: '共同任务与条件候选', topic_related: '相关内容参考', text_fallback: '题干／公式结构参考',
} as const;
export type RecommendationTier = keyof typeof recommendationLabels;
export type RecommendationEvidence = {
  subtopics: string[]; topics: string[]; strong_methods: string[]; weak_methods: string[];
  shared_terms: number; bm25: number; shared_shapes: number; repeated_formulas: number; whole_reprint: boolean;
};
type RankedQuestion = {match_kind?:string; edge_tier?:EdgeTier; original_scope?:string; candidate_scope?:string; step?:string; recommendation_tier?: RecommendationTier; recommendation_reason?: string; evidence?: RecommendationEvidence};

export type Question = RankedQuestion & Omit<PreviewQuestion, 'pages'> & {
  id: number;
  revision?: number;
  source_key?: string;
  plain_text?: string;
  score?: number | null;
  stem_html: string;
  pages?: {id: string; html: string}[];
  group: string;
  chapter: string;
  lesson: string;
  knowledge: string[];
  methods: string[];
  preview_models?: string[];
  difficulty: number;
  answer_html?: string;
  latex?: string;
  notes?: string;
  reviewed?: boolean;
  answer_reviewed?: boolean;
  recommendation_group?: string;
  transcription_status?: string;
  transcription_warnings?: string[];
  source_pages?: {id: string; html: string}[];
  source_image?: string;
  source_page_image?: string;
  needs_image_review?: boolean;
  ocr_text?: string;
};

export type QuestionFilter = {
  q?: string; group?: string; chapter?: string; lesson?: string;
  curriculum_node?: string; curriculum_unassigned?: boolean;
  knowledge?: string; method?: string; question_type?: string;
  difficulty?: number | null; page?: number; page_size?: number;
};
export type SearchSuggestion = {
  kind: 'model' | 'curriculum';
  id: string;
  label: string;
  display: string;
  matched_alias?: string;
  match_kind: 'exact' | 'alias' | 'fuzzy' | 'typo';
  count: number;
};
export type QuestionPage = {items: Question[]; total: number; page: number; page_size: number; suggestions?: SearchSuggestion[]};
export type Recommendations = {
  items: Question[]; references?: Question[]; groups: Record<'巩固' | '同类' | '提升', Question[]>; total: number; message: string;
};
export type Meta = {
  question_types: string[]; groups: string[]; chapters: string[]; lessons: string[];
  knowledge: string[]; methods: string[]; counts?: Record<string, number>;
  question_type_counts?: Record<string, number>; workspace_warnings?: {code: string; message: string}[];
};
export type Mistake = {
  id: number; question_id: number; cause: string; notes: string; status: string;
  review_records?: {note: string; status: string; created_at?: string; date?: string}[]; question?: Question;
};
export type BasketPatch = Partial<Omit<Basket, 'id' | 'settings'>> & {settings?: Partial<PaperSettings>; complete_items?: boolean};
export type MistakePatch = Partial<Pick<Mistake, 'cause' | 'notes' | 'status'>>;
export type ReviewPatch = {note?: string; status?: string};
export type PracticeFields = {original_scope: string; candidate_scope: string; step: string};
export type PracticeAssessment = 'unassessed' | 'full' | 'partial' | 'mismatch';
export type PracticeErrorContext = {cause: string; notes: string; review_notes: string[]};
export type PracticeItem = RankedQuestion & PracticeFields & {
  question_id: number; question: Question | null; source: 'auto' | 'teacher';
  state: 'auto' | 'confirmed' | 'hidden'; original_revision: number; candidate_revision: number;
  needs_review: boolean; missing?: boolean; restore_state?: 'auto' | 'confirmed';
  candidate_scopes?: string[];
  assessment?: PracticeAssessment; error_basis?: string; assessment_stale?: boolean;
};
export type MistakePractice = {
  mistake_id: number; question_id: number; mistake_token: string; original_revision: number;
  version: number; original_scopes: string[]; items: PracticeItem[];
  error_context?: PracticeErrorContext; error_context_token?: string;
};
export type PracticePatch = Partial<PracticeFields> & {
  question_id: number; state: PracticeItem['state']; original_revision: number;
  candidate_revision: number; expected_version: number; mistake_token: string;
  replace_question_id?: number; replace_revision?: number;
  assessment?: PracticeAssessment; error_basis?: string; expected_error_context?: string;
};
export type Catalog = {sources: CatalogNode[]; uncatalogued_count: number};

export type PackagePreview = {
  preview_id: string; digest: string; structure: ImportStructure;
  package: {id: string; title: string; revision: number | string};
  counts: {new: number; updated: number; unchanged: number; conflicts: number};
  changes: {
    key: string; id: number | null; number?: string; path: string[];
    kind: 'new' | 'updated' | 'unchanged' | 'conflict'; fields: string[]; local?: Question; incoming: Omit<Question, 'id'>;
  }[];
  originals: {id: string; title: string; file: string; sha256: string; size: number}[];
};
export type AppliedPackage = {
  ok: boolean; new: number; updated: number; kept_local: number; question_ids: number[]; previous_backup: SavedFile;
  cleanup_pending?: boolean; cleanup_message?: string;
};
export type ContentFields = {knowledge: string[]; methods: string[]; difficulty: number | ''; answer_html: string; latex: string; notes: string};
export type ContentQuestion = {
  id: number; expected_revision: number; stem_html: string; changed_fields: (keyof ContentFields)[];
  before: ContentFields; after: ContentFields; answer_changed: boolean;
};
export type ContentPreview = {preview_id: string; expires_in: number; count: number; questions: ContentQuestion[]};
export type ContentConfirmation = {preview_id: string; reviewed_ids: number[]; answer_reviewed_ids: number[]};
export type AppliedContent = {ok: boolean; updated: number; question_ids: number[]};
type BackupWarning = {code: string; message?: string; count: number; sample_record_ids: number[]};
export type BackupRestorePreview = {
  preview_id: string; expires_in: number; filename: string;
  counts: {questions: number; baskets: number; snapshots: number; mistakes: number; assets: number; originals: number};
  warnings: BackupWarning[];
};
export type RestoredWorkspace = {
  ok: boolean; message: string; counts: Record<string, number>; warnings: BackupWarning[]; workspace_session: string;
  cleanup_pending?: boolean; cleanup_message?: string; cache_cleanup_pending?: boolean;
  cache_cleanup_message?: string; task_history_warning?: string;
};

export type AppInfo = {version: string; source_revision: string; phase: string; packaged_protocol: boolean};
export type AppState = {dirty: boolean; busy: boolean};
export type SavedFile = {filename: string; bytes: number; count?: number};
export type ExportFormat = 'html' | 'docx' | 'pdf';
export type AnswerLayout = "inline_full" | "end_compact" | "end_full";
export type ExportRequest = {
  source: {kind: 'catalog'; question_ids: number[]} | {kind: 'basket'; basket_id: number; draft?: BasketPatch};
  format: ExportFormat; teacher?: boolean; title?: string; settings?: Record<string, unknown> & { answer_layout?: AnswerLayout };
};
export type ExportResult = SavedFile & {
  output_id: string; saved_path: string; questions: number; image_body_question_ids?: number[];
};
export type ExportDownloadResult = (ExportResult | {files: ExportResult[]; questions: number}) & {task_history_warning?: string};
export type ServiceError = {code?: string; message?: string; details?: unknown};
export type ExportTaskProgress = {
  format: ExportFormat; completed_files: number; total_files: number; current_file: number;
  filename: string; items_done: number; items_total: number;
};
export type DesktopTask = {
  task_history_warning?: string;
  id: number; task_id: string; kind: string; request: unknown;
  status: 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled';
  stage: string; progress: number; can_cancel: boolean; error?: ServiceError; export_progress?: ExportTaskProgress;
};

export type {TaxonomyTerm, TermKind, LookupRequest, LookupResult, BatchTagRequest} from './taxonomyTypes';
