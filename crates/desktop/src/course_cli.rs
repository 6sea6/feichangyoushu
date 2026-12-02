use crate::{course_files::NativeCourseValidator, export_service::ExportService};
use math_bank_core::{
    CoreError, Workspace, WorkspaceConfig,
    archive::AbsoluteFile,
    course_import::CourseImports,
    course_package::ValidatedCoursePackage,
    export_input::{ExportFormat, ExportRequest, ExportSource},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::Manager;
fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(message.to_string())
}
fn absolute(value: &str) -> Result<PathBuf, CoreError> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(invalid("CLI文件和目录须显式使用绝对路径"));
    }
    Ok(path)
}
struct Arguments {
    command: String,
    package: Option<PathBuf>,
    values: HashMap<String, Vec<String>>,
    flags: Vec<String>,
}
impl Arguments {
    fn parse(arguments: &[String]) -> Result<Self, CoreError> {
        let command = arguments
            .get(1)
            .filter(|value| ["build", "validate", "import", "preview", "export-library", "migrate"].contains(&value.as_str()))
            .ok_or_else(|| invalid("用法：course build/validate/import/preview/export-library/migrate；路径须为绝对路径"))?
            .clone();
        let mut values = HashMap::new();
        let mut flags = vec![];
        let mut package = None;
        let mut index = 2;
        while index < arguments.len() {
            let item = &arguments[index];
            if [
                "--check-layout",
                "--print-diagnostics",
                "--preview-only",
                "--teacher",
                "--answer-placeholder",
                "--overwrite",
                "--require-figure-complexity",
                "--require-panel-grid",
            ]
            .contains(&item.as_str())
            {
                flags.push(item.clone());
                index += 1;
                continue;
            }
            if [
                "--manifest",
                "--assets",
                "--output",
                "--revision",
                "--data-dir",
                "--report",
                "--formats",
                "--use-incoming",
                "--require-layout-review",
            ]
            .contains(&item.as_str())
            {
                let multiple = ["--formats", "--use-incoming"].contains(&item.as_str());
                let key = item.clone();
                index += 1;
                let mut list = vec![];
                while index < arguments.len() && !arguments[index].starts_with("--") {
                    list.push(arguments[index].clone());
                    index += 1;
                    if !multiple {
                        break;
                    }
                }
                if list.is_empty() && key != "--use-incoming" {
                    return Err(invalid(format!("{key}缺少参数")));
                }
                if values.insert(key, list).is_some() {
                    return Err(invalid("CLI参数重复"));
                }
            } else if item.starts_with('-') || package.is_some() {
                return Err(invalid(format!("不支持的CLI参数：{item}")));
            } else {
                package = Some(absolute(item)?);
                index += 1;
            }
        }
        let allowed = match command.as_str() {
            "build" => vec![
                "--manifest",
                "--assets",
                "--output",
                "--revision",
                "--require-layout-review",
                "--report",
            ],
            "validate" => vec!["--report"],
            "import" => vec!["--data-dir", "--use-incoming", "--report"],
            "migrate" => vec!["--data-dir", "--report"],
            "export-library"=>vec!["--data-dir","--output","--report"],
            _ => vec!["--output", "--formats", "--report"],
        };
        if values.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err(invalid("该子命令不支持提供的参数"));
        }
        let allowed_flags = if command == "build" {
            vec![
                "--overwrite",
                "--require-figure-complexity",
                "--require-panel-grid",
            ]
        } else if command == "import" {
            vec!["--preview-only"]
        } else if command == "export-library" {
            vec!["--overwrite"]
        } else if command == "preview" {
            vec!["--teacher", "--answer-placeholder", "--overwrite", "--check-layout", "--print-diagnostics"]
        } else {
            vec![]
        };
        if flags
            .iter()
            .any(|key| !allowed_flags.contains(&key.as_str()))
        {
            return Err(invalid("该子命令不支持提供的开关"));
        }
        if !["build","export-library"].contains(&command.as_str()) && package.is_none() || ["build","export-library"].contains(&command.as_str()) && package.is_some() {
            return Err(invalid("请按子命令提供课程包或--manifest"));
        }
        Ok(Self {
            command,
            package,
            values,
            flags,
        })
    }
    fn path(&self, name: &str) -> Result<PathBuf, CoreError> {
        absolute(
            self.values
                .get(name)
                .and_then(|values| values.first())
                .ok_or_else(|| invalid(format!("缺少{name}")))?,
        )
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }
    fn report(&self, result: &Value) -> Result<(), CoreError> {
        let bytes = serde_json::to_vec_pretty(result)?;
        std::io::stdout().write_all(&bytes)?;
        std::io::stdout().write_all(b"\n")?;
        if let Some(path) = self
            .values
            .get("--report")
            .and_then(|values| values.first())
        {
            let path = absolute(path)?;
            let parent = path.parent().ok_or(CoreError::InvalidWorkspace)?;
            let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
            temporary.write_all(&bytes)?;
            temporary.as_file().sync_all()?;
            temporary
                .persist(path)
                .map_err(|error| CoreError::Io(error.error))?;
        }
        Ok(())
    }
}
struct Encoder;
impl math_bank_core::course_builder::CourseAssetEncoder for Encoder {
    fn pack(&self, bytes: &[u8]) -> Result<(Vec<u8>, String), CoreError> {
        math_bank_render::prepare_course_asset(bytes)
            .map(|(bytes, extension)| (bytes, extension.into()))
            .map_err(invalid)
    }
}
fn import(
    workspace: &Workspace,
    package: &Path,
    cache: &Path,
    validator: &NativeCourseValidator,
    use_incoming: &[String],
    preview_only:bool,
) -> Result<Value, CoreError> {
    let imports = CourseImports::new(cache)?;
    let mut input = AbsoluteFile::open(package).map_err(invalid)?;
    let preview = imports.preview(workspace, &mut input, validator, || false)?;
    if preview_only {
        let mut report=preview;
        for change in report["changes"].as_array_mut().unwrap(){change.as_object_mut().unwrap().remove("incoming");}
        return Ok(report);
    }
    let token = preview["preview_id"]
        .as_str()
        .ok_or_else(|| invalid("课程预览没有确认标识"))?;
    let mut result=imports.apply(workspace, token, use_incoming, || false)?;
    result["digest"]=preview["digest"].clone();
    Ok(result)
}

