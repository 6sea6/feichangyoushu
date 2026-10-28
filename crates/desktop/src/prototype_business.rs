use crate::{
    pdf::evaluate,
    prototype_ui::{FETCH_PROBE_SCRIPT, state},
    trusted_application_url,
};
use math_bank_core::{Workspace, WorkspaceConfig};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

const PROBE: &str = r#"
(async()=>{try{
 const invoke=window.__TAURI_INTERNALS__.invoke;
 const assert=(condition,message)=>{if(!condition)throw Error(message);};
 const app=await invoke('app_info');
 const initial=await invoke('questions_list',{filter:{}});
 assert(initial.total===2,'synthetic questions missing');
 assert((await invoke('baskets_list')).length===0,'initial baskets not empty');
 const original=await invoke('question_get',{id:1});
 const basket=await invoke('baskets_create',{patch:{name:'合成学习记录',question_ids:[2,1],settings:{default_score:5,answer_space:2,space_mode:'manual'},items:[{question_id:2,score:6.5,answer_space:0},{question_id:1,score:8,answer_space:2}]}});
 const changedBasket=await invoke('baskets_update',{id:basket.id,patch:{name:'已编排合成题篮'}});
 const full=await invoke('baskets_get',{id:basket.id});
 assert(full.name==='已编排合成题篮'&&full.question_ids.join(',')==='2,1','basket order or name');
 assert(full.items[0].answer_space===0&&full.items[0].score===6.5,'manual zero or score');
 const snapshot=await invoke('snapshot_create',{id:basket.id});
 const updated=await invoke('question_update',{id:1,expectedRevision:original.revision,changes:{title:'本地编辑题名',notes:'保留个人笔记'}});
 assert(updated.revision===original.revision+1,'revision not advanced');
 let stale=null;try{await invoke('question_update',{id:1,expectedRevision:original.revision,changes:{notes:'禁止覆盖'}});}catch(error){stale=error;}
 assert(stale?.code==='version_conflict','stale edit not refused');
 const frozen=await invoke('snapshot_get',{id:snapshot.id});
 const frozenQuestion=frozen.questions.find(question=>question.id===1);
 assert(frozenQuestion.title===original.title&&frozenQuestion.revision===original.revision&&frozenQuestion.future_marker.keep==='完整保留','snapshot not frozen');
 const recommendations=await invoke('recommendations_list',{questionId:1,limit:12});
 assert(recommendations.items.length===1&&recommendations.items[0].id===2,'recommendation candidates');
 const mistake=await invoke('mistakes_create',{patch:{question_id:1,cause:'合成错因',notes:'合成笔记'}});
 const duplicate=await invoke('mistakes_create',{patch:{question_id:1}});
 assert(duplicate.id===mistake.id,'duplicate mistake inserted');
 await invoke('mistakes_update',{id:mistake.id,patch:{notes:'复习前记录',status:'复习中'}});
 const review=await invoke('mistake_review',{id:mistake.id,patch:{note:'第一次合成复习',status:'已掌握'}});
 assert(review.review_records.length===1&&review.status==='已掌握','review history missing');
 const mistakes=await invoke('mistakes_list',{status:'已掌握'});
 const detail=await invoke('mistakes_get',{id:mistake.id});
 assert(mistakes.length===1&&detail.question.title==='本地编辑题名','mistake question lookup');
 let missing=null;try{await invoke('mistakes_get',{id:999});}catch(error){missing=error;}
 assert(missing?.code==='not_found','missing record semantics');
 let invalid=null;try{await invoke('baskets_update',{id:basket.id,patch:{question_ids:[999]}});}catch(error){invalid=error;}
 assert(invalid,'invalid reference accepted');
 assert((await invoke('baskets_get',{id:basket.id})).question_ids.join(',')==='2,1','failed basket write partially committed');
 await invoke('mistakes_delete',{id:mistake.id});
 await invoke('question_delete',{id:2});
 const afterDeletion=await invoke('baskets_get',{id:basket.id});
 assert(afterDeletion.question_ids.join(',')==='2,1','question deletion rewrote historical basket references');
 let deletedQuestion=null;try{await invoke('question_get',{id:2});}catch(error){deletedQuestion=error;}
 assert(deletedQuestion?.code==='not_found','question deletion did not remove the source record');
 await invoke('baskets_delete',{id:basket.id});
 assert((await invoke('snapshot_get',{id:snapshot.id})).questions.length===2,'basket deletion removed history');
 await invoke('question_delete',{id:1});
 const metadata=await invoke('metadata_get');
 assert(metadata.counts.questions===0&&metadata.counts.mistakes===0&&metadata.counts.baskets===0,'cleanup counts');
 assert(window.__PROBE_FETCHES__.length===0,'HTTP fallback detected');
 window.__BUSINESS_SMOKE__={ok:true,app,initial_total:initial.total,basket:full,snapshot_id:snapshot.id,frozen_question:frozenQuestion,updated_question:updated,stale_edit:stale,recommendations,review,metadata,invalid_reference:invalid,ipc_transport_calls:window.__PROBE_IPC_FETCHES__,fetches:window.__PROBE_FETCHES__};
}catch(error){window.__BUSINESS_SMOKE__={ok:false,error:String(error),stack:error?.stack};}})()
"#;

