//! Persistent desktop task records. No operation is replayed after interruption.
use crate::{CoreError, Workspace};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
fn invalid(message: &str) -> CoreError {
    CoreError::InvalidInput(message.into())
}
fn now() -> Result<String, CoreError> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| invalid("任务时间无效"))
}
impl Workspace {
    pub fn task_create(&self, kind: &str, request: Value) -> Result<Value, CoreError> {
        if ![
            "export",
            "library_export",
            "package_preview",
            "package_apply",
            "backup_create",
            "restore_preview",
            "restore_apply",
            "content_preview",
            "content_apply",
        ]
        .contains(&kind)
        {
            return Err(invalid("任务类型无效"));
        }
        let connection = self.connection()?;
        let mut record = json!({"type":"desktop_task","task_id":uuid::Uuid::new_v4().simple().to_string(),"kind":kind,"request":request,"status":"queued","stage":"排队中","progress":0,"can_cancel":true,"created_at":now()?,"updated_at":now()?});
        connection.execute(
            "INSERT INTO jobs(payload) VALUES (?)",
            [serde_json::to_string(&record)?],
        )?;
        record["id"] = connection.last_insert_rowid().into();
        Ok(record)
    }
    pub fn task_update(
        &self,
        task_id: &str,
        status: &str,
        stage: &str,
        progress: u8,
        can_cancel: bool,
        error: Option<Value>,
    ) -> Result<Value, CoreError> {
        self.task_update_with_export_progress(task_id,status,stage,progress,can_cancel,error,None)
    }
    pub fn task_update_with_export_progress(&self,task_id:&str,status:&str,stage:&str,progress:u8,can_cancel:bool,error:Option<Value>,export_progress:Option<Value>)->Result<Value,CoreError>{
        if stage.chars().count() > 200
            || progress > 100
            || !["queued", "running", "succeeded", "failed", "cancelled"].contains(&status)
        {
            return Err(invalid("任务状态或进度无效"));
        }
        let mut connection = self.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let row:Option<(i64,String)>=tx.query_row("SELECT id,payload FROM jobs WHERE json_extract(payload,'$.type')='desktop_task' AND json_extract(payload,'$.task_id')=?",[task_id],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
        let (id, payload) = row.ok_or(CoreError::NotFound(0))?;
        let mut record: Value = serde_json::from_str(&payload)?;
        if record["type"] != "desktop_task" {
            return Err(invalid("不是本程序的桌面任务"));
        }
        let old = record["status"].as_str().unwrap_or("");
        let allowed = old == status
            || old == "queued" && ["running", "failed", "cancelled"].contains(&status)
            || old == "running" && ["succeeded", "failed", "cancelled"].contains(&status);
        if !allowed {
            return Err(invalid("不能重用已结束任务，重试须创建新任务"));
        }
        record["status"] = status.into();
        record["stage"] = stage.into();
        record["progress"] = progress.into();
        record["can_cancel"] = (can_cancel && ["queued", "running"].contains(&status)).into();
        record["updated_at"] = now()?.into();
        if let Some(detail)=export_progress{record["export_progress"]=detail;}
        if let Some(error) = error {
            record["error"] = error;
        }
        tx.execute(
            "UPDATE jobs SET payload=? WHERE id=?",
            params![serde_json::to_string(&record)?, id],
        )?;
        tx.commit()?;
        record["id"] = id.into();
        Ok(record)
    }
    /// Restore changes the database and can reuse SQLite row IDs. Rebind only
    /// this process's UUID task; never overwrite a restored historical record.
    pub fn task_rebind(&self, record: &Value) -> Result<(), CoreError> {
        let task_id = record["task_id"]
            .as_str()
            .ok_or_else(|| invalid("任务身份无效"))?;
        uuid::Uuid::parse_str(task_id).map_err(|_| invalid("任务身份无效"))?;
        if record["type"] != "desktop_task" {
            return Err(invalid("任务类型无效"));
        }
        let mut connection = self.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists:i64=tx.query_row("SELECT count(*) FROM jobs WHERE json_extract(payload,'$.type')='desktop_task' AND json_extract(payload,'$.task_id')=?",[task_id],|row|row.get(0))?;
        if exists == 0 {
            let mut record = record.clone();
            record
                .as_object_mut()
                .ok_or_else(|| invalid("任务记录无效"))?
                .remove("id");
            if record["status"]!="queued"{record["status"] = "running".into();}
            tx.execute(
                "INSERT INTO jobs(payload) VALUES (?)",
                [serde_json::to_string(&record)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn tasks_list(&self) -> Result<Vec<Value>, CoreError> {
        self.task_records(false)
    }
    /// The live desktop panel must not replay history or lose older active work.
    pub fn active_tasks_list(&self) -> Result<Vec<Value>, CoreError> {
        self.task_records(true)
    }
    fn task_records(&self, active_only:bool) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        let sql=if active_only{
            "SELECT id,payload FROM jobs WHERE json_extract(payload,'$.type')='desktop_task' AND json_extract(payload,'$.status') IN ('queued','running') ORDER BY id DESC"
        }else{
            "SELECT id,payload FROM jobs WHERE json_extract(payload,'$.type')='desktop_task' ORDER BY id DESC LIMIT 100"
        };
        let mut query=connection.prepare(sql)?;
        let mut rows = query.query([])?;
        let mut tasks = vec![];
        while let Some(row) = rows.next()? {
            let mut task: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
            task["id"] = row.get::<_, i64>(0)?.into();
            tasks.push(task);
        }
        Ok(tasks)
    }
    pub fn tasks_recover(&self) -> Result<usize, CoreError> {
        self.tasks_recover_except(&[])
    }
    pub fn tasks_recover_except(&self,active:&[String])->Result<usize,CoreError>{
        let mut connection = self.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let unfinished = {
            let mut query=tx.prepare("SELECT id,payload FROM jobs WHERE json_extract(payload,'$.type')='desktop_task' AND json_extract(payload,'$.status') IN ('queued','running')")?;
            query
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut changed=0;
        for (id, payload) in &unfinished {
            let mut task: Value = serde_json::from_str(payload)?;
            if task["task_id"].as_str().is_some_and(|id|active.iter().any(|active|active==id)){continue;}
            task["status"] = "failed".into();
            task["stage"] = "程序上次中断，请重新执行".into();
            task["can_cancel"] = false.into();
            task["updated_at"] = now()?.into();
            task["error"] = json!({"code":"interrupted","message":"上次未完成的任务已停止；没有自动重放写入操作"});
            changed+=1;
            tx.execute(
                "UPDATE jobs SET payload=? WHERE id=?",
                params![serde_json::to_string(&task)?, id],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn export_counts_persist_across_stage_updates_failures_and_reload(){
        let dir=tempfile::tempdir().unwrap();let config=crate::WorkspaceConfig::new(dir.path().join("isolated")).unwrap();
        let workspace=crate::Workspace::open(config.clone()).unwrap();let task=workspace.task_create("export",serde_json::json!({"format":"pdf"})).unwrap();let id=task["task_id"].as_str().unwrap();
        let detail=serde_json::json!({"format":"pdf","completed_files":1,"total_files":3,"current_file":2,"filename":"二.pdf","items_done":4,"items_total":8});
        workspace.task_update_with_export_progress(id,"running","分页",50,true,None,Some(detail.clone())).unwrap();
        workspace.task_update(id,"running","写入",60,false,None).unwrap();
        drop(workspace);let workspace=crate::Workspace::open(config).unwrap();assert_eq!(workspace.active_tasks_list().unwrap()[0]["export_progress"],detail);
        let failed=workspace.task_update(id,"failed","后续文件失败",60,false,None).unwrap();assert_eq!(failed["export_progress"]["completed_files"],1);
        let retry=workspace.task_create("export",serde_json::json!({"format":"pdf"})).unwrap();assert!(retry.get("export_progress").is_none());
    }
    #[test]
    fn desktop_task_entrypoints_are_registered_and_complete(){
        // Derive the task types from their callers so new desktop operations
        // cannot silently be omitted from task_create's validation.
        let directory=tempfile::tempdir().unwrap();
        let workspace=crate::Workspace::open(crate::WorkspaceConfig::new(directory.path().join("isolated")).unwrap()).unwrap();
        let source=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/src");
        let calls=regex::Regex::new(r#"\.run\(\s*"([^"]+)""#).unwrap();
        let mut kinds=std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(source).unwrap(){
            let path=entry.unwrap().path();
            if path.extension().is_some_and(|extension|extension=="rs"){
                for call in calls.captures_iter(&std::fs::read_to_string(path).unwrap()){
                    kinds.insert(call[1].to_owned());
                }
            }
        }
        assert!(kinds.contains("library_export"),"Whole-library export must be covered");
        for kind in &kinds {
            let task=workspace.task_create(kind,serde_json::json!({})).unwrap_or_else(|error|panic!("Desktop task {kind} rejected: {error}"));
            let id=task["task_id"].as_str().unwrap();
            let running=workspace.task_update(id,"running","处理测试任务",10,true,None).unwrap();
            assert_eq!(running["kind"],kind.as_str());
            assert!(workspace.active_tasks_list().unwrap().iter().any(|record|record["task_id"]==id));
            let complete=workspace.task_update(id,"succeeded","完成",100,false,None).unwrap();
            assert_eq!(complete["kind"],kind.as_str());
            assert_eq!(complete["can_cancel"],false);
            assert!(workspace.active_tasks_list().unwrap().is_empty());
        }
        assert_eq!(workspace.tasks_list().unwrap().len(),kinds.len());
        assert!(workspace.task_create("unknown_task",serde_json::json!({})).is_err());
    }
    #[test]
    fn active_list_excludes_history_without_losing_old_or_numerous_active_tasks(){
        let directory=tempfile::tempdir().unwrap();
        let workspace=crate::Workspace::open(crate::WorkspaceConfig::new(directory.path().join("isolated")).unwrap()).unwrap();
        let oldest=workspace.task_create("export",serde_json::json!({"format":"pdf"})).unwrap();
        workspace.task_update(oldest["task_id"].as_str().unwrap(),"running","正在生成",20,true,None).unwrap();
        for n in 0..105 {
            let task=workspace.task_create("backup_create",serde_json::json!({})).unwrap();let id=task["task_id"].as_str().unwrap();
            workspace.task_update(id,"running","处理中",1,true,None).unwrap();
            workspace.task_update(id,if n==0{"failed"}else if n==1{"cancelled"}else{"succeeded"},"历史任务",100,false,None).unwrap();
        }
        for _ in 0..101 {workspace.task_create("export",serde_json::json!({"format":"docx"})).unwrap();}
        let before:i64=workspace.connection().unwrap().query_row("SELECT COUNT(*) FROM jobs",[],|row|row.get(0)).unwrap();
        let active=workspace.active_tasks_list().unwrap();
        assert_eq!(active.len(),102);
        assert!(active.iter().any(|task|task["task_id"]==oldest["task_id"]));
        assert!(active.iter().all(|task|matches!(task["status"].as_str(),Some("queued"|"running"))));
        assert_eq!(workspace.tasks_list().unwrap().len(),100);
        let after:i64=workspace.connection().unwrap().query_row("SELECT COUNT(*) FROM jobs",[],|row|row.get(0)).unwrap();assert_eq!(before,after);
    }
    #[test]
    fn uuid_rebind_survives_reused_sqlite_ids_without_overwriting_history(){
        let root=tempfile::tempdir().unwrap();let a=crate::Workspace::open(crate::WorkspaceConfig::new(root.path().join("restored")).unwrap()).unwrap();let b=crate::Workspace::open(crate::WorkspaceConfig::new(root.path().join("old")).unwrap()).unwrap();let historical=a.task_create("backup_create",serde_json::json!({"keep":"history"})).unwrap();let active=b.task_create("restore_apply",serde_json::json!({"keep":"active"})).unwrap();assert_eq!(historical["id"],active["id"]);assert_ne!(historical["task_id"],active["task_id"]);a.task_rebind(&active).unwrap();let id=active["task_id"].as_str().unwrap();a.task_update(id,"running","恢复已切换",95,false,None).unwrap();assert_eq!(a.tasks_recover_except(&[id.to_owned()]).unwrap(),1);let records=a.tasks_list().unwrap();assert_eq!(records.len(),2);assert_eq!(records[0]["status"],"running");assert_eq!(records[0]["request"],active["request"]);assert_eq!(records[1]["request"],historical["request"]);assert_eq!(records[1]["status"],"failed");a.task_update(id,"succeeded","完成",100,false,None).unwrap();
    }
    #[test]
    fn task_status_persists_and_recovery_never_reuses_or_replays_completed_work() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = crate::Workspace::open(
            crate::WorkspaceConfig::new(directory.path().join("isolated")).unwrap(),
        )
        .unwrap();
        let first = workspace
            .task_create("export", serde_json::json!({"format":"pdf"}))
            .unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let second = workspace
            .task_create("backup_create", serde_json::json!({}))
            .unwrap()["task_id"]
            .as_str()
            .unwrap()
            .to_owned();
        workspace
            .task_update(&first, "running", "生成中", 20, true, None)
            .unwrap();
        workspace
            .task_update(&first, "succeeded", "已保存", 100, false, None)
            .unwrap();
        assert!(
            workspace
                .task_update(&first, "running", "不能重放", 0, true, None)
                .is_err()
        );
        assert_eq!(workspace.tasks_recover().unwrap(), 1);
        let tasks = workspace.tasks_list().unwrap();
        assert_eq!(tasks[0]["task_id"], second);
        assert_eq!(tasks[0]["status"], "failed");
        assert_eq!(tasks[1]["status"], "succeeded");
        assert!(
            workspace
                .task_create("arbitrary_sql", serde_json::json!({}))
                .is_err()
        );
    }
}
