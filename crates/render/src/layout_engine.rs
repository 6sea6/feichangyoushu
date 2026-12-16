//! Local WPS-baseline planner. Actual office/PDF rendering remains separately
//! verified; a prediction or a cache hit is never an actual-render certificate.
use crate::{ExportDocument, LayoutProgress, Result};
use math_bank_core::print_rules::PrintMetrics;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, sync::Mutex, time::Instant};

pub const LAYOUT_ENGINE_REVISION: &str = "print-profiles-32";
const CACHE_BYTES: usize = 64 * 1024 * 1024;
struct Entry { key: String, document: ExportDocument, report: Value, bytes: usize }
#[derive(Default)]
pub struct LayoutEngine { cache: Mutex<VecDeque<std::sync::Arc<Entry>>> }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutReportLevel { Summary, Detailed }

// The synchronous planner can recursively select layouts. Scope the reporting
// mode to this invocation, including nested calls and early returns.
thread_local! {
    static REPORT_LEVEL: std::cell::Cell<LayoutReportLevel> = const { std::cell::Cell::new(LayoutReportLevel::Detailed) };
}

pub(crate) fn detailed_report() -> bool { REPORT_LEVEL.get() == LayoutReportLevel::Detailed }

struct ReportScope(LayoutReportLevel);
impl Drop for ReportScope {
    fn drop(&mut self) { REPORT_LEVEL.set(self.0); }
}

impl LayoutEngine {
    pub fn layout(&self, document: &mut ExportDocument, metrics: &impl PrintMetrics,
        font_signature: Option<&str>, office: bool, progress: &mut dyn FnMut(LayoutProgress)) -> Result<Value> {
        self.layout_with_report(document, metrics, font_signature, office, LayoutReportLevel::Detailed, progress)
    }

