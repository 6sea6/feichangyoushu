use crate::{CoreError,Workspace,archive::{self,AbsoluteFile},backup_restore::{BackupBinaryValidator,ValidatedBackup}};
use serde_json::{Value,json};
use std::{collections::HashMap,path::{Path,PathBuf},sync::{Arc,Mutex},time::{Duration,Instant}};

struct Preview { backup:ValidatedBackup,workspace:PathBuf,revision:i64,expires:Instant }
pub struct BackupRestores { staging:PathBuf,_guard:archive::DirectoryGuard,previews:Mutex<HashMap<String,Arc<Preview>>> }
impl BackupRestores {
    pub fn new(staging:impl AsRef<Path>)->Result<Self,CoreError>{
        let staging=staging.as_ref().to_owned();
        let guard=archive::guard_directories(&staging).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        Ok(Self{staging,_guard:guard,previews:Mutex::new(HashMap::new())})
    }
    pub fn preview(&self,workspace:&Workspace,input:&mut AbsoluteFile,validator:&dyn BackupBinaryValidator,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        {
            let mut cache=self.previews.lock().map_err(|_|CoreError::LockUnavailable)?;
            cache.retain(|_,preview|preview.expires>Instant::now());
            if cache.len()>=2 {return Err(CoreError::InvalidInput("待确认备份已达上限，请先取消或确认现有预览".into()));}
        }
        let backup=ValidatedBackup::open(input,&self.staging,validator,is_cancelled)?;
        let revision=workspace.workspace_revision()?;
        let (assets,originals)=backup.binary_counts();
        let mut counts=serde_json::to_value(&backup.summary().table_counts)?;
        counts["assets"]=assets.into();counts["originals"]=originals.into();
        let token=uuid::Uuid::new_v4().simple().to_string();
        let result=json!({"preview_id":token,"expires_in":1800,"filename":input.path().file_name().and_then(|name|name.to_str()).unwrap_or(""),"counts":counts,"warnings":backup.summary().warnings});
        let preview=Preview{backup,workspace:workspace.config().root().to_owned(),revision,expires:Instant::now()+Duration::from_secs(1800)};
        let mut cache=self.previews.lock().map_err(|_|CoreError::LockUnavailable)?;
        cache.retain(|_,preview|preview.expires>Instant::now());
        if cache.len()>=2 {return Err(CoreError::InvalidInput("待确认备份已达上限，请先取消或确认现有预览".into()));}
        cache.insert(token,Arc::new(preview));
        Ok(result)
    }
    pub fn apply(&self,workspace:&Workspace,token:&str,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        self.apply_checked(workspace,token,None,is_cancelled)
    }
    pub fn apply_in_session(&self,workspace:&Workspace,token:&str,session:&str,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        self.apply_checked(workspace,token,Some(session),is_cancelled)
    }
    fn apply_checked(&self,workspace:&Workspace,token:&str,session:Option<&str>,is_cancelled:impl FnMut()->bool)->Result<Value,CoreError>{
        let saved={
            let mut cache=self.previews.lock().map_err(|_|CoreError::LockUnavailable)?;
            cache.retain(|_,preview|preview.expires>Instant::now());
            cache.get(token).filter(|preview|preview.workspace==workspace.config().root()).cloned()
                .ok_or_else(||CoreError::CourseVersionConflict("恢复预览已过期，请重新选择备份".into()))?
        };
        let mut result=match session {
            Some(session)=>workspace.backup_restore_in_session(&saved.backup,saved.revision,session,is_cancelled)?,
            None=>workspace.backup_restore_if_revision(&saved.backup,saved.revision,is_cancelled)?,
        };
        if let Err(error)=self.clear(){result["cache_cleanup_message"]=error.to_string().into();}
        Ok(result)
    }
    pub fn cancel(&self,token:&str)->Result<(),CoreError>{self.previews.lock().map_err(|_|CoreError::LockUnavailable)?.remove(token);Ok(())}
    pub fn clear(&self)->Result<(),CoreError>{self.previews.lock().map_err(|_|CoreError::LockUnavailable)?.clear();Ok(())}
}
