use math_bank_core::CoreError;
use std::path::PathBuf;
use windows::Win32::{
    Foundation::HWND,
    System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
    UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH},
};
use windows_core::{Interface, PCWSTR, w};

pub(crate) enum FileDialog {
    CourseOpen,
    CourseSave(String),
    ContentOpen,
    RetrievalOpen,
    BackupOpen,
    TemplateSave(String),
    OriginalSave(String),
    BackupSave(String),
    ExportSave(String,math_bank_core::export_input::ExportFormat),
    ExportFolder,
}
pub(crate) async fn choose(owner:usize,kind:FileDialog)->Result<Option<PathBuf>,crate::CommandError>{tauri::async_runtime::spawn_blocking(move||select(owner,kind)).await.map_err(|error|crate::CommandError{code:"task_failed".into(),message:error.to_string(),details:None})?.map_err(Into::into)}
pub(crate) fn open_word(owner:usize,path:&std::path::Path)->Result<(),CoreError>{
    use std::os::windows::ffi::OsStrExt;unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().map_err(failure)?;}let _apartment=Apartment;let filename:Vec<u16>=path.as_os_str().encode_wide().chain([0]).collect();let result=unsafe{windows::Win32::UI::Shell::ShellExecuteW(Some(HWND(owner as *mut _)),w!("open"),PCWSTR(filename.as_ptr()),None,None,windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL)};if result.0 as isize<=32{return Err(CoreError::InvalidInput("未能打开Word文件，请使用已安装的Word/WPS从保存位置打开".into()));}Ok(())
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {unsafe {CoUninitialize();}}
}

fn failure(error: impl std::fmt::Display)->CoreError {
    CoreError::InvalidInput(format!("文件对话框失败：{error}"))
}

pub(crate) fn select(owner:usize,kind:FileDialog)->Result<Option<PathBuf>,CoreError> {
    unsafe {CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().map_err(failure)?;}
    let _apartment=Apartment;
    let folder=matches!(&kind,FileDialog::ExportFolder);
    let dialog:IFileDialog=unsafe {
        match kind {
            FileDialog::CourseOpen | FileDialog::ContentOpen | FileDialog::RetrievalOpen | FileDialog::BackupOpen | FileDialog::ExportFolder => CoCreateInstance::<_,IFileOpenDialog>(&FileOpenDialog,None,CLSCTX_INPROC_SERVER).map_err(failure)?.cast().map_err(failure)?,
            _ => CoCreateInstance::<_,IFileSaveDialog>(&FileSaveDialog,None,CLSCTX_INPROC_SERVER).map_err(failure)?.cast().map_err(failure)?,
        }
    };
    let (title,label,pattern,extension,suggested,open)=match kind {
        FileDialog::ExportFolder => (w!("选择分别保存文件的文件夹"),w!("文件夹"),w!("*"),w!(""),None,true),
        FileDialog::CourseOpen => (w!("选择离线课程 ZIP 数据包"),w!("课程 ZIP 数据包"),w!("*.zip"),w!("zip"),None,true),
        FileDialog::CourseSave(name) => (w!("导出全部题库"),w!("题库 ZIP 数据包"),w!("*.zip"),w!("zip"),Some(name),false),
        FileDialog::RetrievalOpen => (w!("选择离线检索描述与AI解析草稿"),w!("检索描述 JSON"),w!("*.json"),w!("json"),None,true),
        FileDialog::ContentOpen => (w!("选择题目填写结果"),w!("填写结果 JSON"),w!("*.json"),w!("json"),None,true),
        FileDialog::BackupOpen => (w!("选择工作区备份"),w!("题库备份 ZIP"),w!("*.zip"),w!("zip"),None,true),
        FileDialog::TemplateSave(name) => (w!("导出题目填写模板"),w!("填写模板 JSON"),w!("*.json"),w!("json"),Some(name),false),
        FileDialog::OriginalSave(name) => (w!("保存原始 PDF"),w!("PDF 原稿"),w!("*.pdf"),w!("pdf"),Some(name),false),
        FileDialog::BackupSave(name) => (w!("保存工作区备份"),w!("题库备份 ZIP"),w!("*.zip"),w!("zip"),Some(name),false),
        FileDialog::ExportSave(name,math_bank_core::export_input::ExportFormat::Html) => (w!("保存离线课堂 HTML"),w!("课堂 HTML"),w!("*.html"),w!("html"),Some(name),false),
        FileDialog::ExportSave(name,math_bank_core::export_input::ExportFormat::Docx) => (w!("保存可编辑 Word 文件"),w!("Word 文档"),w!("*.docx"),w!("docx"),Some(name),false),
        FileDialog::ExportSave(name,math_bank_core::export_input::ExportFormat::Pdf) => (w!("保存 PDF 试卷"),w!("PDF 文档"),w!("*.pdf"),w!("pdf"),Some(name),false),
    };
    unsafe {
        dialog.SetTitle(title).map_err(failure)?;
        if !folder {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC{pszName:label,pszSpec:pattern}]).map_err(failure)?;
            dialog.SetDefaultExtension(extension).map_err(failure)?;
        }
        let options=FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_NOCHANGEDIR;
        dialog.SetOptions(if folder {options|windows::Win32::UI::Shell::FOS_PICKFOLDERS} else if open {options|FOS_FILEMUSTEXIST} else {options|FOS_OVERWRITEPROMPT}).map_err(failure)?;
        if let Some(name)=suggested {
            let name:Vec<_>=name.encode_utf16().chain([0]).collect();
            dialog.SetFileName(PCWSTR(name.as_ptr())).map_err(failure)?;
        }
        if let Err(error)=dialog.Show(Some(HWND(owner as *mut _))) {
            if error.code().0==0x800704c7_u32 as i32 {return Ok(None);}
            return Err(failure(error));
        }
        let item=dialog.GetResult().map_err(failure)?;
        let name=item.GetDisplayName(SIGDN_FILESYSPATH).map_err(failure)?;
        let result=name.to_string();
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(PathBuf::from(result.map_err(failure)?)))
    }
}
