//! Shared physical print rules. All font/image measurements are explicit inputs.
use crate::export_tree::Node;
pub mod math_structure;
pub mod calculation_layout;
pub mod figure_size;
pub mod figure_flow;
pub mod short_figure_rows;
pub mod answer_space;
pub mod table_layout;

pub const PT_MM:f64=25.4/72.0;
pub const FONT_PT:f64=10.5;
pub const PAGE_WIDTH_MM:f64=175.0;
pub const LINE_MM:f64=5.5;
/// A renderer supplies bounded, cached measurements using its embedded fonts.
/// None means unknown geometry; the core never consults system fonts or files.
pub trait PrintMetrics {
    fn text_width_pt(&self,text:&str,font_pt:f64)->Option<f64>;
    /// Natural font line box before the document's 1.2 spacing multiplier.
    /// Unknown vertical metrics must not earn page-fit space credit.
    fn text_height_pt(&self,_text:&str,_font_pt:f64)->Option<f64>{None}
    /// Upper bound for readers with additional baseline leading.
    fn text_height_with_baseline_pt(&self,text:&str,font_pt:f64)->Option<f64>{self.text_height_pt(text,font_pt)}
    fn math_size_pt(&self,node:&Node,font_pt:f64)->Option<(f64,f64)>;
    fn image_size_px(&self,source:&str)->Option<(f64,f64)>;
}

/// Per-export measurements with bounded entry count and total key bytes.
#[derive(Clone,Copy)]enum MetricValue{Width(Option<f64>),Size(Option<(f64,f64)>)}
#[derive(Default)]struct MetricCache{entries:std::collections::VecDeque<(String,MetricValue)>,key_bytes:usize}
pub struct CachedMetrics<M>{inner:M,max_entries:usize,max_bytes:usize,cache:std::cell::RefCell<MetricCache>}
impl<M> CachedMetrics<M>{
 pub fn new(inner:M,max_entries:usize,max_bytes:usize)->Self{Self{inner,max_entries,max_bytes,cache:std::cell::RefCell::default()}}
 fn measured(&self,key:String,measure:impl FnOnce()->MetricValue)->MetricValue{
  let found={self.cache.borrow().entries.iter().find(|(old,_)|old==&key).map(|(_,value)|*value)};if let Some(value)=found{return value}
  let value=measure();if self.max_entries==0||key.len()>self.max_bytes{return value}
  let mut cache=self.cache.borrow_mut();while !cache.entries.is_empty()&&(cache.entries.len()>=self.max_entries||cache.key_bytes+key.len()>self.max_bytes){let(key,_)=cache.entries.pop_front().unwrap();cache.key_bytes-=key.len();}cache.key_bytes+=key.len();cache.entries.push_back((key,value));value
 }
}
impl<M:PrintMetrics> PrintMetrics for CachedMetrics<M>{
 fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("t:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_width_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn text_height_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("h:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_height_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn text_height_with_baseline_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("H:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_height_with_baseline_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{match self.measured(format!("m:{:x}:{}",font.to_bits(),node.serialize()),||MetricValue::Size(self.inner.math_size_pt(node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}}
 fn image_size_px(&self,source:&str)->Option<(f64,f64)>{match self.measured(format!("i:{source}"),||MetricValue::Size(self.inner.image_size_px(source))){MetricValue::Size(value)=>value,_=>unreachable!()}}
}
#[cfg(test)]mod tests{
 use super::*;use std::cell::Cell;
 struct Counting{calls:Cell<usize>}
 impl PrintMetrics for Counting{fn text_width_pt(&self,text:&str,_font:f64)->Option<f64>{self.calls.set(self.calls.get()+1);if text=="unknown"{None}else{Some(text.len()as f64)}}fn math_size_pt(&self,_node:&Node,_font:f64)->Option<(f64,f64)>{None}fn image_size_px(&self,_source:&str)->Option<(f64,f64)>{None}}
 #[test]fn metric_cache_reuses_unknown_values_and_evicts_within_bounds(){let cache=CachedMetrics::new(Counting{calls:Cell::new(0)},2,64);assert_eq!(cache.text_width_pt("unknown",10.5),None);assert_eq!(cache.text_width_pt("unknown",10.5),None);assert_eq!(cache.inner.calls.get(),1);cache.text_width_pt("a",10.5);cache.text_width_pt("b",10.5);cache.text_width_pt("unknown",10.5);assert_eq!(cache.inner.calls.get(),4);cache.text_width_pt(&"x".repeat(100),10.5);cache.text_width_pt(&"x".repeat(100),10.5);assert_eq!(cache.inner.calls.get(),6);}
}
