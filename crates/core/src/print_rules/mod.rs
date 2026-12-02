//! Shared physical print rules. All font/image measurements are explicit inputs.
use crate::export_tree::Node;
pub mod math_structure;
pub mod calculation_layout;
pub mod figure_size;
pub mod figure_flow;
pub mod short_figure_rows;
pub mod answer_space;
pub mod table_layout;
mod subquestions;

pub const PT_MM:f64=25.4/72.0;
pub const FONT_PT:f64=10.5;
pub const PAGE_WIDTH_MM:f64=175.0;
pub const LINE_MM:f64=5.5;
/// Geometry shared by semantic figure preparation and the renderer.
#[derive(Clone, Copy)]
pub struct FigureArea {
    pub line_height_mm: f64,
    pub width_mm: f64,
    pub side_gap_mm: f64,
    pub min_side_prose_mm: f64,
    pub min_solution_prose_mm: f64,
}

impl Default for FigureArea {
    fn default() -> Self {
        Self {
            line_height_mm: LINE_MM,
            width_mm: PAGE_WIDTH_MM,
            side_gap_mm: figure_size::FIGURE_TEXT_GAP_MM,
            min_side_prose_mm: figure_size::MIN_TEXT_WIDTH_MM,
            min_solution_prose_mm: figure_size::SOLUTION_TEXT_WIDTH_MM,
        }
    }
}

/// A renderer supplies bounded, cached measurements using its embedded fonts.
/// None means unknown geometry; the core never consults system fonts or files.
pub trait PrintMetrics {
    fn text_width_pt(&self,text:&str,font_pt:f64)->Option<f64>;
    fn styled_text_width_pt(&self,text:&str,font_pt:f64,_bold:bool,_italic:bool)->Option<f64>{self.text_width_pt(text,font_pt)}
    fn char_width_pt(&self,ch:char,font_pt:f64,bold:bool,italic:bool)->Option<f64>{
        let mut buf=[0u8;4];
        self.styled_text_width_pt(ch.encode_utf8(&mut buf),font_pt,bold,italic)
    }
    /// Natural font line box before the document's 1.2 spacing multiplier.
    /// Unknown vertical metrics must not earn page-fit space credit.
    fn text_height_pt(&self,_text:&str,_font_pt:f64)->Option<f64>{None}
    /// Upper bound for readers with additional baseline leading.
    fn text_height_with_baseline_pt(&self,text:&str,font_pt:f64)->Option<f64>{self.text_height_pt(text,font_pt)}
    fn char_height_pt(&self,ch:char,font_pt:f64,conservative:bool)->Option<f64>{
        let mut buf=[0u8;4];
        let s=ch.encode_utf8(&mut buf);
        if conservative{self.text_height_with_baseline_pt(s,font_pt)}else{self.text_height_pt(s,font_pt)}
    }
    fn math_size_pt(&self,node:&Node,font_pt:f64)->Option<(f64,f64)>;
    fn office_math_size_pt(&self,node:&Node,font_pt:f64)->Option<(f64,f64)>{self.math_size_pt(node,font_pt)}
    /// Emitted inline Office run, after conservative layout selection.
    fn office_inline_math_size_pt(&self,node:&Node,font_pt:f64)->Option<(f64,f64)>{self.office_math_size_pt(node,font_pt)}
    fn math_ast_size_pt(&self,_ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font_pt:f64)->Option<(f64,f64)>{
        let node=build_node()?;self.math_size_pt(&node,font_pt)
    }
    fn office_math_ast_size_pt(&self,_ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font_pt:f64)->Option<(f64,f64)>{
        let node=build_node()?;self.office_math_size_pt(&node,font_pt)
    }
    fn office_inline_math_ast_size_pt(&self,_ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font_pt:f64)->Option<(f64,f64)>{
        let node=build_node()?;self.office_inline_math_size_pt(&node,font_pt)
    }
    fn image_size_px(&self,source:&str)->Option<(f64,f64)>;
}

