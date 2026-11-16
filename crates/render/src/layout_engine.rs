//! Local WPS-baseline planner. Actual office/PDF rendering remains separately
//! verified; a prediction or a cache hit is never an actual-render certificate.
use crate::{ExportDocument, LayoutProgress, Result};
use math_bank_core::print_rules::PrintMetrics;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, sync::Mutex, time::Instant};

pub const LAYOUT_ENGINE_REVISION: &str = "print-profiles-17";
const CACHE_BYTES: usize = 64 * 1024 * 1024;
struct Entry { key: String, document: ExportDocument, report: Value, bytes: usize }
#[derive(Default)]
pub struct LayoutEngine { cache: Mutex<VecDeque<Entry>> }

impl LayoutEngine {
    pub fn layout(&self, document: &mut ExportDocument, metrics: &impl PrintMetrics,
        font_signature: Option<&str>, office: bool, progress: &mut dyn FnMut(LayoutProgress)) -> Result<Value> {
        let started = Instant::now();
        let key = font_signature.map(|fonts| {
            let mut hash = Sha256::new();
            for bytes in [
                LAYOUT_ENGINE_REVISION.as_bytes(),
                fonts.as_bytes(),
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
                *document = entry.document.clone();
                let mut report = entry.report.clone();
                cache.push_back(entry);
                report["layout_engine"]["cache_hit"] = true.into();
                report["layout_engine"]["layout_ms"] = started.elapsed().as_millis().into();
                progress(LayoutProgress { stage:"复用排版计算结果", percent:100, done:document.questions.len(), total:document.questions.len() });
                return Ok(report);
            }
        }
        let mut report = crate::page_fit::fit_print_pages_for_output_with_progress(document, metrics, office, progress);
        document.validate()?;
        report["layout_engine"] = json!({"name":"内置打印排版", "revision":LAYOUT_ENGINE_REVISION,
            "measurement":"DirectWrite/font metrics", "output_profile":if office{"word"}else{"native-pdf"},
            "estimated_geometry":true,"actual_render_verified":false,"cache_hit":false,
            "cache_enabled":key.is_some(),"layout_ms":started.elapsed().as_millis()});
        report["layout_audit"] = crate::page_fit::layout_audit(document, metrics);
        if let Some(key) = key {
            let bytes = document.estimated_bytes() + json_value_bytes(&report);
            if bytes <= CACHE_BYTES {
                let mut cache = self.cache.lock().unwrap_or_else(|e|e.into_inner());
                while !cache.is_empty() && (cache.len() >= 4 || cache.iter().map(|e|e.bytes).sum::<usize>() + bytes > CACHE_BYTES) { cache.pop_front(); }
                // Concurrent exports may have completed the same key meanwhile.
                if !cache.iter().any(|e|e.key==key) { cache.push_back(Entry {key, document:document.clone(), report:report.clone(), bytes}); }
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
