use crate::{
    CoreError, Workspace, archive, backup,
    course_catalog,
    course_merge::{self, ChangeKind},
    course_package::{CourseBinaryValidator, ValidatedCoursePackage},
    course_publication::Publication, projection,
    workspace::{bump_workspace_revision, decode_record},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

struct Preview {
    package: ValidatedCoursePackage,
    incoming: Vec<Value>,
    existing: Vec<Option<Value>>,
    kinds: Vec<ChangeKind>,
    baselines: HashMap<i64, String>,
    dataset_baseline: String,
    expires: Instant,
    workspace: PathBuf,
}

pub struct CourseImports {
    staging_parent: PathBuf,
    previews: Mutex<HashMap<String, Arc<Preview>>>,
    _staging_guard: archive::DirectoryGuard,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn timestamp() -> Result<String, CoreError> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| invalid(error.to_string()))
}

fn dataset(connection: &Connection, course_id: &str) -> Result<Value, CoreError> {
    let payload: Option<String> = connection
        .query_row("SELECT payload FROM datasets WHERE id=?", [course_id], |row| row.get(0))
        .optional()?;
    payload
        .map(|payload| crate::strict_json::parse(payload.as_bytes(), payload.len()).map_err(Into::into))
        .transpose()
        .map(|value| value.unwrap_or(Value::Null))
}

