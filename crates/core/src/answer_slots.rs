//! Semantic answer spaces. Source evidence and mathematical triangles are not edited.
use crate::export_tree::{self, Node, Tree, BLOCK_TAGS, SKIP_TAGS};
use crate::{CoreError, print_rules::{FONT_PT, PT_MM}};
use serde_json::Value;

const OBJECT: char = '\u{fffc}';
const BLANK: char = '\u{fff1}';
pub const PAREN_WIDTH_MM: f64 = 2. * FONT_PT * PT_MM;

pub fn enabled(settings: &Value) -> Result<bool, CoreError> {
    match settings.get("answer_placeholder") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        _ => Err(CoreError::InvalidInput("答题占位设置必须为布尔值".into())),
    }
}

fn excluded(n: &Node) -> bool {
    SKIP_TAGS.contains(&n.tag.as_str()) || ["svg", "img", "pre", "code"].contains(&n.tag.as_str())
}
fn punctuation(n: &Node) -> bool {
    n.tag == "math" && n.text().trim().chars().count() == 1 && "()（）".contains(n.text().trim())
}
fn visible(t: &Tree) -> Vec<char> {
    match t {
        Tree::Text(text) => text.chars().collect(),
        Tree::Element(n) if punctuation(n) => n.text().trim().chars().collect(),
        Tree::Element(n) if n.has_class("blank") => vec![BLANK],
        Tree::Element(n) if n.has_class("answer-parentheses") || excluded(n)
            || BLOCK_TAGS.contains(&n.tag.as_str()) || n.tag == "math" && !punctuation(n) => vec![OBJECT],
        Tree::Element(n) => n.children.iter().flat_map(visible).collect(),
    }
}
fn section(t: &Tree, from: usize, to: usize) -> Option<Tree> {
    let size = visible(t).len();
    if from >= to || from >= size { return None; }
    if from == 0 && to >= size { return Some(t.clone()); }
    match t {
        Tree::Text(text) => Some(Tree::Text(text.chars().skip(from).take(to-from).collect())),
        Tree::Element(n) => {
            let mut copy = n.clone(); copy.children = sections(&n.children, from, to);
            Some(copy.into())
        }
    }
}
fn sections(trees: &[Tree], from: usize, to: usize) -> Vec<Tree> {
    let mut offset = 0; let mut out = vec![];
    for t in trees {
        let size = visible(t).len();
        if offset < to && offset + size > from {
            if let Some(part) = section(t, from.saturating_sub(offset), to.saturating_sub(offset).min(size)) { out.push(part); }
        }
        offset += size;
    }
    out
}
pub fn width_mm(n: &Node) -> Option<f64> {
    if let Some(width) = n.attr("data-blank-width-mm").and_then(|v| v.parse::<f64>().ok()).filter(|v|v.is_finite() && *v>0.) { return Some(width); }
    for rule in n.attr("style").unwrap_or("").split(';') {
        let Some((key,value))=rule.split_once(':') else {continue};
        if !["width","min-width"].contains(&key.trim()) {continue;}
        let value=value.trim();
        for (suffix,factor) in [("mm",1.),("cm",10.),("px",25.4/96.),("pt",PT_MM),("em",FONT_PT*PT_MM),("ch",FONT_PT*PT_MM*0.5)] {
            if let Some(number)=value.strip_suffix(suffix).and_then(|v|v.trim().parse::<f64>().ok()).filter(|v|v.is_finite()&&*v>0.) {return Some(number*factor);}
        }
    }
    None
}
fn blank(width: f64) -> Tree {
    let mut n=Node::new("span");n.set_attr("class","blank");n.set_attr("data-blank-width-mm",width.to_string());n.into()
}
fn detach_open(n:&Node)->Option<(Node,Node)> {
    if !["math","mrow","mstyle"].contains(&n.tag.as_str()){return None;}
    let index=n.children.iter().rposition(|t|!matches!(t,Tree::Text(s)if s.trim().is_empty()))?;
    let last=n.children[index].element()?;let mut prefix=n.clone();
    if last.tag=="mo"&&["(","（"].contains(&last.text().as_str()) {
        prefix.children.remove(index);Some((prefix,last.clone()))
    }else{
        let (part,fence)=detach_open(last)?;prefix.children[index]=part.into();Some((prefix,fence))
    }
}
pub(crate) fn visit(n: &mut Node) {
    if excluded(n) || n.tag=="math" {return;}
    if n.has_class("blank") {
        let text=n.text();
        if text.chars().all(|c|c.is_whitespace()||"_＿▲".contains(c)) {
            let count=text.chars().filter(|c|"_＿".contains(*c)).count();
            if count>0&&!n.has_attr("data-blank-width-em") {
                let em=text.chars().map(|c|if c=='_'{0.5}else if c=='＿'{1.}else{0.}).sum::<f64>();
                n.set_attr("data-blank-width-em",em.to_string());
            }
            let width=width_mm(n).unwrap_or((count as f64*FONT_PT*PT_MM*0.5).max(16.));
            n.set_attr("data-blank-width-mm",width.to_string());n.children.clear();
        }
        return;
    }
    if n.has_class("answer-parentheses") {
        let text=n.text();let chars:Vec<_>=text.chars().collect();
        if chars.len()>=2 && "(（".contains(chars[0]) && ")）".contains(*chars.last().unwrap())
            && chars[1..chars.len()-1].iter().all(|c|c.is_whitespace()||*c=='▲') {
            n.children=vec![Tree::Text(format!("{}　　{}",chars[0],chars.last().unwrap()))];
        }
        return;
    }
    // Some transcripts put the answer's opening fence at the end of the
    // preceding MathML expression. Split only the explicit ▲ boundary.
    let mut children=vec![];
    for (index,child) in n.children.iter().enumerate(){
        let follows=n.children[index+1..].iter().flat_map(visible).find(|c|!c.is_whitespace())==Some('▲');
        if follows && let Some(math)=child.element().filter(|m|m.tag=="math")
            && let Some((prefix,fence))=detach_open(math) && !prefix.text().trim().is_empty() {
            let mut opening=math.clone();opening.children=vec![fence.into()];children.push(prefix.into());children.push(opening.into());
        }else{children.push(child.clone());}
    }
    n.children=children;
    for child in n.children.iter_mut().filter_map(Tree::element_mut) {visit(child);}
    let chars: Vec<char>=n.children.iter().flat_map(visible).collect();
    let mut replacements=vec![];let mut i=0;
    while i<chars.len() {
        let start=i;
        if chars[i]==BLANK {
            i+=1;while i<chars.len()&&chars[i].is_whitespace(){i+=1;}
            if chars.get(i)==Some(&'▲') {replacements.push((start,i+1,sections(&n.children,start,start+1)));i+=1;}
            continue;
        }
        if "_＿".contains(chars[i]) {
            i+=1;while i<chars.len()&&"_＿".contains(chars[i]){i+=1;}
            if i-start>=3 {
                let end=i;while i<chars.len()&&chars[i].is_whitespace(){i+=1;}
                if chars.get(i)==Some(&'▲'){i+=1;}else{i=end;}
                let em=chars[start..end].iter().map(|c|if *c=='＿'{1.}else{0.5}).sum::<f64>();
                let mut slot=blank((em*FONT_PT*PT_MM).max(16.));slot.element_mut().unwrap().set_attr("data-blank-width-em",em.to_string());
                replacements.push((start,i,vec![slot]));
            }
            continue;
        }
        if "(（".contains(chars[i]) {
            let close=if chars[i]=='(' {')'}else{'）'};let mut end=i+1;let mut markers=0;
            while end<chars.len()&&(chars[end].is_whitespace()||chars[end]=='▲') {if chars[end]=='▲'{markers+=1;}end+=1;}
            let function= i>0 && (chars[i-1].is_ascii_alphanumeric()||chars[i-1]==OBJECT);
            let fullwidth_spaced = chars[i] == '（' && end > i + 1;
            if chars.get(end)==Some(&close) && markers<=1 && (!function||markers==1||fullwidth_spaced) {
                let mut slot=Node::new("span");slot.set_attr("class","answer-parentheses");
                slot.set_attr("data-blank-width-mm",PAREN_WIDTH_MM.to_string());
                slot.children.push(Tree::Text(format!("{}　　{}",chars[i],close)));
                replacements.push((start,end+1,vec![slot.into()]));i=end+1;continue;
            }
        }
        i+=1;
    }
    if !replacements.is_empty() {
        let mut out=vec![];let mut at=0;
        for (start,end,replacement) in replacements {out.extend(sections(&n.children,at,start));out.extend(replacement);at=end;}
        out.extend(sections(&n.children,at,chars.len()));n.children=out;
    }
}

