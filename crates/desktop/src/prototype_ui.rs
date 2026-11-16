use crate::{pdf::evaluate, trusted_application_url};
use math_bank_core::{Workspace, WorkspaceConfig};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

pub(crate) const FETCH_PROBE_SCRIPT: &str = "window.__PROBE_FETCHES__=[];window.__PROBE_IPC_FETCHES__=[];const nativeFetch=window.fetch.bind(window);window.fetch=(...args)=>{const url=new URL(String(args[0]),location.href);if(url.origin==='http://ipc.localhost'){window.__PROBE_IPC_FETCHES__.push(url.pathname);return nativeFetch(...args);}window.__PROBE_FETCHES__.push(url.href);return Promise.reject(new Error('Network disabled for native smoke test'));};";

pub(crate) fn state(
    window: &tauri::WebviewWindow,
    expression: &str,
) -> Result<serde_json::Value, String> {
    let outer = evaluate(window, &format!("JSON.stringify({expression})"))?;
    let inner: String = serde_json::from_str(&outer).map_err(|error| error.to_string())?;
    serde_json::from_str(&inner).map_err(|error| error.to_string())
}

pub fn start(app: &mut tauri::App, output: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    if !output.is_absolute() || output.exists() {
        return Err("UI smoke output must be an absolute new directory".into());
    }
    std::fs::create_dir_all(&output)?;
    app.manage(Arc::new(Workspace::open(WorkspaceConfig::new(
        output.join("workspace"),
    )?)?));
    let window = crate::main_window_frame(WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())))
        .title("桌面只读 IPC 隔离验收")
        .inner_size(1280.0, 860.0)
        .visible(false)
        .data_directory(output.join("webview"))
        .on_navigation(trusted_application_url)
        .initialization_script(FETCH_PROBE_SCRIPT)
        .build()?;
    let isolated = WebviewWindowBuilder::new(
        app,
        "isolated-content",
        WebviewUrl::CustomProtocol("math-print://localhost/".parse()?),
    )
    .visible(false)
    .data_directory(output.join("isolated-webview"))
    .build()?;
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let result = run(&window, &isolated);
        let report = serde_json::json!({
            "status": if result.is_ok() { "succeeded" } else { "failed" },
            "source_revision": env!("MATH_BANK_BUILD_REVISION"),
            "result": result.as_ref().ok(),
            "error": result.as_ref().err(),
            "scope": "empty independent workspace; four read-only commands and isolation; no full business acceptance",
            "visible_visual_review": "not_performed",
        });
        let written = std::fs::write(
            output.join("ui-smoke.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        );
        let _ = isolated.close();
        let _ = window.close();
        handle.exit(if result.is_ok() && written.is_ok() {
            0
        } else {
            1
        });
    });
    Ok(())
}

#[cfg_attr(not(feature = "test-install"), allow(dead_code))]
pub(crate) fn start_install_smoke(
    app: &mut tauri::App,
    window: tauri::WebviewWindow,
    paths: crate::application_paths::ApplicationPaths,
    mut report_file: std::fs::File,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let isolated = WebviewWindowBuilder::new(
        app,
        "isolated-content",
        WebviewUrl::CustomProtocol("math-print://localhost/".parse()?),
    )
    .visible(false)
    .data_directory(paths.webview.join("isolated-smoke"))
    .build()?;
    let handle = app.handle().clone();
    let identifier = app.config().identifier.clone();
    std::thread::spawn(move || {
        let result = run(&window, &isolated).and_then(|result| {
            if result["main"]["app"]["phase"] != "test-install-prototype-unreleased" {
                Err("install smoke did not run the test-install channel".into())
            } else if identifier != crate::application_paths::TEST_IDENTIFIER {
                Err("install smoke application identifier is not isolated".into())
            } else {
                Ok(result)
            }
        });
        let report = serde_json::json!({
            "status": if result.is_ok() { "succeeded" } else { "failed" },
            "source_revision": env!("MATH_BANK_BUILD_REVISION"),
            "channel": "test-install",
            "identifier": identifier,
            "paths": paths,
            "ordinary_startup_path": true,
            "main_window_visible": window.is_visible().unwrap_or(false),
            "result": result.as_ref().ok(),
            "error": result.as_ref().err(),
            "scope": "installed prototype ordinary window; empty workspace; four read-only commands and isolation only",
            "visible_visual_review": "not_performed",
        });
        let written = serde_json::to_vec_pretty(&report)
            .map_err(std::io::Error::other)
            .and_then(|bytes| report_file.write_all(&bytes))
            .and_then(|()| report_file.sync_all());
        let _ = isolated.close();
        let _ = window.close();
        handle.exit(if result.is_ok() && written.is_ok() {
            0
        } else {
            1
        });
    });
    Ok(())
}

