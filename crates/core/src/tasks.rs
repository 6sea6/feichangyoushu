//! Persistent desktop task records. No operation is replayed after interruption.
use crate::{CoreError, Workspace};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

const MAX_ERROR_DETAILS_BYTES: usize = 16 * 1024;
const MAX_HISTORICAL_PAYLOAD_BYTES: usize = 32 * 1024;
const MAX_HISTORICAL_JOBS: i64 = 200;

pub(crate) const JOB_INDEX_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS job_index (
    id INTEGER PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,
    kind_type TEXT NOT NULL,
    task_id TEXT NOT NULL,
    status TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS job_index_status ON job_index(kind_type, status, id);
CREATE INDEX IF NOT EXISTS job_index_task ON job_index(kind_type, task_id);
"#;

pub(crate) fn rebuild_job_index(connection: &Connection) -> Result<(), CoreError> {
    let consistent: bool = connection.query_row(
        "SELECT (SELECT COUNT(*) FROM jobs)=(SELECT COUNT(*) FROM job_index)",
        [],
        |row| row.get(0),
    )?;
    if consistent {
        return Ok(());
    }
    connection.execute_batch(
        "DELETE FROM job_index;
         INSERT OR REPLACE INTO job_index(id,kind_type,task_id,status)
         SELECT id,
             CASE WHEN json_valid(payload) THEN COALESCE(json_extract(payload,'$.type'),'') ELSE '' END,
             CASE WHEN json_valid(payload) THEN COALESCE(json_extract(payload,'$.task_id'),'') ELSE '' END,
             CASE WHEN json_valid(payload) THEN COALESCE(json_extract(payload,'$.status'),'') ELSE '' END
         FROM jobs;",
    )?;
    Ok(())
}

fn sync_job_index(connection: &Connection, id: i64, record: &Value) -> Result<(), CoreError> {
    let kind_type = record["type"].as_str().unwrap_or("");
    let task_id = record["task_id"].as_str().unwrap_or("");
    let status = record["status"].as_str().unwrap_or("");
    connection.execute(
        "INSERT INTO job_index(id,kind_type,task_id,status) VALUES (?1,?2,?3,?4)
         ON CONFLICT(id) DO UPDATE SET kind_type=excluded.kind_type,task_id=excluded.task_id,status=excluded.status",
        params![id, kind_type, task_id, status],
    )?;
    Ok(())
}

fn trim_error_details(mut error: Value) -> Value {
    if let Some(object) = error.as_object_mut() {
        if let Some(details) = object.get("details") {
            if let Ok(serialized) = serde_json::to_string(details) {
                if serialized.len() > MAX_ERROR_DETAILS_BYTES {
                    let preview: String = serialized.chars().take(512).collect();
                    object.insert(
                        "details".into(),
                        json!({"truncated":true,"original_bytes":serialized.len(),"preview":preview}),
                    );
                }
            }
        }
    }
    error
}

fn shrink_oversized_task_payload(task: &mut Value) -> bool {
    let mut changed = false;
    if let Some(error) = task.get("error").cloned() {
        let trimmed = trim_error_details(error);
        if trimmed != task["error"] {
            task["error"] = trimmed;
            changed = true;
        }
    }
    if serde_json::to_string(task).is_ok_and(|encoded| encoded.len() > MAX_HISTORICAL_PAYLOAD_BYTES) {
        if let Some(request) = task.get_mut("request").and_then(Value::as_object_mut) {
            if request.get("truncated") != Some(&json!(true)) {
                let original_keys: Vec<String> = request.keys().cloned().collect();
                *request = serde_json::Map::from_iter([
                    ("truncated".into(), json!(true)),
                    ("keys".into(), json!(original_keys)),
                ]);
                changed = true;
            }
        }
    }
    changed
}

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
        let mut connection = self.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut record = json!({"type":"desktop_task","task_id":uuid::Uuid::new_v4().simple().to_string(),"kind":kind,"request":request,"status":"queued","stage":"排队中","progress":0,"can_cancel":true,"created_at":now()?,"updated_at":now()?});
        tx.execute(
            "INSERT INTO jobs(payload) VALUES (?)",
            [serde_json::to_string(&record)?],
        )?;
        let id = tx.last_insert_rowid();
        sync_job_index(&tx, id, &record)?;
        tx.commit()?;
        record["id"] = id.into();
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
        let row:Option<(i64,String)>=tx.query_row("SELECT j.id,j.payload FROM jobs j JOIN job_index i ON i.id=j.id WHERE i.kind_type='desktop_task' AND i.task_id=?",[task_id],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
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
            record["error"] = trim_error_details(error);
        }
        tx.execute(
            "UPDATE jobs SET payload=? WHERE id=?",
            params![serde_json::to_string(&record)?, id],
        )?;
        sync_job_index(&tx, id, &record)?;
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
        let exists:i64=tx.query_row("SELECT count(*) FROM job_index WHERE kind_type='desktop_task' AND task_id=?",[task_id],|row|row.get(0))?;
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
            let id = tx.last_insert_rowid();
            sync_job_index(&tx, id, &record)?;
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
            "SELECT j.id,j.payload FROM jobs j JOIN job_index i ON i.id=j.id WHERE i.kind_type='desktop_task' AND i.status IN ('queued','running') ORDER BY j.id DESC"
        }else{
            "SELECT j.id,j.payload FROM jobs j JOIN job_index i ON i.id=j.id WHERE i.kind_type='desktop_task' ORDER BY j.id DESC LIMIT 100"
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
            let mut query=tx.prepare("SELECT j.id,j.payload FROM jobs j JOIN job_index i ON i.id=j.id WHERE i.kind_type='desktop_task' AND i.status IN ('queued','running')")?;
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
            sync_job_index(&tx, *id, &task)?;
        }
        tx.execute(
            "DELETE FROM jobs WHERE id IN (SELECT id FROM job_index WHERE kind_type='desktop_task' AND status NOT IN ('queued','running') ORDER BY id DESC LIMIT -1 OFFSET ?)",
            [MAX_HISTORICAL_JOBS],
        )?;
        let oversized = {
            let mut query = tx.prepare("SELECT j.id,j.payload FROM jobs j JOIN job_index i ON i.id=j.id WHERE i.kind_type='desktop_task' AND i.status NOT IN ('queued','running') AND length(j.payload)>?")?;
            query
                .query_map([MAX_HISTORICAL_PAYLOAD_BYTES as i64], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (id, payload) in oversized {
            if let Ok(mut task) = serde_json::from_str::<Value>(&payload) {
                if shrink_oversized_task_payload(&mut task) {
                    tx.execute(
                        "UPDATE jobs SET payload=? WHERE id=?",
                        params![serde_json::to_string(&task)?, id],
                    )?;
                }
            }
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
