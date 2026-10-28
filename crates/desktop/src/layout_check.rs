//! Native, offline inspection of the actual exported classroom HTML.
use crate::pdf::evaluate;
use math_bank_core::CoreError;
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{path::Path,sync::mpsc,time::{Duration,Instant}};
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler,CoTaskMemPWSTR};

fn invalid(error:impl std::fmt::Display)->CoreError{CoreError::InvalidInput(error.to_string())}
fn state(window:&tauri::WebviewWindow,expression:&str)->Result<Value,CoreError>{
    let outer=evaluate(window,&format!("JSON.stringify({expression})")).map_err(invalid)?;
    let inner:String=serde_json::from_str(&outer)?;Ok(serde_json::from_str(&inner)?)
}
fn screenshot(window:&tauri::WebviewWindow,path:&Path)->Result<(),CoreError>{
    let (sender,receiver)=mpsc::channel();
    window.with_webview(move|webview|{
        let failure=sender.clone();
        let result=unsafe{webview.controller().CoreWebView2().and_then(|view|{
            let method=CoTaskMemPWSTR::from("Page.captureScreenshot");
            let params=CoTaskMemPWSTR::from("{\"format\":\"png\",\"captureBeyondViewport\":false}");
            view.CallDevToolsProtocolMethod(*method.as_ref().as_pcwstr(),*params.as_ref().as_pcwstr(),
                &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move|status,value|{
                    let _=sender.send(status.map(|_|value).map_err(|error|error.to_string()));Ok(())
                })))
        })};
        if let Err(error)=result{let _=failure.send(Err(error.to_string()));}
    }).map_err(invalid)?;
    let value=receiver.recv_timeout(Duration::from_secs(15)).map_err(invalid)?.map_err(invalid)?;
    let value:Value=serde_json::from_str(&value)?;
    use base64::Engine;
    let bytes=base64::engine::general_purpose::STANDARD.decode(value["data"].as_str().ok_or_else(||invalid("布局截图未返回图片"))?).map_err(invalid)?;
    std::fs::write(path,bytes)?;Ok(())
}
pub(crate) fn inspect(window:&tauri::WebviewWindow,output:&Path,questions:usize,cancelled:impl Fn()->bool)->Result<Value,CoreError>{
    std::fs::create_dir_all(output)?;
    let wait=|expression:&str|->Result<Value,CoreError>{
        let deadline=Instant::now()+Duration::from_secs(45);
        loop{
            if cancelled(){return Err(CoreError::Cancelled);}
            if let Ok(value)=state(window,expression){if !value.is_null()&&value!=false{return Ok(value);}}
            if Instant::now()>deadline{return Err(invalid("课堂布局检查超时；未发布成果"));}
            std::thread::sleep(Duration::from_millis(30));
        }
    };
    wait("window.courseware ? true : null")?;
    let ids=state(window,"Object.keys(window.courseware.data.pages)")?.as_array().cloned().ok_or_else(||invalid("课件缺少页面目录"))?;
    let mut pages=Vec::new();
    let viewports=[(1280,720),(1366,768),(1920,1080)];
    for (width,height) in viewports {
        window.set_size(tauri::Size::Logical(tauri::LogicalSize::new(width as f64,height as f64))).map_err(invalid)?;
        wait(&format!("innerWidth==={width} && innerHeight==={height} ? true : null"))?;
        for id in &ids {
            if cancelled(){return Err(CoreError::Cancelled);}
            evaluate(window,&format!("window.__MATH_LAYOUT_STATE__=null;(async()=>{{try{{window.courseware.goTo({id});const result=await window.courseware.inspectLayout();await new Promise(requestAnimationFrame);window.__MATH_LAYOUT_STATE__={{result}};}}catch(e){{window.__MATH_LAYOUT_STATE__={{error:String(e)}};}}}})();")).map_err(invalid)?;
            let mut checked=wait("window.__MATH_LAYOUT_STATE__")?;
            if checked["error"].is_string(){return Err(invalid(checked["error"].to_string()));}
            let mut result=checked["result"].take();
            result["viewport"]=json!({"width":width,"height":height});
            if result["passed"]!=true {
                let name=format!("issue-{width}-{}.png",&hex::encode(Sha256::digest(id.to_string().as_bytes()))[..16]);
                screenshot(window,&output.join(&name))?;result["screenshot"]=name.into();
            }
            pages.push(result);
        }
    }
    Ok(json!({"format":"math-bank-layout-review","version":1,"rules_revision":math_bank_render::classroom::layout_rules_revision(),
        "source_revision":env!("MATH_BANK_BUILD_REVISION"),"questions":questions,
        "viewports":viewports.iter().map(|(w,h)|json!({"width":w,"height":h})).collect::<Vec<_>>(),
        "passed":pages.iter().all(|page|page["passed"]==true),"pages":pages}))
}