#[derive(Debug,Clone)]
pub struct NormalizedSlots {pub html:String,pub removed_markers:usize,pub remaining_markers:usize}
pub fn normalize_html(source: &str) -> NormalizedSlots {
    let mut root=export_tree::parse(source);let before=root.clone();visit(&mut root);
    let html=if root==before {source.to_owned()}else{root.serialize()};
    let remaining_markers=html.matches('▲').count();
    NormalizedSlots{removed_markers:source.matches('▲').count().saturating_sub(remaining_markers),remaining_markers,html}
}

pub fn normalized_pages(pages: &Value) -> Value {
    let mut pages=pages.clone();
    if let Some(pages)=pages.as_array_mut() {for page in pages {if let Some(html)=page.get_mut("html") {if let Some(source)=html.as_str(){*html=normalize_html(source).html.into();}}}}
    pages
}
pub fn normalize_body(question: &mut Value) {
    if question.get("pages").is_some_and(Value::is_array) {question["pages"]=normalized_pages(&question["pages"]);}
    if let Some(html)=question["stem_html"].as_str(){question["stem_html"]=normalize_html(html).html.into();}
}
pub fn prepare_tree(root:&mut Node,on:bool,metrics:&impl crate::print_rules::PrintMetrics) {
    if excluded(root)||root.tag=="math"{return;}
    if root.has_class("blank")||root.has_class("answer-parentheses") {
        let marker=if on{metrics.text_width_pt("▲",FONT_PT).unwrap_or(FONT_PT)*PT_MM}else{0.};
        root.attrs.retain(|(key,_)|key!="data-marker-width-mm");
        if marker>0.{root.set_attr("data-marker-width-mm",marker.to_string());}
        if root.has_class("answer-parentheses") {
            let text=root.text();let fences=format!("{}{}",text.chars().next().unwrap_or('('),text.chars().last().unwrap_or(')'));
            let width=metrics.text_width_pt(&fences,FONT_PT).unwrap_or(FONT_PT)*PT_MM;
            root.set_attr("data-fence-width-mm",width.to_string());
        }
        return;
    }
    for n in root.children.iter_mut().filter_map(Tree::element_mut){prepare_tree(n,on,metrics);}
}

