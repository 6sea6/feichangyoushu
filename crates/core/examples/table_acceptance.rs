//! Prepare a tiny independent UI acceptance workspace without any course ZIP.
use math_bank_core::{Workspace,WorkspaceConfig};
use serde_json::{Value,json};
use std::path::PathBuf;
fn main()->Result<(),Box<dyn std::error::Error>> {
    let args=std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if args.len()!=2||args.iter().any(|p|!p.is_absolute())||args[1].exists(){return Err("Expected source workspace and new absolute fixture workspace".into());}
    let source=Workspace::open(WorkspaceConfig::new(&args[0])?)?;
    let workspace=Workspace::open(WorkspaceConfig::new(&args[1])?)?;
    let mut ids=vec![];
    for id in [1397,1460] {
        let mut q=source.question_get(id)?;q.as_object_mut().unwrap().remove("id");
        q["catalog_source"]=json!({"id":"table-qa","title":"表格排版验收"});
        q["catalog_path"]=json!([{"kind":"course","id":"table-qa","title":"表格排版验收"},{"kind":"chapter","id":"qa-real","title":"真实反馈"},{"kind":"lesson","id":"qa-real-lesson","title":"双表与单表"},{"kind":"section","id":"qa-real-section","title":"题目"}]);
        q["group"]="表格排版验收".into();q["chapter"]="真实反馈".into();q["lesson"]="双表与单表".into();
        ids.push(workspace.question_insert(q)?["id"].clone());
    }
    let mut body="<p>本题用于检查页尾表号与跨页表格.</p>".to_owned();
    for n in 1..=25 {body.push_str(&format!("<p>材料{n}：根据以下数据整理结果，保持正文自然分页.</p>"));}
    body.push_str("<table><caption>表9</caption><thead><tr><th>组别</th><th>数量</th><th>比例</th></tr></thead><tbody>");
    for n in 1..=34 {body.push_str(&format!("<tr><td>第{n}组</td><td>{n}</td><td><math><mfrac><mn>{n}</mn><mn>100</mn></mfrac></math></td></tr>"));}
    body.push_str("</tbody></table><p>表格之后的正文必须保留.</p>");
    let question=workspace.question_insert(json!({"source_key":"synthetic:table-boundary","question_type":"填空题","stem_html":body,"pages":[{"id":"boundary","html":body}],"revision":1,"knowledge":[],"methods":[],"difficulty":3,"answer_html":"","notes":"","reviewed":false,"answer_reviewed":false}))?;
    let basket=workspace.basket_create(&json!({"name":"表格边界验收","question_ids":[question["id"]],"settings":{"space_mode":"manual","answer_space":0,"default_score":0}}))?;
    // Dataset ordering is fixture metadata only, not a course-package import.
    let metadata=json!({"title":"独立目录验收","revision":1,"chapters":[{"id":"qa-chapter","lessons":[{"id":"qa-lesson","sections":[{"id":"qa-section","question_ids":["test4-q10","test6-q23"]}]}]}],"originals":[]});
    let database=rusqlite::Connection::open(args[1].join("bank.sqlite3"))?;
    database.execute("INSERT INTO datasets(id,payload) VALUES (?,?)",rusqlite::params!["g7-tests-20261030",metadata.to_string()])?;
    database.execute("UPDATE workspace_meta SET value=CAST(value AS INTEGER)+1 WHERE key='revision'",[])?;
    let report:Value=json!({"catalog_ids":ids,"boundary_id":question["id"],"basket_id":basket["id"]});
    std::fs::write(args[1].parent().unwrap().join("fixture.json"),serde_json::to_vec_pretty(&report)?)?;
    println!("{report}");Ok(())
}