pub(crate) fn run(
    arguments: &[String],
    resources: &Path,
    context: tauri::Context<tauri::Wry>,
) -> Result<(), Box<dyn std::error::Error>> {
    if arguments.len()==1||arguments.iter().any(|argument|["--help","-h"].contains(&argument.as_str())){
        println!("course build --manifest <absolute.json> --assets <absolute-approvals.json> --output <absolute.zip> [--revision 1] [--require-figure-complexity] [--require-panel-grid] [--require-layout-review <absolute-layout-report.json>] [--overwrite]\ncourse validate <absolute.zip>\ncourse import <absolute.zip> --data-dir <absolute-directory> [--use-incoming <source-keys>...] [--preview-only]\ncourse preview <absolute.zip> --output <absolute-directory> [--formats html docx pdf] [--teacher] [--answer-placeholder] [--check-layout] [--print-diagnostics] [--overwrite]\ncourse export-library --data-dir <absolute-directory> --output <absolute.zip> [--overwrite]\ncourse migrate <absolute-v3.zip> --data-dir <absolute-directory> (backs up and establishes the new baseline)\nAll commands accept --report <absolute.json>. PDF preview requires a Windows desktop user session.");return Ok(());
    }
    let args = Arguments::parse(arguments)?;
    let media = Arc::new(NativeCourseValidator::new(&resources.join("pdfium"))?);
    let validator = media.as_ref();
    match args.command.as_str() {
        "validate" => {
            let staging = tempfile::tempdir()?;
            let mut input = AbsoluteFile::open(args.package.as_ref().unwrap())?;
            let package =
                ValidatedCoursePackage::open(&mut input, staging.path(), validator, || false)?;
            let document = package.manifest();
            args.report(&json!({"valid":true,"course":document["course"],"questions":document["questions"].as_array().unwrap().len(),"assets":document["assets"].as_array().unwrap().len(),"originals":document["originals"].as_array().unwrap().len(),"digest":package.digest()}))?;
        }
        "build" => {
            let manifest = args.path("--manifest")?;
            let approvals = args
                .values
                .get("--assets")
                .and_then(|values| values.first())
                .map(|value| absolute(value))
                .transpose()?;
            let output = args.path("--output")?;
            let revision = args
                .values
                .get("--revision")
                .and_then(|values| values.first())
                .map(|value| value.parse::<i64>())
                .transpose()?
                .unwrap_or(1);
            let review=args.values.get("--require-layout-review").and_then(|v|v.first()).map(|v|absolute(v)).transpose()?;
            let rules=math_bank_render::classroom::layout_rules_revision();
            let result = math_bank_core::course_builder::build(
                &math_bank_core::course_builder::BuildOptions {
                    manifest: &manifest,
                    approvals: approvals.as_deref(),
                    output: &output,
                    revision,
                    require_complexity: args.has("--require-figure-complexity"),
                    require_panel_grid: args.has("--require-panel-grid"),
                    replace: args.has("--overwrite"),
                    layout_review: review.as_deref(),
                    layout_rules_revision: &rules,
                },
                &Encoder,
                validator,
            )?;
            args.report(&result)?;
        }
        "import" => {
            let workspace = Workspace::open(WorkspaceConfig::new(args.path("--data-dir")?)?)?.with_backup_validator(media.clone());
            let staging = tempfile::tempdir()?;
            let selected = args
                .values
                .get("--use-incoming")
                .cloned()
                .unwrap_or_default();
            let result = import(
                &workspace,
                args.package.as_ref().unwrap(),
                staging.path(),
                validator,
                &selected,
                args.has("--preview-only"),
            )?;
            args.report(&result)?;
        }
        "export-library"=>{
            let workspace=Workspace::open(WorkspaceConfig::new(args.path("--data-dir")?)?)?.with_backup_validator(media.clone());
            let output=args.path("--output")?;
            if output.exists()&&!args.has("--overwrite"){return Err(invalid("目标已存在，请使用--overwrite").into());}
            let temporary=tempfile::tempdir()?;let service=ExportService::new(resources,temporary.path(),temporary.path())?;
            args.report(&service.export_library(&workspace,&output,validator,||false)?)?;
        }
        "migrate"=>{
            let workspace=Workspace::open(WorkspaceConfig::new(args.path("--data-dir")?)?)?.with_backup_validator(media.clone());
            let staging=tempfile::tempdir()?;let imports=CourseImports::new(staging.path())?;
            let mut input=AbsoluteFile::open(args.package.as_ref().unwrap())?;
            let preview=imports.preview(&workspace,&mut input,validator,||false)?;
            if preview["counts"]["new"]!=0{return Err(invalid("迁移包含无法对应的题目，已停止；未更新题库").into());}
            let result=imports.migrate(&workspace,preview["preview_id"].as_str().unwrap(),||false)?;
            args.report(&result)?;
        }
        "preview" => {
            let output = args.path("--output")?;
            std::fs::create_dir_all(&output)?;
            let temporary = tempfile::Builder::new()
                .prefix("maker-preview-")
                .tempdir_in(&output)?;
            let workspace = Arc::new(Workspace::open(WorkspaceConfig::new(
                temporary.path().join("workspace"),
            )?)?.with_backup_validator(media.clone()));
            let cache = temporary.path().join("cache");
            std::fs::create_dir(&cache)?;
            let imported = import(
                &workspace,
                args.package.as_ref().unwrap(),
                &cache,
                validator,
                &[],
                false,
            )?;
            let ids = imported["question_ids"]
                .as_array()
                .ok_or_else(|| invalid("课程导入没有题目列表"))?
                .iter()
                .map(|id| id.as_i64().ok_or_else(|| invalid("课程导入题目身份无效")))
                .collect::<Result<Vec<_>, _>>()?;
            let mut formats = vec![];
            for value in args
                .values
                .get("--formats")
                .cloned()
                .unwrap_or_else(|| vec!["html".into(), "docx".into(), "pdf".into()])
            {
                let format = match value.as_str() {
                    "html" => ExportFormat::Html,
                    "docx" => ExportFormat::Docx,
                    "pdf" | "native_pdf" => ExportFormat::Pdf,
                    _ => return Err(invalid("预览格式须为 html、docx 或 pdf").into()),
                };
                if !formats.contains(&format) {
                    formats.push(format);
                }
            }
            if args.has("--check-layout") && !formats.contains(&ExportFormat::Html){return Err(invalid("--check-layout 需要 html 预览格式").into());}
            let service = Arc::new(ExportService::new(
                resources,
                &cache,
                &temporary.path().join("webview"),
            )?);
            let completed=Arc::new(std::sync::atomic::AtomicBool::new(false));let completion=completed.clone();
            let exit_code=tauri::Builder::default().register_uri_scheme_protocol("math-print",|context,request|crate::export_service::print_response(context.app_handle(),context.webview_label(),&request))
                .setup(move|app|{
                    app.manage(service.clone());let handle=app.handle().clone();
                    std::thread::spawn(move||{
                        let result=(||->Result<Value,CoreError>{
                            let mut reports=serde_json::Map::new();let mut layout_passed=true;
                            for format in formats{
                                let request=ExportRequest{source:ExportSource::Catalog{question_ids:ids.clone()},format:format.clone(),teacher:args.has("--teacher"),title:None,settings:Some(json!({"answer_placeholder":args.has("--answer-placeholder")}))};
                                let input=workspace.export_input(&request)?;let target=output.join(&input.filename);
                                let report=if format==ExportFormat::Html&&args.has("--check-layout") {
                                    let report=service.export_for_layout_review(&handle,workspace.config(),&input,&target,args.has("--overwrite"),&output)?;
                                    let path=output.join("layout-report.json");let mut checked:Value=serde_json::from_slice(&std::fs::read(&path)?)?;
                                    checked["manifest_digest"]=imported["digest"].clone();layout_passed=checked["passed"]==true;
                                    std::fs::write(&path,serde_json::to_vec_pretty(&checked)?)?;report
                                } else {
                                    let target=if input.download_files().len()>1{output.as_path()}else{target.as_path()};
                                    let diagnostics=(format!=ExportFormat::Html && args.has("--print-diagnostics"))
                                        .then(||output.join("print-diagnostics").join(format.extension()));
                                    service.export_downloads_with_diagnostics(&handle,workspace.config(),&input,target,args.has("--overwrite"),None,diagnostics.as_deref())?
                                };
                                reports.insert(format.extension().into(),report);
                            }
                            Ok(json!({"questions":ids.len(),"exports":reports,"layout_passed":layout_passed,"source_revision":env!("MATH_BANK_BUILD_REVISION")}))
                        })();
                        let success=result.as_ref().is_ok_and(|v|v["layout_passed"]==true);
                        let report=result.unwrap_or_else(|error|json!({"error":{"code":error.code(),"message":error.to_string()}}));
                        let written=(||->Result<(),CoreError>{let bytes=serde_json::to_vec_pretty(&report)?;let mut file=std::fs::File::create(output.join("preview-result.json"))?;file.write_all(&bytes)?;file.sync_all()?;args.report(&report)})();
                        drop(workspace);drop(temporary);completion.store(success&&written.is_ok(),std::sync::atomic::Ordering::SeqCst);handle.exit(if success&&written.is_ok(){0}else{1});
                    });Ok(())
                }).build(context)?.run_return(|_,event|{
                    // Closing the last hidden inspector must not exit before the
                    // maker has written its report and chosen an explicit status.
                    if let tauri::RunEvent::ExitRequested{code:None,api,..}=event{api.prevent_exit();}
                });
            if exit_code!=0 || !completed.load(std::sync::atomic::Ordering::SeqCst){return Err(invalid("预览检查未通过，请查看输出目录中的 preview-result.json 和布局报告").into());}
        }
        _ => unreachable!(),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn maker_cli_rejects_implicit_paths_and_unknown_switches() {
        let parse = |args: &[&str]| {
            super::Arguments::parse(
                &args
                    .iter()
                    .map(|value| value.to_string())
                    .collect::<Vec<_>>(),
            )
        };
        assert!(
            parse(&[
                "course",
                "import",
                "relative.zip",
                "--data-dir",
                r"E:\isolated"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "course",
                "validate",
                r"E:\synthetic.zip",
                "--data-dir",
                r"E:\isolated"
            ])
            .is_err()
        );
        assert!(
            parse(&[
                "course",
                "preview",
                r"E:\synthetic.zip",
                "--output",
                r"E:\independent",
                "--formats",
                "html",
                "docx",
                "pdf"
            ])
            .is_ok()
        );
        let with_marker=parse(&["course","preview",r"E:\synthetic.zip","--output",r"E:\independent","--answer-placeholder"]).unwrap();
        assert!(with_marker.has("--answer-placeholder"));
        assert!(parse(&["course","validate",r"E:\synthetic.zip","--answer-placeholder"]).is_err());
    }
}
