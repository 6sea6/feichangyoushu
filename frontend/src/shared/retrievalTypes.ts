export type RetrievalDomain = 'geometry'|'algebra'|'statistics'|'mixed'|'unknown';
export type EdgeTier = 'equivalent'|'variant'|'inferred_equivalent'|'inferred_variant'|'related'|'fallback';
export type RetrievalSidecar = {format:'math-bank-retrieval'; version:1|2|3; entries:Record<string,unknown>[]};
export type DraftInfo = {source_key:string; content_digest:string; profile_revision:number; state:'pending'|'blocked'|'stale'|'rejected'|'adopted'; draft:{html:string; origin:string; verification:string}};
export type RetrievalInfo = {id:number; source_key:string; expected_revision:number; content_digest:string; asset_hashes:Record<string,string>; answer_digest:string; scopes:string[]; profile:{state:string;profile:Record<string,unknown>&{domain?:RetrievalDomain}}|null; draft:DraftInfo|null; model_labels?:string[]; teacher_answer_html:string|null};
export type RetrievalPreview = {sidecar:RetrievalSidecar;plan:{token:string;conflicts:number;items:{id:number;source_key:string;status:string;has_draft:boolean;draft_summary?:string|null;reasons:string[]}[]}};
export type SolutionReview = {id:number;source_key:string;expected_revision:number;content_digest:string;profile_revision:number;action:'adopt'|'reject';html:string|null};
export type RecommendationFeedback = {original:number;candidate:number;original_digest:string;candidate_digest:string;original_scope:string;candidate_scope:string;verdict:'pair'|'part'|'reject'};
