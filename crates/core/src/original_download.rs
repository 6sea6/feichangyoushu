use crate::{CoreError, Workspace, archive, originals::{self,OriginalMetadata}, strict_json};
use rusqlite::OptionalExtension;
use serde_json::{Value,json};
use std::path::Path;

impl Workspace {
    pub fn original_download(&self,course_id:&str,original_id:&str,target:&Path)->Result<Value,CoreError> {
        if !target.is_absolute() || target.extension().and_then(|extension|extension.to_str()).is_none_or(|extension|!extension.eq_ignore_ascii_case("pdf")) {
            return Err(CoreError::InvalidInput("原稿目标必须为绝对PDF文件路径".into()));
        }
        let parent=target.parent().ok_or(CoreError::InvalidWorkspace)?;
        let _guard=archive::guard_directories(parent).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        let parent=parent.canonicalize()?;
        let root=self.config().root().canonicalize()?;
        if parent.starts_with(root.join("assets")) || parent.starts_with(root.join("originals")) || parent.starts_with(root.join(".course-imports")) {
            return Err(CoreError::InvalidInput("不能将下载写入受管素材或恢复暂存目录".into()));
        }
        let connection=self.connection()?;
        let payload:Option<String>=connection.query_row("SELECT payload FROM datasets WHERE id=?",[course_id],|row|row.get(0)).optional()?;
        let payload=payload.ok_or_else(||CoreError::InvalidInput("原稿所属课程不存在".into()))?;
        let dataset=strict_json::parse(payload.as_bytes(),payload.len())?;
        let record=dataset["originals"].as_array().and_then(|records|records.iter().find(|record|record["id"]==original_id)).ok_or_else(||CoreError::InvalidInput("原稿不存在".into()))?;
        let metadata:OriginalMetadata=serde_json::from_value(record.clone())?;
        let mut temporary=tempfile::NamedTempFile::new_in(&parent)?;
        originals::write_verified_original(self.config().root(),&metadata,2*1024*1024*1024,temporary.as_file_mut()).map_err(|error|CoreError::InvalidInput(error.to_string()))?;
        temporary.as_file().sync_all()?;
        temporary.persist(target).map_err(|error|CoreError::Io(error.error))?;
        Ok(json!({"filename":target.file_name().and_then(|name|name.to_str()).unwrap_or(""),"bytes":metadata.size,"sha256":metadata.sha256}))
    }
}