/// Per-export measurements with bounded entry count and total key bytes.
#[derive(Clone,Copy)]enum MetricValue{Width(Option<f64>),Size(Option<(f64,f64)>)}
#[derive(Default)]struct MetricCache{entries:std::collections::HashMap<String,MetricValue>,order:std::collections::VecDeque<String>,key_bytes:usize}
pub struct CachedMetrics<M>{inner:M,max_entries:usize,max_bytes:usize,cache:std::cell::RefCell<MetricCache>}
impl<M> CachedMetrics<M>{
 pub fn new(inner:M,max_entries:usize,max_bytes:usize)->Self{Self{inner,max_entries,max_bytes,cache:std::cell::RefCell::default()}}
 fn measured(&self,key:String,measure:impl FnOnce()->MetricValue)->MetricValue{
  let found={self.cache.borrow().entries.get(&key).copied()};if let Some(value)=found{return value}
  let value=measure();let key_bytes=key.len().saturating_mul(2);if self.max_entries==0||key_bytes>self.max_bytes{return value}
  let mut cache=self.cache.borrow_mut();while !cache.entries.is_empty()&&(cache.entries.len()>=self.max_entries||cache.key_bytes+key_bytes>self.max_bytes){let old=cache.order.pop_front().unwrap();cache.key_bytes-=old.len()*2;cache.entries.remove(&old);}cache.key_bytes+=key_bytes;cache.order.push_back(key.clone());cache.entries.insert(key,value);value
 }
}
impl<M:PrintMetrics> PrintMetrics for CachedMetrics<M>{
 fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("t:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_width_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn styled_text_width_pt(&self,text:&str,font:f64,bold:bool,italic:bool)->Option<f64>{match self.measured(format!("s:{bold}:{italic}:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.styled_text_width_pt(text,font,bold,italic))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn char_width_pt(&self,ch:char,font:f64,bold:bool,italic:bool)->Option<f64>{
  match self.measured(format!("c:{bold}:{italic}:{:x}:{ch}",font.to_bits()),||MetricValue::Width(self.inner.char_width_pt(ch,font,bold,italic))){MetricValue::Width(value)=>value,_=>unreachable!()}
 }
 fn text_height_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("h:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_height_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn text_height_with_baseline_pt(&self,text:&str,font:f64)->Option<f64>{match self.measured(format!("H:{:x}:{text}",font.to_bits()),||MetricValue::Width(self.inner.text_height_with_baseline_pt(text,font))){MetricValue::Width(value)=>value,_=>unreachable!()}}
 fn char_height_pt(&self,ch:char,font:f64,conservative:bool)->Option<f64>{
  match self.measured(format!("k:{conservative}:{:x}:{ch}",font.to_bits()),||MetricValue::Width(self.inner.char_height_pt(ch,font,conservative))){MetricValue::Width(value)=>value,_=>unreachable!()}
 }
 fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{match self.measured(format!("m:{:x}:{}",font.to_bits(),node.serialize()),||MetricValue::Size(self.inner.math_size_pt(node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}}
 fn office_math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{match self.measured(format!("M:{:x}:{}",font.to_bits(),node.serialize()),||MetricValue::Size(self.inner.office_math_size_pt(node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}}
 fn office_inline_math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{match self.measured(format!("I:{:x}:{}",font.to_bits(),node.serialize()),||MetricValue::Size(self.inner.office_inline_math_size_pt(node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}}
 fn math_ast_size_pt(&self,ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font:f64)->Option<(f64,f64)>{
  match self.measured(format!("ma:{:x}:{ast_hash:x}",font.to_bits()),||MetricValue::Size(self.inner.math_ast_size_pt(ast_hash,build_node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}
 }
 fn office_math_ast_size_pt(&self,ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font:f64)->Option<(f64,f64)>{
  match self.measured(format!("Ma:{:x}:{ast_hash:x}",font.to_bits()),||MetricValue::Size(self.inner.office_math_ast_size_pt(ast_hash,build_node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}
 }
 fn office_inline_math_ast_size_pt(&self,ast_hash:u64,build_node:&mut dyn FnMut()->Option<Node>,font:f64)->Option<(f64,f64)>{
  match self.measured(format!("Ia:{:x}:{ast_hash:x}",font.to_bits()),||MetricValue::Size(self.inner.office_inline_math_ast_size_pt(ast_hash,build_node,font))){MetricValue::Size(value)=>value,_=>unreachable!()}
 }
 fn image_size_px(&self,source:&str)->Option<(f64,f64)>{match self.measured(format!("i:{source}"),||MetricValue::Size(self.inner.image_size_px(source))){MetricValue::Size(value)=>value,_=>unreachable!()}}
}
#[cfg(test)]mod tests{
 use super::*;use std::cell::Cell;
 struct Counting{calls:Cell<usize>}
 impl PrintMetrics for Counting{fn text_width_pt(&self,text:&str,_font:f64)->Option<f64>{self.calls.set(self.calls.get()+1);if text=="unknown"{None}else{Some(text.len()as f64)}}fn math_size_pt(&self,_node:&Node,_font:f64)->Option<(f64,f64)>{None}fn image_size_px(&self,_source:&str)->Option<(f64,f64)>{None}}
 #[test]fn metric_cache_reuses_unknown_values_and_evicts_within_bounds(){let cache=CachedMetrics::new(Counting{calls:Cell::new(0)},2,64);assert_eq!(cache.text_width_pt("unknown",10.5),None);assert_eq!(cache.text_width_pt("unknown",10.5),None);assert_eq!(cache.inner.calls.get(),1);cache.text_width_pt("a",10.5);cache.text_width_pt("b",10.5);cache.text_width_pt("unknown",10.5);assert_eq!(cache.inner.calls.get(),4);cache.text_width_pt(&"x".repeat(100),10.5);cache.text_width_pt(&"x".repeat(100),10.5);assert_eq!(cache.inner.calls.get(),6);}
 #[test]fn styled_metric_cache_keeps_each_face_and_font_size_separate(){
  struct Face(Cell<usize>);
  impl PrintMetrics for Face{
   fn text_width_pt(&self,_:&str,font:f64)->Option<f64>{self.0.set(self.0.get()+1);Some(font)}
   fn styled_text_width_pt(&self,_:&str,font:f64,bold:bool,italic:bool)->Option<f64>{self.0.set(self.0.get()+1);Some(font+f64::from(u8::from(bold))*2.+f64::from(u8::from(italic)))}
   fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}
   fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
  }
  let cache=CachedMetrics::new(Face(Cell::new(0)),16,1024);
  for _ in 0..2{for font in [10.5,12.]{for bold in [false,true]{for italic in [false,true]{assert_eq!(cache.styled_text_width_pt("AB",font,bold,italic),Some(font+f64::from(u8::from(bold))*2.+f64::from(u8::from(italic))));}}}}
  assert_eq!(cache.inner.0.get(),8);
  assert_eq!(cache.text_width_pt("AB",10.5),Some(10.5));assert_eq!(cache.inner.0.get(),9);
  let legacy=Counting{calls:Cell::new(0)};assert_eq!(legacy.styled_text_width_pt("AB",10.5,true,true),Some(2.));
 }
}
