use crate::{CommandError, require_main};
use math_bank_core::{CoreError, Workspace};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::Emitter;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

async fn admission(slots: Arc<Semaphore>, cancel: &Notify) -> Result<OwnedSemaphorePermit, CoreError> {
    let mut waiting = std::pin::pin!(slots.acquire_owned());
    let mut stopped = std::pin::pin!(cancel.notified());
    std::future::poll_fn(|cx| {
        if stopped.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(Err(CoreError::Cancelled));
        }
        waiting.as_mut().poll(cx).map_err(|_| CoreError::LockUnavailable)
    }).await
}

struct Running {
    wake: Arc<Notify>,
    cancel: Arc<AtomicBool>,
    critical: Arc<AtomicBool>,
    record: Value,
    persisted: std::time::Instant,
}
#[derive(Default)]
struct State {
    tasks: HashMap<String, Running>,
}
pub(crate) struct Tasks {
    workspace: Arc<Workspace>,
    app: tauri::AppHandle,
    state: Mutex<State>,
    slots: Arc<Semaphore>,
}
pub(crate) struct Task {
    pub id: String,
    cancel: Arc<AtomicBool>,
    critical: Arc<AtomicBool>,
    manager: Arc<Tasks>,
    export:Mutex<Option<crate::export_progress::ExportProgress>>,
    last_work:Mutex<Option<(String,u8,std::time::Instant)>>,
}
pub(crate) trait TaskOutput {
    fn history_warning(&mut self, message:String);
}
impl TaskOutput for Value {
    fn history_warning(&mut self,message:String){
        if let Some(obj)=self.as_object_mut(){obj.insert("task_history_warning".into(),message.into());}
    }
}
impl TaskOutput for Option<Value> {
    fn history_warning(&mut self,message:String){
        if let Some(value)=self {value.history_warning(message);}
    }
}
fn begin_save(cancel:&AtomicBool,critical:&AtomicBool)->Result<(),CoreError>{
    if cancel.load(Ordering::SeqCst){return Err(CoreError::Cancelled);}
    critical.store(true,Ordering::SeqCst);
    Ok(())
}
fn checkpoint_due(previous:&Value,stage:&str,elapsed:Duration)->bool{
    previous["status"]!="running" || previous["stage"]!=stage || elapsed>=Duration::from_secs(2)
}
fn finish_history<T:TaskOutput>(result:&mut Result<T,CoreError>,history:Result<(),CoreError>){
    if let (Ok(value),Err(error))=(result,history){value.history_warning(format!("任务历史未写入：{error}"));}
}
impl Task {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) && !self.critical.load(Ordering::SeqCst)
    }
    pub fn checkpoint(&self) -> Result<(), CoreError> {
        if self.cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn stage(&self, stage: &str, progress: u8) {
        self.work(stage,progress,None);
    }
    pub fn work(&self,stage:&str,progress:u8,items:Option<(usize,usize)>){
        let (progress,detail)=self.export.lock().ok().and_then(|mut state|state.as_mut().map(|p|p.stage(progress,items))).map_or((progress,None),|(p,d)|(p,Some(d)));
        if detail.is_some()&&let Ok(mut last)=self.last_work.lock(){
            let finished=items.is_some_and(|(done,total)|total>0&&done>=total);
            if !finished&&last.as_ref().is_some_and(|(name,p,time)|name==stage&&*p==progress&&time.elapsed()<Duration::from_millis(200)){return;}
            *last=Some((stage.into(),progress,std::time::Instant::now()));
        }
        let _=self.manager.update_detail(&self.id,"running",stage,progress,!self.critical.load(Ordering::SeqCst),None,detail);
    }
    pub fn export_file(&self,index:usize,total:usize,format:&str,filename:&str){
        self.critical.store(false,Ordering::SeqCst);
        if let Ok(mut state)=self.export.lock(){state.get_or_insert_with(||crate::export_progress::ExportProgress::new(total,format)).begin(index,filename);}
        self.stage("准备导出",1);
    }
    pub fn export_saved(&self){
        let detail=self.export.lock().ok().and_then(|mut state|state.as_mut().map(|p|p.saved()));
        if let Some((progress,detail))=detail{let _=self.manager.update_detail(&self.id,"running","文件已保存",progress,false,None,Some(detail));}
    }
    pub fn saving(&self)->Result<(),CoreError> {
        {
            let _state=self.manager.state.lock().map_err(|_|CoreError::LockUnavailable)?;
            begin_save(&self.cancel,&self.critical)?;
        }
        self.stage("正在完成保存",if self.export.lock().is_ok_and(|p|p.is_some()){97}else{95});
        Ok(())
    }
}
struct Permit {
    manager: Arc<Tasks>,
    id: String,
    finished: bool,
}
impl Drop for Permit {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.manager.update(
                &self.id,
                "failed",
                "任务异常结束，请重新执行",
                0,
                false,
                Some(json!({"code":"task_failed","message":"后台任务意外结束"})),
            );
        }
        if let Ok(mut state) = self.manager.state.lock() {
            state.tasks.remove(&self.id);
        }
    }
}

