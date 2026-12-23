//! Separate CLI namespace: never changes course-v3's archive/argument contract.
use math_bank_core::{
    CoreError, ReadOnlySnapshot, Workspace, WorkspaceConfig,
    export_input::{ExportFormat, ExportRequest, ExportSource},
    retrieval,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::Manager;
fn invalid(s: impl ToString) -> CoreError {
    CoreError::InvalidInput(s.to_string())
}
fn absolute(s: &str) -> Result<PathBuf, CoreError> {
    let p = PathBuf::from(s);
    if !p.is_absolute() {
        return Err(invalid("检索CLI要求绝对路径"));
    }
    Ok(p)
}
pub(crate) fn run(
    args: &[String],
    resources: &Path,
    context: tauri::Context<tauri::Wry>,
) -> Result<(), Box<dyn std::error::Error>> {
    let command = args
        .get(1)
        .ok_or_else(|| invalid("retrieval validate/import/export/inspect/review/preview"))?;
    let mut values = BTreeMap::new();
    let mut teacher = false;
    let mut cluster_aware = false;
    let mut exclude_judged = false;
    let mut per_part = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--teacher" => {
                if teacher {
                    return Err(invalid("参数重复").into());
                }
                teacher = true;
                i += 1;
                continue;
            }
            "--cluster-aware" => {
                if cluster_aware {
                    return Err(invalid("参数重复").into());
                }
                cluster_aware = true;
                i += 1;
                continue;
            }
            "--exclude-judged" => {
                if exclude_judged {
                    return Err(invalid("参数重复").into());
                }
                exclude_judged = true;
                i += 1;
                continue;
            }
            "--per-part" => {
                if per_part {
                    return Err(invalid("参数重复").into());
                }
                per_part = true;
                i += 1;
                continue;
            }
            _ => {}
        }
        if !["--sidecar", "--data-dir", "--output", "--ids", "--request", "--top-k", "--answer-layout", "--basket-id"]
            .contains(&args[i].as_str())
            || i + 1 >= args.len()
            || values
                .insert(args[i].clone(), args[i + 1].clone())
                .is_some()
        {
            return Err(invalid("不支持或重复的CLI参数").into());
        }
        i += 2;
    }
    let allowed = match command.as_str() {
        "validate" | "edges-validate" => vec!["--sidecar","--data-dir"],
        "edges-import" => vec!["--sidecar","--data-dir"],
        "edges-export" => vec!["--data-dir","--output"],
        "candidates" => vec!["--data-dir","--output","--ids","--top-k"],
        "preclassify" => vec!["--data-dir","--ids","--output"],
        "audit-graph" => vec!["--data-dir","--output"],
        "import" => vec!["--sidecar", "--data-dir"],
        "export" => vec!["--data-dir", "--ids", "--output"],
        "inspect" | "inspect-snapshot" => vec!["--data-dir", "--ids"],
        "review" => vec!["--data-dir", "--request"],
        "preview" => vec!["--data-dir", "--ids", "--output", "--answer-layout", "--basket-id"],
        _ => return Err(invalid("未知retrieval子命令").into()),
    };
    if values.keys().any(|k| !allowed.contains(&k.as_str()))
        || teacher && command != "preview"
        || (cluster_aware || exclude_judged || per_part) && command != "candidates"
    {
        return Err(invalid("该命令不接受提供的参数").into());
    }
    let path = |key: &str| {
        absolute(
            values
                .get(key)
                .ok_or_else(|| invalid(format!("缺少{key}")))?,
        )
    };
    let sidecar = || -> Result<retrieval::Sidecar, CoreError> {
        let p = path("--sidecar")?;
        let file = math_bank_core::archive::AbsoluteFile::open(&p).map_err(invalid)?;
        let mut b = vec![];
        file.reader()
            .map_err(invalid)?
            .take(16 * 1024 * 1024 + 1)
            .read_to_end(&mut b)?;
        retrieval::parse(&b)
    };
    if command == "validate" {
        let s = sidecar()?;
        let result=if values.contains_key("--data-dir") {
            let reader=ReadOnlySnapshot::open(WorkspaceConfig::new(path("--data-dir")?)?)?;
            reader.retrieval_validate_source(&s)?
        }else{retrieval::validation_summary(&s)};
        println!("{result}");
        return Ok(());
    }
    let ids = || -> Result<Vec<i64>, CoreError> {
        values
            .get("--ids")
            .ok_or_else(|| invalid("缺少--ids"))?
            .split(',')
            .map(|s| s.parse().map_err(invalid))
            .collect()
    };
    if ["candidates","preclassify","audit-graph","edges-validate","edges-export","edges-import"].contains(&command.as_str()) {
        let edge_file=||->Result<retrieval::edges::EdgeFile,CoreError>{
            retrieval::edges::parse(&std::fs::read(path("--sidecar")?)?)
        };
        if command=="edges-import" {
            let s=edge_file()?;let w=Workspace::open(WorkspaceConfig::new(path("--data-dir")?)?)?;
            let preview=w.retrieval_edges_preview(&s)?;
            println!("{}",w.retrieval_edges_apply(&s,preview["token"].as_str().unwrap())?);
        } else if command=="edges-validate" && !values.contains_key("--data-dir") {
            let s=edge_file()?;println!("{}",json!({"valid":true,"entries":s.entries.len(),"source_checked":false}));
        } else {
            let config=WorkspaceConfig::new(path("--data-dir")?)?;
            let reader=ReadOnlySnapshot::open(config.clone())?;
            let out=match command.as_str(){
                "edges-validate"=>{let s=edge_file()?;reader.retrieval_edges_preview(&s)?;json!({"valid":true,"entries":s.entries.len(),"source_checked":true})},
                "edges-export"=>reader.retrieval_edges_export()?,
                "preclassify"=>reader.retrieval_preclassify(&if values.contains_key("--ids"){ids()?}else{vec![]})?,
                "audit-graph"=>reader.retrieval_audit_graph()?,
                _=>{
                    let top_k=values.get("--top-k").map(|s|s.parse::<usize>().map_err(invalid)).transpose()?.unwrap_or(12);
                    reader.retrieval_candidates_v2(
                        &if values.contains_key("--ids"){ids()?}else{vec![]},
                        retrieval::CandidateOptions {
                            top_k,
                            cluster_aware,
                            exclude_judged,
                            per_part,
                        },
                    )?
                },
            };
            if values.contains_key("--output"){
                math_bank_core::output::write_atomic(&config,&path("--output")?,&serde_json::to_vec_pretty(&out)?,false)?;
                println!("{}",json!({"ok":true,"output":path("--output")?}));
            }else{println!("{out}");}
        }return Ok(());
    }
    if command=="inspect-snapshot" {
        let reader=ReadOnlySnapshot::open(WorkspaceConfig::new(path("--data-dir")?)?)?;
        let out=ids()?.into_iter().map(|id|Ok(json!({"retrieval":reader.retrieval_question(id)?,"recommendations":reader.recommendations_list(id,12)?})))
            .collect::<Result<Vec<_>,CoreError>>()?;
        println!("{}",serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    let w = Workspace::open(WorkspaceConfig::new(path("--data-dir")?)?)?;
    let result = match command.as_str() {
        "import" => {
            let s = sidecar()?;
            let p = w.retrieval_preview(&s)?;
            w.retrieval_apply(&s, p["token"].as_str().unwrap())?
        }
        "export" => {
            let v = w.retrieval_export(&ids()?)?;
            let output = path("--output")?;
            math_bank_core::output::write_atomic(
                w.config(),
                &output,
                &serde_json::to_vec_pretty(&v)?,
                false,
            )?;
            json!({"exported":v["entries"].as_array().unwrap().len()})
        }
        "inspect" => {
            let mut out = vec![];
            for id in ids()? {
                out.push(json!({"retrieval":w.retrieval_question(id)?,"recommendations":w.recommendations_list(id,12)?}));
            }
            json!(out)
        }
        "review" => {
            let r: retrieval::Review = serde_json::from_slice(&std::fs::read(path("--request")?)?)?;
            w.solution_review(&r)?
        }
        "preview" => {
            let answer_settings = values.get("--answer-layout").map(|layout| json!({"answer_layout":layout}));
            let output = path("--output")?;
            std::fs::create_dir_all(&output)?;
            let ids = ids()?;
            let source = match values.get("--basket-id") {
                Some(id) => ExportSource::Basket {
                    basket_id: id.parse().map_err(|_| invalid("题篮编号无效"))?,
                    draft: Some(json!({"items":ids.iter().map(|id|json!({"question_id":id})).collect::<Vec<_>>(), "complete_items":true})),
                },
                None => ExportSource::Catalog { question_ids: ids },
            };
            let cache = tempfile::tempdir()?;
            let service = Arc::new(crate::export_service::ExportService::new(
                resources,
                cache.path(),
                &cache.path().join("webview"),
            )?);
            let code = tauri::Builder::default()
                .register_uri_scheme_protocol("math-print", |c, r| {
                    crate::export_service::print_response(c.app_handle(), c.webview_label(), &r)
                })
                .setup(move |app| {
                    app.manage(service.clone());
                    let app = app.handle().clone();
                    std::thread::spawn(move || {
                        let result = (|| -> Result<Value, CoreError> {
                            let mut outputs = vec![];
                            for format in
                                [ExportFormat::Docx, ExportFormat::Pdf, ExportFormat::Html]
                            {
                                let input = w.export_input(&ExportRequest {
                                    source: source.clone(),
                                    format: format.clone(),
                                    teacher,
                                    title: Some(
                                        if teacher {
                                            "教师验收"
                                        } else {
                                            "学生验收"
                                        }
                                        .into(),
                                    ),
                                    settings: answer_settings.clone(),
                                })?;
                                let dest = if input.download_files().len() > 1 {
                                    output.clone()
                                } else {
                                    output.join(&input.filename)
                                };
                                outputs.push(service.export_downloads_with_diagnostics(
                                    &app,
                                    w.config(),
                                    &input,
                                    &dest,
                                    false,
                                    None,
                                    None,
                                )?);
                            }
                            Ok(json!({"outputs":outputs,"teacher":teacher}))
                        })();
                        let ok = result.is_ok();
                        let v = result.unwrap_or_else(|e| json!({"error":e.to_string()}));
                        let written = std::fs::write(
                            output.join("export-result.json"),
                            serde_json::to_vec_pretty(&v).unwrap(),
                        )
                        .is_ok();
                        drop(cache);
                        app.exit(if ok && written { 0 } else { 1 });
                    });
                    Ok(())
                })
                .build(context)?
                .run_return(|_, e| {
                    if let tauri::RunEvent::ExitRequested {
                        code: None, api, ..
                    } = e
                    {
                        api.prevent_exit();
                    }
                });
            if code != 0 {
                return Err(invalid("导出验收失败，见export-result.json").into());
            }
            return Ok(());
        }
        _ => unreachable!(),
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
