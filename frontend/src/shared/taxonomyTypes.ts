export type TermKind = 'domain' | 'topic' | 'subtopic' | 'method_group' | 'method';
export type TaxonomyTerm = {
  id: string; kind: TermKind; name: string; parent_id: string | null; aliases: string[];
  curriculum_tier: 'core' | 'extension' | null; weight_tier: 'strong' | 'weak' | null;
  action_spec: string | null; textbook_refs: Record<string,string[]>; active: boolean; former_names: string[];
};
export type LookupRequest = {term_id: string; keywords?: string[]; example_ids?: number[]; limit?: number};
export type TagTarget = {id: number; source_key: string; expected_revision: number};
export type TagChanges = {add?: string[]; remove?: string[]};
export type BatchTagRequest = {targets: TagTarget[]; knowledge?: TagChanges; methods?: TagChanges};
export type LookupResult = {
  references?: Array<{question: import('./types').Question; reasons:string[]}>; retrieved_total?:number;items: {question: import('./types').Question & {source_key: string; revision: number}; reasons: string[]}[]; total: number};
