export type CurriculumNode = {id:string;parent_id:string|null;kind:string;title:string;code:string|null;order:number;volume:string|null;printed_page:number|null;pdf_page:number|null;pdf_sha256:string|null;verification:string;publication_status:string;optional:boolean;seed_revision:number};
export type CurriculumTree = {revision:number;nodes:CurriculumNode[];note:string};
export type CurriculumPlacement = {node_id:string;scope:string;origin:'lesson_inherited'|'lesson_confirmed'|'chapter_range'|'question_explicit'|'retrieval_v2'};
export type QuestionCurriculum = {question_id:number;source_key:string;question_revision:number;binding_revision:number;lesson_key:string;lesson_revision:number;placements:CurriculumPlacement[];scopes:string[];unassigned:boolean};
export type CurriculumTarget = {id:number;source_key:string;expected_revision:number;expected_binding_revision:number};
export type CurriculumRequest = {targets:CurriculumTarget[];scope:string;node_ids:string[];reset?:boolean};
export type CurriculumLessonRequest = {question_id:number;source_key:string;expected_revision:number;lesson_key:string;expected_binding_revision:number;node_ids:string[];reset?:boolean};
