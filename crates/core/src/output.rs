use crate::{CoreError,WorkspaceConfig,archive};
use std::{io::Write,path::Path};

pub fn write_atomic(config:&WorkspaceConfig,target:&Path,bytes:&[u8],replace:bool)->Result<u64,CoreError> {
    write_atomic_stream(config,target,replace,|file|{file.write_all(bytes)?;Ok(())}).map(|v|v.0)
}
pub fn write_atomic_stream<T>(config:&WorkspaceConfig,target:&Path,replace:bool,write:impl FnOnce(&mut std::fs::File)->Result<T,CoreError>)->Result<(u64,T),CoreError>{
    let _guard=target_guard(config,target,replace)?;
    let mut temporary=tempfile::NamedTempFile::new_in(target.parent().ok_or(CoreError::InvalidWorkspace)?)?;
    let value=write(temporary.as_file_mut())?;
    let length=temporary.as_file().metadata()?.len();
    temporary.as_file().sync_all()?;
    publish(temporary,target,replace)?;
    Ok((length,value))
}

pub(crate) fn target_guard(config:&WorkspaceConfig,target:&Path,replace:bool)->Result<archive::DirectoryGuard,CoreError> {
    let invalid=|message:&str|CoreError::InvalidInput(message.into());
    if !target.is_absolute() { return Err(invalid("输出必须使用绝对文件路径")); }
    let name=target.file_name().and_then(|name|name.to_str()).ok_or_else(||invalid("输出文件名无效"))?;
    archive::validate_component(name).map_err(|error|invalid(&error.to_string()))?;
    let parent=target.parent().ok_or(CoreError::InvalidWorkspace)?;
    let guard=archive::guard_directories(parent).map_err(|error|invalid(&error.to_string()))?;
    let canonical=parent.canonicalize()?;
    let root=config.root().canonicalize()?;
    if canonical.starts_with(&root) && !canonical.starts_with(root.join("exports")) {
        return Err(invalid("输出不能覆盖工作区的数据库、素材或恢复文件，请选择导出目录或工作区以外的位置"));
    }
    match std::fs::symlink_metadata(target) {
        Ok(metadata) => {
            #[cfg(windows)]
            let reparse={use std::os::windows::fs::MetadataExt;metadata.file_attributes()&0x400!=0};
            #[cfg(not(windows))]
            let reparse=metadata.file_type().is_symlink();
            if reparse || !metadata.is_file() { return Err(invalid("输出目标必须为普通文件")); }
            if !replace { return Err(invalid("输出目标已存在")); }
        },
        Err(error) if error.kind()==std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(error.into()),
    }
    Ok(guard)
}

pub(crate) fn publish(temporary:tempfile::NamedTempFile,target:&Path,replace:bool)->Result<(),CoreError> {
    if replace { temporary.persist(target) } else { temporary.persist_noclobber(target) }
        .map_err(|error|CoreError::Io(error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_output_replaces_only_when_requested_and_preserves_managed_inputs() {
        let directory=tempfile::tempdir().unwrap();
        let config=WorkspaceConfig::new(directory.path().join("工作区")).unwrap();
        let workspace=crate::Workspace::open(config.clone()).unwrap();
        let target=directory.path().join("中文 空格.json");
        assert_eq!(write_atomic(&config,&target,b"one",false).unwrap(),3);
        assert!(write_atomic(&config,&target,b"two",false).is_err());
        assert_eq!(std::fs::read(&target).unwrap(),b"one");
        write_atomic(&config,&target,b"two",true).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(),b"two");
        for target in [config.database_path(),config.assets_path().join("approved.png"),config.originals_path().join("raw.pdf.gz"),config.root().join(".backup-restores/result.zip")] {
            assert!(write_atomic(&config,&target,b"bad",true).is_err());
        }
        assert!(write_atomic(&config,Path::new("relative.json"),b"bad",false).is_err());
        write_atomic(&config,&config.exports_path().join("合法.json"),b"{}",false).unwrap();
        assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],0);
    }
}
