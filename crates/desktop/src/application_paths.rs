use serde::Serialize;
use std::{
    fs::{File, OpenOptions},
    path::{Component, Path, PathBuf},
};

pub(crate) const TEST_IDENTIFIER: &str = "cn.feichang.mathbank.test";

#[derive(Clone, Debug, Serialize)]
pub(crate) struct ApplicationPaths {
    pub root: PathBuf,
    pub workspace: PathBuf,
    pub webview: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
    pub recovery: PathBuf,
}

pub(crate) struct DirectoryLocks {
    _handles: Vec<File>,
}

impl ApplicationPaths {
    pub fn resolve() -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(feature = "test-install")]
        {
            Self::from_test_executable(&std::env::current_exe()?)
        }
        #[cfg(not(feature = "test-install"))]
        {
            Self::from_installed_executable(&std::env::current_exe()?)
        }
    }

    #[cfg(any(feature = "test-install", test))]
    fn from_test_executable(executable: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        Self::from_executable_subdir(executable, "test-data")
    }

    #[cfg(any(not(feature = "test-install"), test))]
    fn from_installed_executable(executable: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        Self::from_executable_subdir(executable, "data")
    }

    fn from_executable_subdir(
        executable: &Path,
        subdir: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        if !valid_absolute(executable) {
            return Err("executable path must be absolute without parent traversal".into());
        }
        let directory = executable.parent().ok_or("executable directory missing")?;
        Self::from_root(directory.join(subdir))
    }

    fn from_root(root: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        if !valid_absolute(&root) {
            return Err("application data root must be absolute without parent traversal".into());
        }
        Ok(Self {
            workspace: root.join("workspace"),
            webview: root.join("webview"),
            logs: root.join("logs"),
            cache: root.join("cache"),
            recovery: root.join("recovery"),
            root,
        })
    }

    pub fn initialize(&self) -> Result<DirectoryLocks, Box<dyn std::error::Error>> {
        let mut handles = Vec::new();
        for directory in [
            &self.workspace,
            &self.webview,
            &self.logs,
            &self.cache,
            &self.recovery,
        ] {
            let mut prefix = PathBuf::new();
            for component in directory.components() {
                prefix.push(component);
                if !prefix.is_absolute() {
                    continue;
                }
                match std::fs::symlink_metadata(&prefix) {
                    Ok(metadata) => reject_reparse(&prefix, &metadata)?,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        match std::fs::create_dir(&prefix) {
                            Ok(()) => {}
                            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                            Err(error) => return Err(error.into()),
                        }
                    }
                    Err(error) => return Err(error.into()),
                }
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options
                        .access_mode(0x80)
                        .share_mode(0x1)
                        .custom_flags(0x02000000 | 0x00200000);
                }
                let handle = options.open(&prefix)?;
                let metadata = handle.metadata()?;
                reject_reparse(&prefix, &metadata)?;
                if !metadata.is_dir() {
                    return Err(format!(
                        "application directory is not a directory: {}",
                        prefix.display()
                    )
                    .into());
                }
                handles.push(handle);
            }
        }
        Ok(DirectoryLocks { _handles: handles })
    }
}

fn valid_absolute(path: &Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
}

fn reject_reparse(
    path: &Path,
    metadata: &std::fs::Metadata,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = metadata.file_type().is_symlink();
    if reparse {
        return Err(format!(
            "application data path cannot be a reparse point: {}",
            path.display()
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ApplicationPaths;
    use std::path::Path;

    fn assert_paths_initialized(paths: &ApplicationPaths, expected_root: &Path) {
        assert_eq!(paths.root, expected_root);
        let locks = paths.initialize().unwrap();
        for directory in [
            &paths.workspace,
            &paths.webview,
            &paths.logs,
            &paths.cache,
            &paths.recovery,
        ] {
            assert!(directory.starts_with(&paths.root));
            assert!(directory.is_dir());
        }
        drop(locks);
    }

    #[cfg(windows)]
    fn assert_junction_rejected(paths: &ApplicationPaths, outside: &Path) {
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "New-Item -ItemType Junction -Path '{}' -Target '{}' | Out-Null",
                paths.root.to_string_lossy().replace('\'', "''"),
                outside.to_string_lossy().replace('\'', "''")
            ))
            .status()
            .unwrap();
        assert!(status.success());
        assert!(paths.initialize().is_err());
        assert!(std::fs::read_dir(outside).unwrap().next().is_none());
        std::fs::remove_dir(&paths.root).unwrap();
    }

    #[test]
    fn test_install_paths_are_derived_only_from_executable_directory() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().join("安装 测试");
        std::fs::create_dir(&directory).unwrap();
        let paths = ApplicationPaths::from_test_executable(&directory.join("app.exe")).unwrap();
        assert_paths_initialized(&paths, &directory.join("test-data"));
        assert!(ApplicationPaths::from_test_executable(Path::new("app.exe")).is_err());
        assert!(
            ApplicationPaths::from_test_executable(&temporary.path().join("..\\app.exe")).is_err()
        );
    }

    #[test]
    fn installed_paths_are_derived_only_from_executable_directory() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().join("安装 测试");
        std::fs::create_dir(&directory).unwrap();
        let paths =
            ApplicationPaths::from_installed_executable(&directory.join("feichang-math.exe"))
                .unwrap();
        assert_paths_initialized(&paths, &directory.join("data"));
        assert!(ApplicationPaths::from_installed_executable(Path::new("app.exe")).is_err());
        assert!(
            ApplicationPaths::from_installed_executable(&temporary.path().join("..\\app.exe"))
                .is_err()
        );

        #[cfg(windows)]
        {
            let outside = temporary.path().join("unrelated-installed");
            let installed = temporary.path().join("installed-junction");
            std::fs::create_dir(&outside).unwrap();
            std::fs::create_dir(&installed).unwrap();
            let junction_paths =
                ApplicationPaths::from_installed_executable(&installed.join("feichang-math.exe"))
                    .unwrap();
            assert_junction_rejected(&junction_paths, &outside);
        }
    }

    #[test]
    fn existing_file_cannot_be_used_as_application_directory() {
        let temporary = tempfile::tempdir().unwrap();
        let paths =
            ApplicationPaths::from_test_executable(&temporary.path().join("app.exe")).unwrap();
        std::fs::write(&paths.root, b"not a directory").unwrap();
        assert!(paths.initialize().is_err());
    }

    #[cfg(windows)]
    #[test]
    fn junction_cannot_redirect_test_data_to_another_workspace() {
        let temporary = tempfile::tempdir().unwrap();
        let outside = temporary.path().join("unrelated");
        let installed = temporary.path().join("installed");
        std::fs::create_dir(&outside).unwrap();
        std::fs::create_dir(&installed).unwrap();
        let paths = ApplicationPaths::from_test_executable(&installed.join("app.exe")).unwrap();
        assert_junction_rejected(&paths, &outside);
    }
}
