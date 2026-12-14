import {useCallback,useEffect,useRef,useState}from 'react';
import {applicationState,libraryExport,backupCreate,exitApplication,exportFile,onExportSaved,onCloseRequested,onTaskProgress,openExport,taskCancel,tasksList,type DesktopTask,type ExportRequest}from './service';
import {createTaskPanelState,isActiveTask,reduceTaskPanel,taskTitle,exportCountLabel,taskStageLabel,activeExportSummary,type TaskPanelAction}from './desktopTaskState';
import {discardUnsavedChanges,hasUnsavedChanges,saveUnsavedChanges,subscribeUnsavedChanges,synchronizeUnsavedState,unsavedKeys}from './unsavedChanges';
import {Modal}from './Modal';

function unsavedNames(){
    const names=unsavedKeys().map(key=>key==='basket'?'组卷题篮':key==='editor'?'题目详情':key.startsWith('mistake-practice:')?'错题相似练习校订':key.startsWith('mistake:')?'错题笔记':'当前页面');
    return [...new Set(names)].join('、');
}

export default function DesktopTasks({navigate,toast}:{navigate:(view:'import'|'content'|'settings')=>void;toast:(message:string,error?:boolean)=>void}){
    const[panel,setPanel]=useState(createTaskPanelState);
    const panelRef=useRef(panel);
    const[closing,setClosing]=useState(false);const[waiting,setWaiting]=useState(false);const[dirty,setDirty]=useState(hasUnsavedChanges);const[dirtyNames,setDirtyNames]=useState(unsavedNames);
    const attempt=useRef(0);const refreshId=useRef(0);
    // Update the ref synchronously so events received during a pending read cannot be overwritten.
    const dispatch=useCallback((action:TaskPanelAction)=>{
        panelRef.current=reduceTaskPanel(panelRef.current,action);
        setPanel(panelRef.current);
    },[]);
    useEffect(()=>onExportSaved(output=>dispatch({type:'saved',output})),[dispatch]);
    useEffect(()=>{
        let disposed=false;const cleanups:(()=>void)[]=[];
        const refresh=(notify:boolean)=>{
            const request=++refreshId.current;const startedAt=panelRef.current.revision;
            void tasksList().then(tasks=>{
                if(!disposed&&request===refreshId.current)dispatch({type:'snapshot',tasks,startedAt});
            }).catch(error=>{if(!disposed&&notify)toast(error.message,true);});
        };
        const requestClose=async()=>{
            const token=++attempt.current;const valid=()=>!disposed&&token===attempt.current;
            setWaiting(false);refresh(false);
            const confirm=()=>{setDirty(hasUnsavedChanges());setDirtyNames(unsavedNames());setClosing(true);};
            try{
                if(hasUnsavedChanges()){confirm();return;}
                // The native flag can lag a saved draft or survive a frontend reload.
                // Reconcile it before deciding whether a confirmation is necessary.
                await synchronizeUnsavedState();if(!valid())return;
                const state=await applicationState();if(!valid())return;
                if(hasUnsavedChanges()||state.busy){confirm();return;}
                await synchronizeUnsavedState();if(!valid())return;
                if(hasUnsavedChanges()){confirm();return;}
                await exitApplication();
            }catch(error){if(valid()){confirm();if((error as {code?:string}).code!=='exit_pending')toast((error as Error).message,true);}}
        };
        for(const subscription of [
            onTaskProgress(task=>{if(!disposed){dispatch({type:'progress',task});if(task.task_history_warning)toast(task.task_history_warning,true);}}),
            onCloseRequested(()=>{if(!disposed)void requestClose();}),
        ])void subscription.then(unlisten=>{if(disposed)unlisten();else cleanups.push(unlisten);}).catch(error=>{if(!disposed)toast(error.message,true);});
        refresh(true);
        const unsubscribe=subscribeUnsavedChanges(()=>{setDirty(hasUnsavedChanges());setDirtyNames(unsavedNames());});
        void synchronizeUnsavedState().catch(error=>{if(!disposed)toast(error.message,true);});
        return()=>{disposed=true;refreshId.current++;attempt.current++;for(const cleanup of cleanups)cleanup();unsubscribe();};
    },[dispatch,toast]);
    const running=panel.tasks.filter(isActiveTask);
    const exportSummary=activeExportSummary(running);
    const otherRunning=running.filter(task=>!task.export_progress).length;
    const ended=panel.outputs.length>0||panel.tasks.some(task=>task.status==='failed');
    const visible=panel.tasks.length>0||panel.outputs.length>0;
    const cancel=async(task:DesktopTask)=>{try{await taskCancel(task.task_id);toast('已请求取消，正在等待安全检查点');}catch(error){toast((error as Error).message,true);}};
    const retry=async(task:DesktopTask)=>{
        try{
            if(task.kind==='export')await exportFile(task.request as ExportRequest);
            else if(task.kind==='backup_create')await backupCreate();
            else if(task.kind==='library_export')await libraryExport();
            else{navigate(task.kind.startsWith('package')?'import':task.kind.startsWith('content')?'content':'settings');dispatch({type:'collapse'});toast('请重新选择文件并预览；执行时会创建新任务');}
        }catch(error){toast((error as Error).message,true);}
    };
    const exit=async(cancelTasks:boolean,discard=false)=>{
        const token=++attempt.current;setWaiting(true);
        try{
            if(discard)await discardUnsavedChanges();
            else if(!await saveUnsavedChanges()){if(token===attempt.current)setWaiting(false);return;}
            if(token!==attempt.current)return;
            await synchronizeUnsavedState();if(token!==attempt.current)return;
            if(cancelTasks){for(const task of running.filter(task=>task.can_cancel)){if(token!==attempt.current)return;try{await taskCancel(task.task_id);}catch{/* saving phase is allowed to finish */}}}
            while(token===attempt.current&&(await applicationState()).busy)await new Promise(resolve=>setTimeout(resolve,400));
            if(token!==attempt.current)return;
            await synchronizeUnsavedState();if(token!==attempt.current)return;
            if(hasUnsavedChanges()){setDirty(true);setWaiting(false);return;}
            await exitApplication();
        }catch(error){if(token===attempt.current){toast((error as Error).message,true);setWaiting(false);}}
    };
    const cancelExit=()=>{attempt.current++;setWaiting(false);setClosing(false);};
    return <>
        {visible&&<button className="btn desktop-task-toggle" onClick={()=>dispatch({type:'toggle'})}>后台任务{exportSummary?` · ${exportSummary}${otherRunning?` · 另 ${otherRunning} 项进行中`:''}`:running.length?` · ${running.length} 进行中`:''}</button>}
        {visible&&panel.opened&&<section className="panel desktop-task-panel" aria-label="后台任务">
            <div className="list-heading"><h3>后台任务</h3><div className="desktop-task-panel-actions">{ended&&<button className="text-link" onClick={()=>dispatch({type:'clear-ended'})}>清空已结束</button>}<button className="btn" onClick={()=>dispatch({type:'collapse'})}>收起</button></div></div>
            {panel.tasks.map(task=>{
                const name=taskTitle(task);const active=isActiveTask(task);
                const stage=taskStageLabel(task);const counts=exportCountLabel(task);const work=task.export_progress;
                return <article className="desktop-task" key={task.task_id} data-task-id={task.task_id}>
                    <div className="desktop-task-heading"><b>{name}</b><span className={task.status==='failed'?'desktop-task-status failed':'desktop-task-status'}>{task.status==='queued'?'排队中':task.status==='running'?'运行中':'失败'}</span>{!active&&<button className="desktop-task-dismiss" aria-label={`关闭失败任务：${name}`} onClick={()=>dispatch({type:'dismiss-task',id:task.task_id})}>×</button>}</div>
                    {counts&&<div className="desktop-task-counts"><span>{counts}</span>{active&&work&&work.completed_files<work.total_files&&<span>正在处理第 {work.current_file} 份</span>}</div>}
                    {work?.filename&&<p className="desktop-task-filename" title={work.filename}>{work.filename}</p>}
                    {active?<><div className="desktop-task-stage"><span>{stage}</span><small>{task.progress}%</small></div><progress aria-label={`${name}进度`} value={task.progress} max={100}/></>:<p className="desktop-task-error">{task.error?.message||task.stage||'任务未能完成，请重新执行。'}</p>}
                    <div className="desktop-task-actions">{active&&task.can_cancel&&<button className="btn" onClick={()=>void cancel(task)}>取消任务</button>}{!active&&<button className="btn" onClick={()=>void retry(task)}>{['export','backup_create','library_export'].includes(task.kind)?'重新执行':'重新预览'}</button>}</div>
                </article>;
            })}
            {panel.outputs.map(output=><article className="desktop-task desktop-task-output" key={output.output_id}>
                <div className="desktop-task-output-name"><b title={output.saved_path}>{output.filename}</b><button className="desktop-task-dismiss" aria-label={`移除成果：${output.filename}`} onClick={()=>dispatch({type:'dismiss-output',id:output.output_id})}>×</button></div>
                <button className="btn" onClick={()=>void openExport(output.output_id).catch(error=>toast(error.message,true))}>打开成果</button>
            </article>)}
        </section>}
        {closing&&<Modal title="退出前确认" onClose={cancelExit}>
            <p>{dirty?`以下内容有未保存的修改：${dirtyNames||'当前页面'}。`:'后台任务尚在执行。'}{running.some(task=>!task.can_cancel)?' 正在完成保存，不能中断。':''}</p>
            {waiting&&<p role="status">{dirty?'正在保存并等待任务结束…':'正在等待任务结束…'}</p>}
            <div className="modal-actions">
                <button className="btn" data-autofocus onClick={cancelExit}>取消退出</button>
                {dirty&&<button className="btn danger" disabled={waiting} onClick={()=>void exit(false,true)}>放弃修改并退出</button>}
                {!dirty&&running.some(task=>task.can_cancel)&&<button className="btn" disabled={waiting} onClick={()=>void exit(true)}>取消任务并退出</button>}
                <button className="btn primary" disabled={waiting} onClick={()=>void exit(false)}>{dirty?'保存并退出':'等待完成后退出'}</button>
            </div>
        </Modal>}
    </>;
}
