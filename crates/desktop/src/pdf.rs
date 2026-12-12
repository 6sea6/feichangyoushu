use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use tauri::{WebviewUrl, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_7, ICoreWebView2Environment6};
use webview2_com::{CoTaskMemPWSTR, ExecuteScriptCompletedHandler, PrintToPdfCompletedHandler};
use windows::core::Interface;

pub(crate) fn evaluate(window: &tauri::WebviewWindow, script: &str) -> Result<String, String> {
    let (sender, receiver) = mpsc::channel();
    let script = script.to_owned();
    window
        .with_webview(move |webview| {
            let failure = sender.clone();
            let result = unsafe {
                webview.controller().CoreWebView2().and_then(|view| {
                    let script = CoTaskMemPWSTR::from(script.as_str());
                    view.ExecuteScript(
                        *script.as_ref().as_pcwstr(),
                        &ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
                            let _ = sender
                                .send(status.map(|_| value).map_err(|error| error.to_string()));
                            Ok(())
                        })),
                    )
                })
            };
            if let Err(error) = result {
                let _ = failure.send(Err(error.to_string()));
            }
        })
        .map_err(|error| error.to_string())?;
    receiver
        .recv_timeout(Duration::from_secs(10))
        .map_err(|error| error.to_string())?
}

fn await_print(receiver:mpsc::Receiver<Result<(),String>>,cancelled:impl Fn()->bool)->Result<(),String>{
    let deadline=Instant::now()+Duration::from_secs(60);
    loop {
        if cancelled(){return Err("操作已取消".into());}
        let left=deadline.saturating_duration_since(Instant::now());
        if left.is_zero(){return Err("PrintToPdf 超时".into());}
        match receiver.recv_timeout(left.min(Duration::from_millis(100))){
            Ok(result)=>return result,
            Err(mpsc::RecvTimeoutError::Timeout)=>continue,
            Err(error)=>return Err(error.to_string()),
        }
    }
}

#[test]
fn delayed_cancel_does_not_poison_next_print(){
    let (tx,rx)=mpsc::channel();
    let start=Instant::now();
    assert!(await_print(rx,||start.elapsed()>=Duration::from_millis(20)).is_err());
    assert!(tx.send(Ok(())).is_err());
    let (tx,rx)=mpsc::channel();
    tx.send(Ok(())).unwrap();
    await_print(rx,||false).unwrap();
}