pub fn start(app: &mut tauri::App, output: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    if !output.is_absolute() || output.exists() {
        return Err("business smoke requires a new absolute output directory".into());
    }
    std::fs::create_dir_all(&output)?;
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::new(
        output.join("workspace"),
    )?)?);
    for (index, title, stem) in [
        (1, "合成原题甲", "<p>求一次函数y=2x+1的值.</p>"),
        (2, "合成原题乙", "<p>求一次函数y=3x+2的值.</p>"),
    ] {
        workspace.question_insert(json!({"source_key":format!("business-fixture-{index}"),"title":title,"stem_html":stem,"pages":[],"knowledge":["一次函数"],"methods":["代入"],"difficulty":3,"answer_html":"<p>合成答案</p>","answer_reviewed":true,"revision":1,"notes":"","future_marker":{"keep":"完整保留"}}))?;
    }
    app.manage(workspace);
    let window = crate::main_window_frame(WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())))
        .title("学习记录独立业务验收")
        .inner_size(1280., 860.)
        .visible(false)
        .data_directory(output.join("webview"))
        .on_navigation(trusted_application_url)
        .initialization_script(FETCH_PROBE_SCRIPT)
        .build()?;
    let isolated = WebviewWindowBuilder::new(
        app,
        "isolated-business",
        WebviewUrl::CustomProtocol("math-print://localhost/".parse()?),
    )
    .visible(false)
    .data_directory(output.join("isolated-webview"))
    .build()?;
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let result = run(&window, &isolated);
        let report = json!({"status":if result.is_ok(){"succeeded"}else{"failed"},"source_revision":env!("MATH_BANK_BUILD_REVISION"),"result":result.as_ref().ok(),"error":result.as_ref().err(),"scope":"synthetic independent workspace; actual native IPC learning record loop, metadata editing, recommendations, deletion, optimistic conflict and write ACL; no full import or export acceptance","visible_visual_review":"not_performed"});
        let written = std::fs::write(
            output.join("business-smoke.json"),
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

fn run(window: &tauri::WebviewWindow, isolated: &tauri::WebviewWindow) -> Result<Value, String> {
    let start = Instant::now();
    loop {
        if state(
            window,
            "({ready:document.readyState==='complete'&&document.querySelector('#root')?.childElementCount>0})",
        )?["ready"]
            == true
        {
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err("React initialization timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    evaluate(window, PROBE)?;
    let result = loop {
        let value = state(window, "window.__BUSINESS_SMOKE__||null")?;
        if !value.is_null() {
            break value;
        }
        if start.elapsed() > Duration::from_secs(90) {
            return Err("Native learning business timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if result["ok"] != true {
        return Err(format!("Learning business loop failed: {result}"));
    }
    evaluate(
        isolated,
        "(async()=>{let error=null;try{await window.__TAURI_INTERNALS__.invoke('baskets_create',{patch:{name:'不得写入',question_ids:[]}});}catch(caught){error=caught;}window.__BUSINESS_ACL__={denied:error!==null,error};})()",
    )?;
    let isolation = loop {
        let value = state(isolated, "window.__BUSINESS_ACL__||null")?;
        if !value.is_null() {
            break value;
        }
        if start.elapsed() > Duration::from_secs(110) {
            return Err("Write ACL timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if isolation["denied"] != true {
        return Err("Untrusted rendering page gained a write command".into());
    }
    Ok(json!({"business":result,"isolated_write":isolation}))
}
