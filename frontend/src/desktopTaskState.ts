import type {DesktopTask,ExportResult} from './service';

export const isActiveTask=(task:DesktopTask)=>task.status==='queued'||task.status==='running';
export type TaskPanelState={
    tasks:DesktopTask[];
    outputs:ExportResult[];
    opened:boolean;
    revision:number;
    eventVersions:ReadonlyMap<string,number>;
    settled:ReadonlySet<string>;
};
export type TaskPanelAction=
    |{type:'progress';task:DesktopTask}
    |{type:'snapshot';tasks:DesktopTask[];startedAt:number}
    |{type:'saved';output:ExportResult}
    |{type:'dismiss-task';id:string}
    |{type:'dismiss-output';id:string}
    |{type:'clear-ended'}
    |{type:'toggle'}
    |{type:'collapse'};
export const createTaskPanelState=():TaskPanelState=>({tasks:[],outputs:[],opened:false,revision:0,eventVersions:new Map(),settled:new Set()});
const ordered=(tasks:DesktopTask[])=>tasks.sort((a,b)=>Number(isActiveTask(b))-Number(isActiveTask(a))||b.id-a.id);
const outputKey=(output:ExportResult)=>output.saved_path?output.saved_path.replaceAll('/','\\').toLowerCase():output.output_id;

/** Snapshots describe active work only. Live terminal events always win over older reads. */
export function reduceTaskPanel(state:TaskPanelState,action:TaskPanelAction):TaskPanelState{
    let next=state;
    switch(action.type){
        case 'progress':{
            const task=action.task;
            const old=state.tasks.find(item=>item.task_id===task.task_id);
            if(state.settled.has(task.task_id)&&!(old?.status==='failed'&&task.status==='failed'))break;
            const revision=state.revision+1;
            const eventVersions=new Map(state.eventVersions).set(task.task_id,revision);
            const settled=new Set(state.settled);
            if(!isActiveTask(task))settled.add(task.task_id);
            const tasks=state.tasks.filter(item=>item.task_id!==task.task_id);
            if(isActiveTask(task)||task.status==='failed')tasks.push(task);
            next={...state,tasks:ordered(tasks),revision,eventVersions,settled};
            break;
        }
        case 'snapshot':{
            const incoming=new Map(action.tasks.filter(isActiveTask).map(task=>[task.task_id,task]));
            const tasks=new Map(state.tasks.filter(task=>task.status==='failed'||(state.eventVersions.get(task.task_id)??0)>action.startedAt).map(task=>[task.task_id,task]));
            for(const [id,task] of incoming){
                if(!state.settled.has(id)&&(state.eventVersions.get(id)??0)<=action.startedAt)tasks.set(id,task);
            }
            next={...state,tasks:ordered([...tasks.values()])};
            break;
        }
        case 'saved':
            next={...state,outputs:[action.output,...state.outputs.filter(old=>old.output_id!==action.output.output_id&&outputKey(old)!==outputKey(action.output))].slice(0,3),opened:true};
            break;
        case 'dismiss-task':
            next={...state,tasks:state.tasks.filter(task=>task.task_id!==action.id||isActiveTask(task))};
            break;
        case 'dismiss-output':
            next={...state,outputs:state.outputs.filter(output=>output.output_id!==action.id)};
            break;
        case 'clear-ended':
            next={...state,tasks:state.tasks.filter(isActiveTask),outputs:[]};
            break;
        case 'toggle':next={...state,opened:!state.opened};break;
        case 'collapse':next={...state,opened:false};break;
    }
    return next.tasks.length||next.outputs.length?next:{...next,opened:false};
}

export function taskTitle(task:DesktopTask):string{
    if(task.kind==='export'){
        const format=task.request&&typeof task.request==='object'?(task.request as {format?:string}).format:undefined;
        return format==='docx'?'生成 Word 文档':format==='pdf'?'生成 PDF 文档':format==='html'?'生成 HTML 课件':'生成文件';
    }
    return ({library_export:'导出全部题库',backup_create:'备份题库',package_preview:'预览数据包',package_apply:'导入数据包',restore_preview:'预览备份',restore_apply:'恢复备份',content_preview:'预览填写结果',content_apply:'应用填写结果'} as Record<string,string>)[task.kind]||'后台任务';
}