pub(crate) fn print(
    window: &tauri::WebviewWindow,
    output: PathBuf,
    pdfium: &math_bank_render::PdfiumWorker,
    is_cancelled:impl Fn()->bool,
    lease:Option<std::sync::Arc<tempfile::TempDir>>,
) -> Result<serde_json::Value, String> {
    let started=Instant::now();
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if is_cancelled(){return Err("操作已取消".into());}
        let value = evaluate(
            window,
            "JSON.stringify({stage:document.fonts.status==='loading'?'fonts':Array.from(document.images).some(i=>!i.complete)?'images':'layout',ready:window.__MATH_BANK_PRINT_READY__===true,error:window.__MATH_BANK_PRINT_ERROR__||null,width:innerWidth,height:innerHeight,fonts:window.__MATH_BANK_PRINT_FONTS__||[]})",
        )?;
        let inner: String = serde_json::from_str(&value).map_err(|error| error.to_string())?;
        let state: serde_json::Value =
            serde_json::from_str(&inner).map_err(|error| error.to_string())?;
        if state["error"].is_string() {
            return Err(state["error"].to_string());
        }
        if state["ready"] == true
            && state["width"].as_f64().unwrap_or(0.0) > 0.0
            && state["height"].as_f64().unwrap_or(0.0) > 0.0
        {
            std::fs::write(
                output.join("layout-ready.json"),
                serde_json::to_vec_pretty(&state).unwrap(),
            )
            .map_err(|error| error.to_string())?;
            break;
        }
        if Instant::now() >= deadline {
            return Err(format!("等待布局就绪超时 stage={} fonts={} error={}",state["stage"],state["fonts"].as_array().map_or(0,Vec::len),!state["error"].is_null()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let ready=Instant::now();
    let temporary = output.join("prototype.part.pdf");
    let print_path = temporary.clone();
    let (sender, receiver) = mpsc::channel();
    window
        .with_webview(move |webview| {
            let failure = sender.clone();
            let result: windows::core::Result<()> = (|| unsafe {
                let environment: ICoreWebView2Environment6 = webview.environment().cast()?;
                let settings = environment.CreatePrintSettings()?;
                settings.SetScaleFactor(1.0)?;
                settings.SetPageWidth(210.0 / 25.4)?;
                settings.SetPageHeight(297.0 / 25.4)?;
                settings.SetMarginTop(0.0)?;
                settings.SetMarginBottom(0.0)?;
                settings.SetMarginLeft(0.0)?;
                settings.SetMarginRight(0.0)?;
                settings.SetShouldPrintHeaderAndFooter(false)?;
                settings.SetShouldPrintBackgrounds(true)?;
                let view: ICoreWebView2_7 = webview.controller().CoreWebView2()?.cast()?;
                let path = CoTaskMemPWSTR::from(print_path.to_string_lossy().as_ref());
                view.PrintToPdf(
                    *path.as_ref().as_pcwstr(),
                    &settings,
                    &PrintToPdfCompletedHandler::create(Box::new(move |status, success| {
                        let _keep_alive=&lease;
                        let result = status.map_err(|error| error.to_string()).and_then(|_| {
                            if success {
                                Ok(())
                            } else {
                                Err("PrintToPdf returned false".into())
                            }
                        });
                        let _ = sender.send(result);
                        Ok(())
                    })),
                )
            })();
            if let Err(error) = result {
                let _ = failure.send(Err(error.to_string()));
            }
        })
        .map_err(|error| error.to_string())?;
    await_print(receiver,&is_cancelled)?;
    let printed=Instant::now();
    if is_cancelled(){return Err("操作已取消".into());}
    let bytes = std::fs::read(&temporary).map_err(|error| error.to_string())?;
    if is_cancelled(){return Err("操作已取消".into());}
    if !bytes.starts_with(b"%PDF-") || !bytes.windows(5).any(|part| part == b"%%EOF") {
        return Err("PrintToPdf output is incomplete".into());
    }
    drop(bytes);
    let completed = tempfile::NamedTempFile::new_in(&output)
        .map_err(|error| error.to_string())?
        .into_temp_path();
    let postprocessing = math_bank_render::add_page_numbers_with_report(&temporary, &completed)
        .map_err(|error| error.to_string())?;
    let processed=Instant::now();
    let validation = pdfium
        .validate_file(std::fs::File::open(&completed).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    std::fs::write(
        output.join("postprocessing.json"),
        serde_json::to_vec_pretty(&postprocessing).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let mut response = serde_json::to_value(validation).map_err(|error| error.to_string())?;
    response["timing_ms"]=serde_json::json!({"ready":(ready-started).as_millis(),"print":(printed-ready).as_millis(),"postprocess":(processed-printed).as_millis(),"validate":processed.elapsed().as_millis()});
    std::fs::remove_file(temporary).map_err(|error| error.to_string())?;
    completed
        .persist_noclobber(output.join("prototype.pdf"))
        .map_err(|error| error.to_string())?;
    Ok(response)
}

pub fn start(
    app: &mut tauri::App,
    output: PathBuf,
    pdfium: math_bank_render::PdfiumWorker,
    fallback_fonts: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&output)?;
    if output.join("prototype.pdf").exists() || output.join("prototype.part.pdf").exists() {
        return Err("原型输出文件已存在，请使用新目录".into());
    }
    let window = WebviewWindowBuilder::new(
        app,
        "print-prototype",
        WebviewUrl::CustomProtocol("math-print://localhost/".parse()?),
    )
    .title("PDF 技术验证")
    .inner_size(794.0, 1123.0)
    .visible(false)
    .data_directory(output.join("webview"))
    .build()?;
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let result = print(&window, output.clone(), &pdfium,||false,None);
        let validation = result.as_ref().ok();
        let report = serde_json::json!({
            "status": if result.is_ok() { "succeeded" } else { "failed" },
            "error": result.as_ref().err(),
            "source_revision": env!("MATH_BANK_BUILD_REVISION"),
            "visual_acceptance": "pending",
            "icc_compatibility": "exact-profile-only-implemented; visual-acceptance-pending",
            "pdfium_validation": validation,
            "pdfium_dll_sha256": math_bank_render::PDFIUM_DLL_SHA256,
            "fallback_fonts_forced": fallback_fonts,
        });
        let written = std::fs::write(
            output.join("prototype-result.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        );
        let code = if report["status"] == "succeeded" && written.is_ok() {
            0
        } else {
            1
        };
        let _ = window.close();
        handle.exit(code);
    });
    Ok(())
}