#[cfg(test)]
mod tests {
    use super::normalize_html;

    #[test]
    fn fullwidth_spaced_parentheses_after_math_normalize_without_affecting_function_calls() {
        let choice_eq = r#"<p>计算：<math><mrow><msup><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>2</mn><mi>y</mi><mo>)</mo></mrow><mn>2</mn></msup><mo>=</mo></mrow></math>（　　）</p>"#;
        let out_eq = normalize_html(choice_eq).html;
        assert!(out_eq.contains("class=\"answer-parentheses\""), "{out_eq}");

        let choice_tri = r#"<p>与 <math><mrow><mi>△</mi><mi>D</mi><mi>E</mi><mi>F</mi></mrow></math>（　　）.</p>"#;
        let out_tri = normalize_html(choice_tri).html;
        assert!(out_tri.contains("class=\"answer-parentheses\""), "{out_tri}");

        // ASCII function calls and empty full-width parens without spaces remain untouched.
        for untouched in [
            "<p>已知函数 f()=1.</p>",
            "<p>已知 <math><mi>f</mi></math>()=1.</p>",
            "<p>已知 <math><mi>f</mi></math>（）=1.</p>",
        ] {
            let out = normalize_html(untouched).html;
            assert!(!out.contains("answer-parentheses"), "Should not convert: {out}");
        }
    }
}