fn run(
    window: &tauri::WebviewWindow,
    isolated: &tauri::WebviewWindow,
) -> Result<serde_json::Value, String> {
    let start = Instant::now();
    loop {
        let ready = state(
            window,
            "({ready:document.readyState==='complete'&&document.querySelector('#root')?.childElementCount>0})",
        )?;
        if ready["ready"] == true {
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err("React initialization timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    evaluate(
        window,
        r#"(async()=>{try{const invoke=window.__TAURI_INTERNALS__.invoke;const window_maximized=await invoke('plugin:window|is_maximized',{label:'main'});const app=await invoke('app_info');const workspace_session=await invoke('workspace_session');const page=await invoke('questions_list',{filter:{}});const meta=await invoke('metadata_get');let missing=null;try{await invoke('question_get',{id:1});}catch(error){missing=error;}window.__UI_SMOKE__={app,workspace_session,page,meta,missing,window_maximized,fetches:window.__PROBE_FETCHES__,ipc_transport_calls:window.__PROBE_IPC_FETCHES__,body:document.body.innerText,origin:location.origin};}catch(error){window.__UI_SMOKE__={error:String(error)};}})()"#,
    )?;
    let main = loop {
        let value = state(window, "window.__UI_SMOKE__||null")?;
        if !value.is_null() {
            break value;
        }
        if start.elapsed() > Duration::from_secs(45) {
            return Err("Native IPC timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if main["workspace_session"].as_str().is_none_or(|session| session.is_empty())
        || main["error"].is_string()
        || main["page"]["total"] != 0
        || main["missing"]["code"] != "not_found"
        || main["fetches"]
            .as_array()
            .is_none_or(|calls| !calls.is_empty())
    {
        return Err(format!("Native IPC smoke failed: {main}"));
    }
    let chrome = state(window, r#"(()=>{const bar=document.querySelector('.window-topbar');const controls=[...document.querySelectorAll('.window-control')];return {height:bar?.getBoundingClientRect().height,buttons:controls.map(button=>{const css=getComputedStyle(button);return {label:button.ariaLabel,borders:[css.borderLeftWidth,css.borderRightWidth]};}),gap:controls.length?getComputedStyle(controls[0].parentElement).gap:null,breadcrumb:document.querySelector('.window-breadcrumb')?.innerText,local_badge:!!document.querySelector('.local-badge')};})()"#)?;
    let decorated = window.is_decorated().map_err(|error| error.to_string())?;
    let resizable = window.is_resizable().map_err(|error| error.to_string())?;
    if decorated || !resizable || chrome["height"] != 40 || chrome["gap"] != "0px"
        || chrome["buttons"].as_array().is_none_or(|buttons| buttons.len() != 3 || buttons.iter().any(|button| button["borders"] != serde_json::json!(["0px", "0px"])))
        || chrome["local_badge"] != false
    {
        return Err(format!("Frameless window smoke failed: decorated={decorated}, resizable={resizable}, chrome={chrome}"));
    }
    evaluate(window, "location.href='math-print://localhost/';null")?;
    evaluate(
        isolated,
        r#"(async()=>{try{await window.__TAURI_INTERNALS__.invoke('app_info');window.__ISOLATED_SMOKE__={denied:false};}catch(error){window.__ISOLATED_SMOKE__={denied:true,error:String(error)};}})()"#,
    )?;
    let isolation = loop {
        let value = state(isolated, "window.__ISOLATED_SMOKE__||null")?;
        if !value.is_null() {
            break value;
        }
        if start.elapsed() > Duration::from_secs(60) {
            return Err("Isolated IPC timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let url = window.url().map_err(|error| error.to_string())?;
    if isolation["denied"] != true || !trusted_application_url(&url) {
        return Err("Untrusted navigation or isolated content gained business access".into());
    }
    Ok(
        serde_json::json!({"main":main,"chrome":chrome,"native_decorations":decorated,"native_resizable":resizable,"isolated":isolation,"navigation_blocked":true,"load_and_smoke_ms":start.elapsed().as_secs_f64()*1000.0}),
    )
}