    pub fn layout_with_report(&self, document: &mut ExportDocument, metrics: &impl PrintMetrics,
        font_signature: Option<&str>, office: bool, level: LayoutReportLevel,
        progress: &mut dyn FnMut(LayoutProgress)) -> Result<Value> {
        self.layout_cancellable(document,metrics,font_signature,office,level,progress,&||false)
    }
    pub fn layout_cancellable(&self, document: &mut ExportDocument, metrics: &impl PrintMetrics,
        font_signature: Option<&str>, office: bool, level: LayoutReportLevel,
        progress: &mut dyn FnMut(LayoutProgress), cancelled:&dyn Fn()->bool) -> Result<Value> {
        let _scope = ReportScope(REPORT_LEVEL.replace(level));
        let started = Instant::now();
        let key = font_signature.map(|fonts| {
            let mut hash = Sha256::new();
            for bytes in [
                LAYOUT_ENGINE_REVISION.as_bytes(),
                fonts.as_bytes(),
                if detailed_report() { b"detailed" } else { b"summary" },
                if office { b"word" } else { b"pdf" },
            ] {
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
            document.write_layout_hash(&mut hash);
            hex::encode(hash.finalize())
        });
        if let Some(key) = &key {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(index) = cache.iter().position(|e| &e.key == key) {
                let entry = cache.remove(index).unwrap();
                cache.push_back(entry.clone());
                drop(cache);
                *document = entry.document.clone();
                let mut report = entry.report.clone();

                if let Some(joint) = report.get_mut("joint_page_tail") {
                    for field in ["replayed_items", "candidate_clones", "full_reviews"] {
                        joint[field] = 0.into();
                    }
                }
                report["layout_engine"]["cache_hit"] = true.into();
                report["layout_engine"]["replayed_questions"]=document.questions.len().into();
                report["layout_engine"]["layout_ms"] = started.elapsed().as_millis().into();
                report["layout_engine"]["stage_ms"] = json!({});
                report["layout_engine"]["planning_ms"] = 0.into();
                report["layout_engine"]["audit_ms"] = 0.into();
                progress(LayoutProgress { stage:"复用排版计算结果", percent:100, done:document.questions.len(), total:document.questions.len() });
                return Ok(report);
            }
        }
        let mut stage_ms = std::collections::BTreeMap::<&str, f64>::new();
        let mut stage = "准备排版";
        let mut since = Instant::now();
        let mut report = crate::page_fit::fit_cancellable(document, metrics, office, &mut |p| {
            if p.stage != stage {
                *stage_ms.entry(stage).or_default() += since.elapsed().as_secs_f64() * 1000.;
                stage = p.stage;
                since = Instant::now();
            }
            progress(p);
        }, cancelled);
        *stage_ms.entry(stage).or_default() += since.elapsed().as_secs_f64()*1000.;
        if cancelled(){return Err(crate::RenderError::Invalid("已取消".into()));}
        document.validate()?;
        let planning_ms = started.elapsed().as_millis();
        let audit_start = Instant::now();
        report["layout_audit"] = crate::page_fit::layout_audit(document, metrics);
        let audit_ms = audit_start.elapsed().as_millis();
        report["layout_engine"] = json!({"name":"内置打印排版", "revision":LAYOUT_ENGINE_REVISION,
            "measurement":"DirectWrite/font metrics", "output_profile":if office{"word"}else{"native-pdf"},
            "replayed_questions":0,"estimated_geometry":true,"actual_render_verified":false,"cache_hit":false,
            "report_level":if detailed_report(){"detailed"}else{"summary"},
            "stage_ms":stage_ms,"planning_ms":planning_ms,"audit_ms":audit_ms,
            "cache_enabled":key.is_some(),"layout_ms":started.elapsed().as_millis()});
        if let Some(key) = key {
            let bytes = document.estimated_bytes() + json_value_bytes(&report);
            if bytes <= CACHE_BYTES {
                let mut cache = self.cache.lock().unwrap_or_else(|e|e.into_inner());
                while !cache.is_empty() && (cache.len() >= 4 || cache.iter().map(|e|e.bytes).sum::<usize>() + bytes > CACHE_BYTES) { cache.pop_front(); }
                // Concurrent exports may have completed the same key meanwhile.
                if !cache.iter().any(|e|e.key==key) { cache.push_back(std::sync::Arc::new(Entry {key, document:document.clone(), report:report.clone(), bytes})); }
            }
        }
        Ok(report)
    }
}

fn json_value_bytes(value: &Value) -> usize {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => 16,
        Value::String(s) => 24 + s.len(),
        Value::Array(items) => 24 + items.iter().map(json_value_bytes).sum::<usize>(),
        Value::Object(map) => {
            32 + map
                .iter()
                .map(|(k, v)| 24 + k.len() + json_value_bytes(v))
                .sum::<usize>()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use math_bank_core::export_tree::Node;
    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Some(s.chars().count() as f64*f)}
        fn text_height_pt(&self,_:&str,f:f64)->Option<f64>{Some(f*1.2)}
        fn math_size_pt(&self,_:&Node,f:f64)->Option<(f64,f64)>{Some((f,f))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    #[test]
    fn summary_and_detailed_share_layout_but_cache_their_own_reports() {
        let engine = LayoutEngine::default();
        let source = crate::prototype_document();
        let solve = |level| {
            let mut document = source.clone();
            let report = engine.layout_with_report(&mut document, &Metrics, Some("fonts"), true, level, &mut |_| {}).unwrap();
            (document, report)
        };
        let (summary_doc, summary) = solve(LayoutReportLevel::Summary);
        let (detailed_doc, detailed) = solve(LayoutReportLevel::Detailed);
        assert_eq!(summary_doc, detailed_doc);
        assert_eq!(detailed["layout_engine"]["cache_hit"], false);
        assert!(summary.get("page_tail_trace").is_none());
        assert!(detailed["page_tail_trace"].is_array());
        for stage in ["whole_page_tail", "additional_page_tail", "single_reader_page_tail", "combined_page_tail"] {
            assert_eq!(summary[stage]["trial_count"], detailed[stage]["trials"].as_array().unwrap().len());
            assert_eq!(summary[stage]["adjustments"], detailed[stage]["adjustments"]);
            assert!(summary[stage].get("trials").is_none());
        }
        for level in [LayoutReportLevel::Detailed, LayoutReportLevel::Summary] {
            let (cached, hit) = solve(level);
            assert_eq!(cached, detailed_doc);
            assert_eq!(hit["layout_engine"]["cache_hit"], true);
            assert_eq!(hit["layout_engine"]["planning_ms"], 0);
            for field in ["replayed_items", "candidate_clones", "full_reviews"] {
                assert_eq!(hit["joint_page_tail"][field], 0);
            }
            assert_eq!(hit["layout_engine"]["stage_ms"], json!({}));
            assert_eq!(hit.get("page_tail_trace").is_some(), level == LayoutReportLevel::Detailed);
        }
    }

    #[test]
    fn cached_layout_is_identical_and_invalidates_for_content_fonts_and_output() {
        let engine=LayoutEngine::default(); let mut source=crate::prototype_document();
        source.questions[0].compact_spacing=true;
        let solve=|source:&ExportDocument,fonts,office| {let mut d=source.clone();let r=engine.layout(&mut d,&Metrics,fonts,office,&mut |_|{}).unwrap();(d,r)};
        let (first,r)=solve(&source,Some("fonts-a"),true);assert_eq!(r["layout_engine"]["cache_hit"],false);
        let (second,r)=solve(&source,Some("fonts-a"),true);assert_eq!(r["layout_engine"]["cache_hit"],true);assert_eq!(first,second);
        assert_eq!(r["layout_engine"]["actual_render_verified"],false);
        assert_eq!(solve(&source,Some("fonts-b"),true).1["layout_engine"]["cache_hit"],false);
        assert_eq!(solve(&source,Some("fonts-a"),false).1["layout_engine"]["cache_hit"],false);
        source.questions[0].answer_lines+=1;
        assert_eq!(solve(&source,Some("fonts-a"),true).1["layout_engine"]["cache_hit"],false);
        assert_eq!(solve(&source,None,true).1["layout_engine"]["cache_enabled"],false);
        source.questions[0].compact_spacing=false;
        assert_eq!(solve(&source,Some("fonts-a"),true).1["layout_engine"]["cache_hit"],false);
    }
}