fn questions(connection: &Connection, incoming: &[Value]) -> Result<HashMap<String, Value>, CoreError> {
    // source_key is unique and indexed. A small correction must not deserialize
    // every unrelated question in the library, especially its duplicated HTML.
    let mut query = connection.prepare("SELECT id,payload FROM questions WHERE source_key=?")?;
    let mut result = HashMap::new();
    for question in incoming {
        let source = question["source_key"].as_str().unwrap();
        let row: Option<(i64, String)> = query.query_row([source], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        if let Some((identity, payload)) = row {
            result.insert(source.to_owned(), decode_record(identity, &payload)?);
        }
    }
    Ok(result)
}

fn catalog_questions(connection: &Connection) -> Result<Vec<Value>, CoreError> {
    let mut query = connection.prepare("SELECT payload FROM question_catalog ORDER BY question_id")?;
    query.query_map([], |row| row.get::<_, String>(0))?
        .map(|payload| {
            let payload = payload?;
            crate::strict_json::parse(payload.as_bytes(), payload.len()).map_err(Into::into)
        })
        .collect()
}

impl CourseImports {
    pub fn new(staging_parent: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let staging_parent = staging_parent.into();
        if !staging_parent.is_absolute() || !staging_parent.is_dir() {
            return Err(invalid("课程暂存父目录必须是已存在的绝对目录"));
        }
        let staging_guard = archive::guard_directories(&staging_parent).map_err(|error|invalid(error.to_string()))?;
        Ok(Self { staging_parent, previews: Mutex::new(HashMap::new()), _staging_guard:staging_guard })
    }

    pub fn preview(
        &self,
        workspace: &Workspace,
        input: &mut archive::AbsoluteFile,
        validator: &dyn CourseBinaryValidator,
        is_cancelled: impl FnMut() -> bool,
    ) -> Result<Value, CoreError> {
        self.preview_with_progress(workspace,input,validator,is_cancelled,&mut|_,_|{})
    }

    pub fn preview_with_progress(
        &self,workspace:&Workspace,input:&mut archive::AbsoluteFile,validator:&dyn CourseBinaryValidator,
        mut is_cancelled:impl FnMut()->bool,progress:&mut dyn FnMut(&str,u8),
    )->Result<Value,CoreError>{
        {
            let mut previews = self.previews.lock().map_err(|_| CoreError::LockUnavailable)?;
            previews.retain(|_, preview| preview.expires > Instant::now());
            if previews.len() >= 2 {
                return Err(invalid("已有两个待确认的课程预览，请先确认或取消"));
            }
        }
        let package = ValidatedCoursePackage::open_with_progress(input, &self.staging_parent, validator, &mut is_cancelled,progress)?;
        progress("整理题目与来源身份",70);
        let incoming = package.records(&timestamp()?)?;
        let course_id = package.manifest()["course"]["id"].as_str().unwrap();
        // Desktop progress persists a task using this same Workspace. Call it
        // outside the read transaction so it cannot re-lock our database mutex.
        progress("读取现有题库",75);
        if is_cancelled(){return Err(CoreError::Cancelled);}
        let (old_dataset,old,catalog)={
            let connection = workspace.connection()?;
            let transaction = connection.unchecked_transaction()?;
            let old_dataset = dataset(&transaction, course_id)?;
            course_merge::validate_version((!old_dataset.is_null()).then_some(&old_dataset), package.manifest())?;
            let old = questions(&transaction, &incoming)?;
            let catalog = catalog_questions(&transaction)?;
            transaction.commit()?;
            (old_dataset,old,catalog)
        };
        let mut changes = Vec::new();
        let mut existing = Vec::new();
        let mut kinds = Vec::new();
        let mut baselines = HashMap::new();
        let mut matched = HashSet::new();
        let mut counts = json!({"new":0,"updated":0,"unchanged":0,"conflicts":0});
        for (index,record) in incoming.iter().enumerate() {
            if is_cancelled(){return Err(CoreError::Cancelled);}
            progress(&format!("对比题目 {}/{}",index+1,incoming.len()),76+(index*14/incoming.len().max(1)) as u8);
            let current = old.get(record["source_key"].as_str().unwrap());
            let kind = course_merge::classify(current, record)?;
            let count = match kind {
                ChangeKind::New => "new",
                ChangeKind::Updated => "updated",
                ChangeKind::Unchanged => "unchanged",
                ChangeKind::Conflict => "conflicts",
            };
            counts[count] = (counts[count].as_u64().unwrap() + 1).into();
            let mut change = json!({
                "key":record["source_key"],"id":current.map(|value|value["id"].clone()),
                "number":record["number"],"kind":kind,"fields":current.map(|value|course_merge::different_fields(value,record)).unwrap_or_default(),
                "incoming":record,"path":record["catalog_path"].as_array().unwrap().iter().map(|node|node["title"].clone()).collect::<Vec<_>>()
            });
            if let Some(current) = current {
                let identity = current["id"].as_i64().ok_or_else(|| invalid("已有题目ID无效"))?;
                if !matched.insert(identity) {
                    return Err(invalid("课程身份映射重复命中同一已有题目"));
                }
                baselines.insert(identity, course_merge::baseline(current)?);
                change["local"] = current.clone();
            }
            changes.push(change);
            existing.push(current.cloned());
            kinds.push(kind);
        }
        progress("计算目录变化",92);
        let structure = course_catalog::preview_structure(&catalog, &changes)?;
        let token = uuid::Uuid::new_v4().simple().to_string();
        let mut originals = Vec::new();
        for record in package.manifest()["originals"].as_array().unwrap() {
            let mut summary = record.clone();
            let name = record["file"].as_str().unwrap();
            summary["sha256"] = name[10..name.len()-4].into();
            summary["size"] = package.binary_reader(name)?.metadata()?.len().into();
            originals.push(summary);
        }
        let report = json!({"preview_id":token,"digest":package.digest(),"package":package.manifest()["course"],"counts":counts,"changes":changes,"sources":[],"structure":structure,"originals":originals});
        let preview = Arc::new(Preview {
            dataset_baseline:course_merge::baseline(&old_dataset)?,package,incoming,existing,kinds,baselines,
            expires:Instant::now()+Duration::from_secs(1800), workspace:workspace.config().root().to_path_buf()
        });
        let mut previews = self.previews.lock().map_err(|_| CoreError::LockUnavailable)?;
        previews.retain(|_, preview| preview.expires > Instant::now());
        if previews.len() >= 2 {
            return Err(invalid("已有两个待确认的课程预览，请先确认或取消"));
        }
        previews.insert(token, preview);
        drop(previews);
        progress("导入预览已就绪",98);
        Ok(report)
    }

    fn cached(&self, workspace: &Workspace, token: &str) -> Result<Arc<Preview>, CoreError> {
        let mut previews = self.previews.lock().map_err(|_| CoreError::LockUnavailable)?;
        previews.retain(|_, preview| preview.expires > Instant::now());
        previews.get(token)
            .filter(|preview|preview.workspace == workspace.config().root())
            .cloned()
            .ok_or_else(||CoreError::CourseVersionConflict("预览已过期，请重新选择数据包".into()))
    }

    pub fn cancel(&self, token: &str) -> Result<(), CoreError> {
        self.previews.lock().map_err(|_| CoreError::LockUnavailable)?.remove(token);
        Ok(())
    }

    pub fn clear(&self)->Result<(),CoreError> {
        self.previews.lock().map_err(|_|CoreError::LockUnavailable)?.clear();
        Ok(())
    }

    pub fn preview_asset(&self, workspace: &Workspace, token: &str, name: &str) -> Result<File, CoreError> {
        if !name.starts_with("assets/") {
            return Err(invalid("预览资源只允许题图"));
        }
        self.cached(workspace, token)?.package.binary_reader(name)
    }

    pub fn apply(
        &self,
        workspace: &Workspace,
        token: &str,
        use_incoming: &[String],
        is_cancelled: impl FnMut() -> bool,
    ) -> Result<Value, CoreError> {
        self.apply_inner(workspace,token,use_incoming,false,is_cancelled)
    }
    /// Explicit, backed-up conversion of existing records to canonical pages.
    pub fn migrate(&self,workspace:&Workspace,token:&str,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        let cached=self.cached(workspace,token)?;
        if cached.existing.iter().any(Option::is_none){return Err(invalid("迁移包含无法对应的题目，未更新题库"));}
        let selected=cached.incoming.iter().zip(&cached.kinds).filter(|(_,kind)|**kind==ChangeKind::Conflict).map(|(q,_)|q["source_key"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        self.apply_inner(workspace,token,&selected,true,is_cancelled)
    }
    fn apply_inner(&self,workspace:&Workspace,token:&str,use_incoming:&[String],migration:bool,mut is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        let cached = self.cached(workspace, token)?;
        let allowed: HashSet<_> = cached.incoming.iter().zip(&cached.kinds)
            .filter(|(_,kind)|**kind == ChangeKind::Conflict)
            .map(|(record,_)|record["source_key"].as_str().unwrap()).collect();
        let selected: HashSet<_> = use_incoming.iter().map(String::as_str).collect();
        if !selected.is_subset(&allowed) {
            return Err(invalid("新版选择包含非冲突题目"));
        }
        let course_id = cached.package.manifest()["course"]["id"].as_str().unwrap();
        let verify_baselines = |conn: &Connection| -> Result<Value, CoreError> {
            let old_dataset = dataset(conn, course_id)?;
            if course_merge::baseline(&old_dataset)? != cached.dataset_baseline {
                return Err(CoreError::CourseVersionConflict("课程已变化，请重新预览".into()));
            }
            let current = questions(conn, &cached.incoming)?;
            for (record, existing) in cached.incoming.iter().zip(&cached.existing) {
                let current = current.get(record["source_key"].as_str().unwrap());
                match current {
                    Some(current)
                        if existing.as_ref().is_some_and(|existing| existing["id"] == current["id"])
                            && cached.baselines.get(&current["id"].as_i64().unwrap())
                                == Some(&course_merge::baseline(current)?) => {}
                    None if existing.is_none() => {}
                    _ => {
                        return Err(CoreError::CourseVersionConflict(
                            "预览后题目已变化，请重新预览".into(),
                        ));
                    }
                }
            }
            Ok(old_dataset)
        };
        {
            let connection = workspace.connection()?;
            verify_baselines(&connection)?;
        }
        if is_cancelled() { return Err(CoreError::Cancelled); }
        let backup = backup::create_recovery_snapshot(workspace.config(), "课程导入前-", 2, &mut is_cancelled)?;
        if is_cancelled() { return Err(CoreError::Cancelled); }
        let mut connection = workspace.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old_dataset = verify_baselines(&transaction)?;
        let mut publication = Publication::prepare(workspace.config().root(),&cached.package)?;
        let apply_result = (|| {
            publication.publish()?;
            let now = timestamp()?;
            let mut result = json!({"ok":true,"new":0,"updated":0,"kept_local":0,"question_ids":[],"previous_backup":backup});
            let mut identities = Vec::new();
            for ((incoming,existing),kind) in cached.incoming.iter().zip(&cached.existing).zip(&cached.kinds) {
                if is_cancelled() { return Err(CoreError::Cancelled); }
                let adopted = selected.contains(incoming["source_key"].as_str().unwrap());
                let mut merged = course_merge::merge(existing.as_ref(),incoming,*kind,adopted,&now)?;
                if migration {if let Some(old)=existing {
                    for field in ["reviewed","answer_reviewed","needs_image_review","needs_formula_review"] {
                        if let Some(value)=old.get(field){merged[field]=value.clone();}
                    }
                }}
                merged.as_object_mut().unwrap().remove("id");
                let identity = if let Some(existing) = existing {
                    let identity = existing["id"].as_i64().unwrap();
                    transaction.execute("UPDATE questions SET payload=? WHERE id=?",params![serde_json::to_string(&merged)?,identity])?;
                    if *kind != ChangeKind::Unchanged {
                        let count = if *kind == ChangeKind::Conflict && !adopted {"kept_local"} else {"updated"};
                        result[count] = (result[count].as_u64().unwrap()+1).into();
                    }
                    identity
                } else {
                    transaction.execute("INSERT INTO questions(source_key,payload) VALUES (?,?)", params![merged["source_key"].as_str().unwrap(),serde_json::to_string(&merged)?])?;
                    result["new"] = (result["new"].as_u64().unwrap()+1).into();
                    transaction.last_insert_rowid()
                };
                projection::project_question(&transaction,identity,&merged)?;
                identities.push(identity);
            }
            let mut original_records = old_dataset["originals"].as_array().cloned().unwrap_or_default();
            for item in cached.package.manifest()["originals"].as_array().unwrap() {
                let mut record = item.clone();
                let metadata = &publication.originals[item["file"].as_str().unwrap()];
                record.as_object_mut().unwrap().extend(serde_json::to_value(metadata)?.as_object().unwrap().clone());
                if let Some(position) = original_records.iter().position(|old|old["id"] == record["id"]) {
                    let mut retained = original_records[position].clone();
                    retained.as_object_mut().ok_or_else(||invalid("原稿历史记录无效"))?.extend(record.as_object().unwrap().clone());
                    original_records[position] = retained;
                }
                else { original_records.push(record); }
            }
            let mut dataset = if old_dataset.is_null() {json!({})} else {old_dataset.clone()};
            let dataset_fields = dataset.as_object_mut().ok_or_else(||invalid("课程历史记录无效"))?;
            for field in ["catalog","classroom"] { dataset_fields.remove(field); }
            dataset_fields.extend(cached.package.manifest()["course"].as_object().unwrap().clone());
            dataset["chapters"] = course_merge::merge_catalog(&cached.package.manifest()["chapters"],old_dataset.get("chapters").unwrap_or(&json!([])))?;
            dataset["originals"] = original_records.into();
            dataset["digest"] = cached.package.digest().into();
            transaction.execute("INSERT INTO datasets(id,payload) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",params![course_id,serde_json::to_string(&dataset)?])?;
            bump_workspace_revision(&transaction)?;
            crate::workspace::bump_catalog_revision(&transaction)?;
            transaction.execute("INSERT INTO workspace_meta(key,value) VALUES (?,?)",params![publication.marker(),"committed"])?;
            result["question_ids"] = json!(identities);
            Ok(result)
        })();
        let mut result = match apply_result {
            Ok(result) => {
                if let Err(error) = transaction.commit() {
                    publication.rollback(&connection)?;
                    return Err(error.into());
                }
                result
            },
            Err(error) => { drop(transaction); publication.rollback(&connection)?; return Err(error); }
        };
        if let Err(error) = publication.finish(&connection) {
            result["cleanup_pending"] = true.into();
            result["cleanup_message"] = error.to_string().into();
        }
        drop(connection);
        self.cancel(token)?;
        Ok(result)
    }
}