impl Tasks {
    pub fn new(workspace: Arc<Workspace>, app: tauri::AppHandle) -> Result<Self, CoreError> {
        workspace.tasks_recover()?;
        Ok(Self {
            workspace,
            app,
            state: Mutex::default(),
            slots: Arc::new(Semaphore::new(2)),
        })
    }
    fn emit(&self, record: &Value) {
        let _ = self.app.emit("task-progress", record);
    }
    fn update(
        &self,
        id: &str,
        status: &str,
        stage: &str,
        progress: u8,
        can_cancel: bool,
        error: Option<Value>,
    ) -> Result<(),CoreError> {
        self.update_detail(id,status,stage,progress,can_cancel,error,None)
    }
    fn update_detail(&self,id:&str,status:&str,stage:&str,progress:u8,can_cancel:bool,error:Option<Value>,detail:Option<Value>)->Result<(),CoreError>{
        if status=="running" {
            let event={
                let mut state=self.state.lock().map_err(|_|CoreError::LockUnavailable)?;
                let task=state.tasks.get_mut(id).ok_or(CoreError::NotFound(0))?;
                if checkpoint_due(&task.record,stage,task.persisted.elapsed()){None}else{
                    task.record["progress"]=progress.into();
                    task.record["can_cancel"]=can_cancel.into();
                    if let Some(d)=detail.clone(){task.record["export_progress"]=d;}
                    Some(task.record.clone())
                }
            };
            if let Some(record)=event{self.emit(&record);return Ok(());}
        }
        let mut updated =
            self.workspace
                .task_update_with_export_progress(id, status, stage, progress, can_cancel, error.clone(),detail.clone());
        if matches!(updated, Err(CoreError::NotFound(_))) {
            let seed = self
                .state
                .lock()
                .ok()
                .and_then(|state| state.tasks.get(id).map(|task| task.record.clone()));
            if let Some(seed) = seed {
                if self.workspace.task_rebind(&seed).is_ok() {
                    updated = self
                        .workspace
                        .task_update_with_export_progress(id, status, stage, progress, can_cancel, error,detail);
                }
            }
        }
        if let Ok(record) = updated {
            if let Ok(mut state) = self.state.lock() {
                if let Some(task) = state.tasks.get_mut(id) {
                    task.persisted=std::time::Instant::now();
                    task.record = record.clone();
                }
            }
            self.emit(&record);
            Ok(())
        }else{
            let failure=updated.unwrap_err();
            let mut event=self.state.lock().ok().and_then(|s|s.tasks.get(id).map(|t|t.record.clone())).unwrap_or_else(||json!({"task_id":id}));
            event["status"]=status.into();
            event["stage"]=stage.into();
            event["progress"]=progress.into();
            event["can_cancel"]=can_cancel.into();
            event["task_history_warning"]=format!("任务历史未写入：{failure}").into();
            self.emit(&event);
            Err(failure)
        }
    }
    pub fn active(&self) -> bool {
        self.state.lock().is_ok_and(|state| !state.tasks.is_empty())
    }
    pub fn after_restore(&self) -> Result<(), CoreError> {
        let records = self
            .state
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .tasks
            .values()
            .filter(|task| matches!(task.record["status"].as_str(), Some("queued" | "running")))
            .map(|task| task.record.clone())
            .collect::<Vec<_>>();
        let ids = records
            .iter()
            .filter_map(|record| record["task_id"].as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        self.workspace.tasks_recover_except(&ids)?;
        for record in records {
            self.workspace.task_rebind(&record)?;
            let updated = self.workspace.task_update(
                record["task_id"].as_str().unwrap(),
                record["status"].as_str().unwrap(),
                record["stage"].as_str().unwrap_or("处理中"),
                record["progress"].as_u64().unwrap_or(0) as u8,
                record["can_cancel"] == true,
                None,
            )?;
            self.emit(&updated);
        }
        Ok(())
    }
    pub fn cancel(&self, id: &str) -> Result<(), CoreError> {
        let state = self.state.lock().map_err(|_| CoreError::LockUnavailable)?;
        let task = state.tasks.get(id).ok_or(CoreError::NotFound(0))?;
        if task.critical.load(Ordering::SeqCst) {
            return Err(CoreError::InvalidInput(
                "正在完成保存，完成后才能退出".into(),
            ));
        }
        task.cancel.store(true, Ordering::SeqCst);
        task.wake.notify_one();
        Ok(())
    }
    pub async fn run<T: TaskOutput + Send + 'static>(
        self: &Arc<Self>,
        kind: &'static str,
        request: Value,
        operation: impl FnOnce(Task) -> Result<T, CoreError> + Send + 'static,
    ) -> Result<T, CommandError> {
        let manager = self.clone();
        // Keep the lifecycle alive if the command caller disconnects.
        tauri::async_runtime::spawn(async move {
            let workspace = manager.workspace.clone();
            let record = tauri::async_runtime::spawn_blocking(move || workspace.task_create(kind, request))
                .await.map_err(|_| CoreError::LockUnavailable)??;
            let id = record["task_id"].as_str().expect("UUID task identity").to_owned();
            let cancel = Arc::new(AtomicBool::new(false));
            let critical = Arc::new(AtomicBool::new(false));
            let wake = Arc::new(Notify::new());
            manager.state.lock().map_err(|_| CoreError::LockUnavailable)?.tasks.insert(id.clone(), Running {
                wake: wake.clone(), persisted: std::time::Instant::now(), cancel: cancel.clone(),
                critical: critical.clone(), record: record.clone(),
            });
            let permit = Permit { manager: manager.clone(), id: id.clone(), finished: false };
            manager.emit(&record);
            let slot = admission(manager.slots.clone(), &wake).await;
            tauri::async_runtime::spawn_blocking(move || {
                let mut permit = permit;
                if matches!(slot, Err(CoreError::Cancelled)) || cancel.load(Ordering::SeqCst) {
                    let _ = manager.update(&id,"cancelled","已取消",0,false,None);
                    permit.finished = true;
                    return Err(CoreError::Cancelled);
                }
                let _slot = slot?;
                let _ = manager.update(&id, "running", "处理中", 1, true, None);
                let mut result = operation(Task {
                    id: id.clone(), cancel, critical, manager: manager.clone(),
                    export: Mutex::new(None), last_work: Mutex::new(None),
                });
                let history=match &result{Ok(_)=>manager.update(&id,"succeeded","已完成",100,false,None),Err(CoreError::Cancelled)=>manager.update(&id,"cancelled","已取消",0,false,None),Err(error)=>manager.update(&id,"failed","执行失败，可重新执行",0,false,Some(json!({"code":error.code(),"message":error.to_string(),"details":error.details()})))};
                finish_history(&mut result,history);
                permit.finished = true;
                result
            }).await.map_err(|_|CoreError::InvalidInput("后台任务意外结束".into()))?
        }).await.map_err(|error|CommandError{code:"task_failed".into(),message:error.to_string(),details:None})?.map_err(Into::into)
    }
}
#[tauri::command]
pub(crate) async fn tasks_list(
    window: tauri::WebviewWindow,
    workspace: tauri::State<'_, Arc<Workspace>>,
) -> Result<Vec<Value>, CommandError> {
    require_main(&window)?;
    crate::query(workspace.inner().clone(), Workspace::active_tasks_list).await
}
#[tauri::command]
pub(crate) fn task_cancel(
    window: tauri::WebviewWindow,
    tasks: tauri::State<'_, Arc<Tasks>>,
    id: String,
) -> Result<(), CommandError> {
    require_main(&window)?;
    tasks.cancel(&id).map_err(Into::into)
}

