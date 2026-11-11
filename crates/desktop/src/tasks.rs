use crate::{CommandError, require_main};
use math_bank_core::{CoreError, Workspace};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tauri::Emitter;
struct Running {
    cancel: Arc<AtomicBool>,
    critical: Arc<AtomicBool>,
    record: Value,
}
#[derive(Default)]
struct State {
    active: usize,
    tasks: HashMap<String, Running>,
}
pub(crate) struct Tasks {
    workspace: Arc<Workspace>,
    app: tauri::AppHandle,
    state: Mutex<State>,
    changed: Condvar,
}
pub(crate) struct Task {
    pub id: String,
    cancel: Arc<AtomicBool>,
    critical: Arc<AtomicBool>,
    manager: Arc<Tasks>,
    export:Mutex<Option<crate::export_progress::ExportProgress>>,
    last_work:Mutex<Option<(String,u8,std::time::Instant)>>,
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
        self.manager.update_detail(&self.id,"running",stage,progress,!self.critical.load(Ordering::SeqCst),None,detail);
    }
    pub fn export_file(&self,index:usize,total:usize,format:&str,filename:&str){
        self.critical.store(false,Ordering::SeqCst);
        if let Ok(mut state)=self.export.lock(){state.get_or_insert_with(||crate::export_progress::ExportProgress::new(total,format)).begin(index,filename);}
        self.stage("准备导出",1);
    }
    pub fn export_saved(&self){
        let detail=self.export.lock().ok().and_then(|mut state|state.as_mut().map(|p|p.saved()));
        if let Some((progress,detail))=detail{self.manager.update_detail(&self.id,"running","文件已保存",progress,false,None,Some(detail));}
    }
    pub fn saving(&self) {
        self.critical.store(true, Ordering::SeqCst);
        self.stage("正在完成保存",if self.export.lock().is_ok_and(|p|p.is_some()){97}else{95});
    }
}
impl Tasks {
    pub fn new(workspace: Arc<Workspace>, app: tauri::AppHandle) -> Result<Self, CoreError> {
        workspace.tasks_recover()?;
        Ok(Self {
            workspace,
            app,
            state: Mutex::default(),
            changed: Condvar::new(),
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
    ) {
        self.update_detail(id,status,stage,progress,can_cancel,error,None);
    }
    fn update_detail(&self,id:&str,status:&str,stage:&str,progress:u8,can_cancel:bool,error:Option<Value>,detail:Option<Value>){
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
                    task.record = record.clone();
                }
            }
            self.emit(&record);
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
        self.changed.notify_all();
        Ok(())
    }
    pub async fn run<T: Send + 'static>(
        self: &Arc<Self>,
        kind: &'static str,
        request: Value,
        operation: impl FnOnce(Task) -> Result<T, CoreError> + Send + 'static,
    ) -> Result<T, CommandError> {
        let manager = self.clone();
        tauri::async_runtime::spawn_blocking(move||{
            let record=manager.workspace.task_create(kind,request)?;let id=record["task_id"].as_str().expect("UUID task identity").to_owned();let cancel=Arc::new(AtomicBool::new(false));let critical=Arc::new(AtomicBool::new(false));
            let mut state=manager.state.lock().map_err(|_|CoreError::LockUnavailable)?;state.tasks.insert(id.clone(),Running{cancel:cancel.clone(),critical:critical.clone(),record:record.clone()});manager.emit(&record);
            while state.active>=2&&!cancel.load(Ordering::SeqCst){state=manager.changed.wait_timeout(state,Duration::from_millis(250)).map_err(|_|CoreError::LockUnavailable)?.0;}
            if cancel.load(Ordering::SeqCst){state.tasks.remove(&id);drop(state);manager.update(&id,"cancelled","已取消",0,false,None);return Err(CoreError::Cancelled);}
            state.active+=1;drop(state);
            struct Permit{manager:Arc<Tasks>,id:String,finished:bool}impl Drop for Permit{fn drop(&mut self){if !self.finished{self.manager.update(&self.id,"failed","任务异常结束，请重新执行",0,false,Some(json!({"code":"task_failed","message":"后台任务意外结束"})));}if let Ok(mut state)=self.manager.state.lock(){state.active=state.active.saturating_sub(1);state.tasks.remove(&self.id);self.manager.changed.notify_all();}}}
            let mut permit=Permit{manager:manager.clone(),id:id.clone(),finished:false};manager.update(&id,"running","处理中",1,true,None);let result=operation(Task{id:id.clone(),cancel,critical,manager:manager.clone(),export:Mutex::new(None),last_work:Mutex::new(None)});
            match &result{Ok(_)=>manager.update(&id,"succeeded","已完成",100,false,None),Err(CoreError::Cancelled)=>manager.update(&id,"cancelled","已取消",0,false,None),Err(error)=>manager.update(&id,"failed","执行失败，可重新执行",0,false,Some(json!({"code":error.code(),"message":error.to_string(),"details":error.details()})))}permit.finished=true;result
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
