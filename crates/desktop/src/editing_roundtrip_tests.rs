use math_bank_core::{Workspace,WorkspaceConfig,content_exchange::ContentExchange};
use serde_json::json;
#[test]
fn manual_create_and_filled_answers_share_the_native_formula_converter(){
    let directory=tempfile::tempdir().unwrap();let workspace=Workspace::open(WorkspaceConfig::new(directory.path().join("independent")).unwrap()).unwrap();let validator=crate::course_files::NativeEditedAssetValidator;let renderer=crate::course_files::NativeFormulaRenderer;
    let question=workspace.question_create_with_renderers(json!({"stem_html":r"<p>计算 \(\frac{x}{2}\).</p>"}).as_object().unwrap().clone(),&validator,&renderer).unwrap();
    assert_eq!(question["revision"],1);assert!(question["source_key"].as_str().unwrap().starts_with("manual:"));assert!(question["stem_html"].as_str().unwrap().contains("<mfrac>"));let id=question["id"].as_i64().unwrap();let before=question["stem_html"].clone();
    assert!(workspace.question_create_with_renderers(json!({"id":id,"stem_html":"<p>内容</p>"}).as_object().unwrap().clone(),&validator,&renderer).is_err());assert_eq!(workspace.metadata().unwrap()["counts"]["questions"],1);
    let exchange=ContentExchange::new();let mut template=exchange.template(&workspace,&[id]).unwrap();template["questions"][0]["answer_html"]=r"<p>答案为 \(\sqrt{2}\).</p>".into();let raw=serde_json::to_vec(&template).unwrap();let preview=exchange.preview_with_renderer(&workspace,&raw,&renderer).unwrap();assert_eq!(workspace.question_get(id).unwrap()["answer_html"],"");
    exchange.apply_with_renderer(&workspace,&json!({"preview_id":preview["preview_id"],"reviewed_ids":[id],"answer_reviewed_ids":[id]}),&renderer).unwrap();let saved=workspace.question_get(id).unwrap();assert!(saved["answer_html"].as_str().unwrap().contains("<msqrt>"));assert_eq!(saved["stem_html"],before);assert_eq!(saved["answer_reviewed"],true);
}