#[test]
fn queued_cancel_and_unwind_release() {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let slots = Arc::new(Semaphore::new(2));
            let stop = Arc::new(Notify::new());
            let mut jobs = (0..4)
                .map(|i| {
                    let slots = slots.clone();
                    let stop = stop.clone();
                    tokio::spawn(async move {
                        let own = Notify::new();
                        let permit = admission(slots, if i == 2 { &stop } else { &own }).await?;
                        assert_ne!(i, 2, "cancelled operation entered");
                        Ok::<_, CoreError>(permit)
                    })
                })
                .collect::<Vec<_>>()
                .into_iter();
            let first = jobs.next().unwrap().await.unwrap().unwrap();
            let second = jobs.next().unwrap().await.unwrap().unwrap();
            let cancelled = jobs.next().unwrap();
            let last = jobs.next().unwrap();
            assert!(!cancelled.is_finished() && !last.is_finished());
            stop.notify_one();
            assert!(matches!(
                cancelled.await.unwrap(),
                Err(CoreError::Cancelled)
            ));
            assert!(!last.is_finished());
            assert!(
                tokio::task::spawn_blocking(move || {
                    let _permit = first;
                    panic!("unwind");
                })
                .await
                .is_err()
            );
            drop(last.await.unwrap().unwrap());
            drop(second);
            assert_eq!(slots.available_permits(), 2);
        });
}

#[test]
fn progress_and_terminal_boundaries(){
    let record=json!({"status":"running","stage":"render"});
    for i in 0..2000 {assert!(!checkpoint_due(&record,"render",Duration::from_millis(i)));}
    assert!(checkpoint_due(&record,"save",Duration::ZERO));
    assert!(checkpoint_due(&record,"render",Duration::from_secs(2)));
    let critical=AtomicBool::new(false);
    assert!(matches!(begin_save(&AtomicBool::new(true),&critical),Err(CoreError::Cancelled)));
    assert!(!critical.load(Ordering::SeqCst));
    let mut result=Ok(json!({"saved_path":"saved.docx"}));
    let root=tempfile::tempdir().unwrap();
    let ws=Workspace::open(math_bank_core::WorkspaceConfig::new(root.path().join("workspace")).unwrap()).unwrap();
    let history=ws.task_update("missing","succeeded","done",100,false,None).map(|_|());
    finish_history(&mut result,history);
    let report=result.unwrap();
    assert_eq!(report["saved_path"],"saved.docx");
    assert!(report["task_history_warning"].is_string());
}
