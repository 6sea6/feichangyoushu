use crate::CoreError;
use serde_json::{Value,json};
use crate::export_tree::{Node,Tree};
use super::{node,whitespace};
use regex::Regex;
use std::collections::{HashSet,HashMap,BTreeSet};

fn context(source:Tree,seen:&mut HashSet<String>,lead:&str,continuation:bool)->Vec<Tree>{
    let Tree::Element(mut current)=source else{return vec![source];};
    // A creator may explicitly mark a paraphrased classroom restatement. It
    // remains visible in classroom HTML; only later print pages omit it.
    if continuation && current.has_class("continuation-summary") && super::annotations::text_only(&current) { return vec![]; }
    // The original paragraph need not carry a continuation marker. Only an
    // explicitly marked later copy can be removed by this exact-content key.
    if current.tag=="p"&&super::annotations::text_only(&current){
        let key=format!("paragraph\0{}",current.children.iter().map(Tree::serialize).collect::<String>());
        if continuation&&current.has_class("continuation-context")&&seen.contains(&key){return vec![];}
        seen.insert(key);
    }
    if current.has_class("continuation-context") {
        let content=current.children.iter().map(Tree::serialize).collect::<String>();
        if continuation&&!content.is_empty()&&lead.starts_with(&content)||!seen.insert(current.serialize()){return vec![];}
    }
    let old=std::mem::take(&mut current.children);current.children=old.iter().cloned().flat_map(|child|context(child,seen,lead,continuation)).collect();
    if old!=current.children&&["p","div"].contains(&current.tag.as_str())&&current.children.iter().all(|child|matches!(child,Tree::Text(text) if text.chars().all(whitespace))){vec![]}else{vec![current.into()]}
}
fn bare_images(current:&mut Node,in_figure:bool,previous:&HashSet<String>,page:&mut HashSet<String>){
    let in_figure=in_figure||current.has_class("figure-group");let mut children=vec![];
    for mut child in std::mem::take(&mut current.children){if let Some(image)=child.element().filter(|node|node.tag=="img"&&!in_figure){let source=image.attr("src").unwrap_or("");page.insert(source.to_owned());if previous.contains(source)&&image.attr("data-print-repeat")!=Some("true"){continue;}}if let Some(child)=child.element_mut(){bare_images(child,in_figure,previous,page);}children.push(child);}current.children=children;
}
fn find<'a>(current:&'a Node,predicate:&impl Fn(&Node)->bool)->Option<&'a Node>{if predicate(current){return Some(current);}current.children.iter().filter_map(Tree::element).find_map(|child|find(child,predicate))}
fn figures(current:&mut Node,seen:&mut HashSet<(String,String)>){
    let mut children=vec![];
    for mut child in std::mem::take(&mut current.children){
        if let Some(group)=child.element().filter(|node|node.has_class("figure-group")){
            let image=find(group,&|node|node.tag=="img");let caption=find(group,&|node|node.has_class("figure-caption"));let key=(image.and_then(|image|image.attr("src")).unwrap_or("").to_owned(),caption.map(Node::text).unwrap_or_default());
            if seen.contains(&key)&&group.attr("data-print-repeat")!=Some("true")&&!group.has_class("anchored-figure"){continue;}seen.insert(key);
        }
        if let Some(child)=child.element_mut(){figures(child,seen);}children.push(child);
    }
    current.children=children;
}
// Only reuse an explicit, unambiguous caption already present in this question.
// Asset equality never invents numbering or merges distinct labelled diagrams.
fn caption_aliases(pages:&[Value],homepage:&Node)->HashMap<String,String>{
    fn collect(n:&Node,labels:&mut HashMap<String,BTreeSet<String>>){
        if n.has_class("figure-group") && !n.has_class("anchored-figure") && n.attr("data-print-repeat")!=Some("true") {
            if let (Some(image),Some(caption))=(find(n,&|n|n.tag=="img"),find(n,&|n|n.has_class("figure-caption"))) {
                let label=caption.text().trim().to_owned();
                if !label.is_empty(){labels.entry(image.attr("src").unwrap_or("").into()).or_default().insert(label);}
            }
        }
        for child in n.children.iter().filter_map(Tree::element){collect(child,labels);}
    }
    let mut labels=HashMap::new();
    collect(homepage,&mut labels);
    for p in &pages[1..]{collect(&crate::export_tree::parse(p["html"].as_str().unwrap_or("")),&mut labels);}
    labels.into_iter().filter_map(|(src,labels)|(labels.len()==1).then(||(src,labels.into_iter().next().unwrap()))).collect()
}
fn resolve_captions(n:&mut Node,aliases:&HashMap<String,String>){
    if n.has_class("figure-group") && !n.has_class("anchored-figure") && n.attr("data-print-repeat")!=Some("true") {
        let label=find(n,&|n|n.tag=="img").and_then(|i|i.attr("src")).and_then(|src|aliases.get(src));
        if let Some(label)=label && find(n,&|n|n.has_class("figure-caption")).is_none_or(|c|c.text().trim().is_empty()) {
            fn fill(n:&mut Node,label:&str)->bool{if n.has_class("figure-caption"){n.children=vec![Tree::Text(label.into())];return true;}n.children.iter_mut().filter_map(Tree::element_mut).any(|c|fill(c,label))}
            if !fill(n,label){n.children.push(node("div",&[("class","figure-caption")],vec![Tree::Text(label.clone())]).into());}
        }
    }
    for child in n.children.iter_mut().filter_map(Tree::element_mut){resolve_captions(child,aliases);}
}
// Short answer-entry instructions are a suffix of the prompt, not a separate
// reading paragraph. Restrict this to unformatted top-level prose; material,
// headings, explicit gaps, mathematical conditions and authored breaks stay.
fn join_reply_notes(root:&mut Node){
    fn inline(n:&Node)->bool{
        ["p","span","b","strong","i","em","u"].contains(&n.tag.as_str())
            &&n.children.iter().filter_map(Tree::element).all(inline)
    }
    fn prompt(n:&Node)->bool{
        !["img","svg","table","br"].contains(&n.tag.as_str())
            &&!["explicit-gap","page-break","anchored-figure","source-panel"].iter().any(|c|n.has_class(c))
            &&n.children.iter().filter_map(Tree::element).all(prompt)
    }
    static NOTE_PATTERN:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
    let pattern=NOTE_PATTERN.get_or_init(||Regex::new(r"^只(?:需|要)?(?:填(?:写)?|添(?:加)?|写(?:出)?)[\p{Han}0-9]+即可$").unwrap());
    let mut children=Vec::<Tree>::new();
    for child in std::mem::take(&mut root.children){
        let note=child.element().filter(|n|n.tag=="p"&&n.attrs.is_empty()&&inline(n)).is_some_and(|n|{
            let text=n.text();let text=text.trim();
            let inner=text.strip_prefix('（').and_then(|s|s.strip_suffix('）')).or_else(||text.strip_prefix('(').and_then(|s|s.strip_suffix(')')));
            inner.is_some_and(|s|s.chars().count()<=24&&pattern.is_match(s))
        });
        if note{
            let previous=children.iter().rposition(|c|!matches!(c,Tree::Text(t)if t.chars().all(whitespace)));
            if let Some(p)=previous.and_then(|i|children[i].element_mut()).filter(|p|p.tag=="p"&&p.attrs.is_empty()&&prompt(p)&&!p.text().trim().is_empty()){
                p.children.extend(child.element().unwrap().children.clone());continue;
            }
        }
        children.push(child);
    }
    root.children=children;
}
pub fn join_print_pages(pages:&[Value])->Result<Vec<Value>,CoreError>{
    if pages.is_empty(){return Ok(vec![]);}
    let mut total=0usize;
    let mut figure_keys=HashSet::new();
    for page in pages{
        let html=page["html"].as_str().ok_or_else(||CoreError::InvalidInput("打印页HTML不是文字".into()))?;
        total=total.checked_add(html.len()).filter(|n|*n<=64*1024*1024).ok_or_else(||CoreError::InvalidInput("打印页累计超过64MiB预算".into()))?;
    }
    fn anchored(node:&Node,seen:&mut HashSet<(String,String)>){
        if node.has_class("figure-group")&&node.has_class("anchored-figure"){
            let image=find(node,&|n|n.tag=="img");let caption=find(node,&|n|n.has_class("figure-caption"));
            seen.insert((image.and_then(|n|n.attr("src")).unwrap_or("").into(),caption.map(Node::text).unwrap_or_default()));
        }
        for child in node.children.iter().filter_map(Tree::element){anchored(child,seen);}
    }
    let homepage=crate::export_tree::parse(pages[0]["html"].as_str().unwrap());
    if pages[0]["html"].as_str().unwrap().contains("anchored-figure"){anchored(&homepage,&mut figure_keys);}
    for page in &pages[1..]{let html=page["html"].as_str().unwrap();if html.contains("anchored-figure"){anchored(&crate::export_tree::parse(html),&mut figure_keys);}}
    let aliases=caption_aliases(pages,&homepage);
    let mut leads=HashSet::new();let mut previous_images=HashSet::new();let mut contexts=HashSet::new();let mut combined=vec![];
    let score=first_score(&homepage);
    let mut first=homepage.clone();
    let mut homepage=Some(homepage);
    strip_repeated_score(&mut first,score.as_deref());
    let initial=find(&first,&|n|n.tag=="p").map(|p|p.children.iter().map(Tree::serialize).collect::<String>()).unwrap_or_default();
    static JOIN_PATTERNS:std::sync::OnceLock<(Regex,Regex)>=std::sync::OnceLock::new();
    let (task,continuation)=JOIN_PATTERNS.get_or_init(||(Regex::new(r"^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩])").unwrap(),Regex::new(r"^在(?:上一页的条件下|本题给定的条件下)[，：:]?").unwrap()));
    for (index,page) in pages.iter().enumerate(){
        let html=page["html"].as_str().unwrap();
        let mut root=homepage.take().unwrap_or_else(||crate::export_tree::parse(html));
        resolve_captions(&mut root,&aliases);
        if index>0 {strip_repeated_score(&mut root,score.as_deref());}
        root.children=std::mem::take(&mut root.children).into_iter().flat_map(|child|context(child,&mut contexts,&initial,index>0)).collect();
        let mut page_images=HashSet::new();bare_images(&mut root,false,&previous_images,&mut page_images);previous_images.extend(page_images);
        let mut prefix=vec![];
        for (position,child) in root.children.iter().enumerate(){if matches!(child,Tree::Text(text) if text.chars().all(whitespace)){continue;}if child.element().is_some_and(|node|node.tag=="p"){prefix.push(position);}else{break;}}
        let mut repeated=index>0;let mut removed=HashSet::new();
        for (position,child_index) in prefix.iter().enumerate(){
            let first=root.children[*child_index].element_mut().unwrap();if task.is_match(&first.text())||prefix.len()>1&&position==prefix.len()-1{repeated=false;}
            if index>0{for child in &mut first.children{if let Tree::Text(text)=child{*text=continuation.replace(text,"").replace("在上一页所作的图形中","在图中").replace("上一页图","图");}}}
            let token=leading_key(first,score.as_deref());
            if repeated&&(first.text().chars().all(whitespace)||leads.contains(&token)){removed.insert(*child_index);}else{repeated=false;}
        }
        for child_index in &prefix {leads.insert(leading_key(root.children[*child_index].element().unwrap(),score.as_deref()));}
        root.children=std::mem::take(&mut root.children).into_iter().enumerate().filter_map(|(index,child)|if removed.contains(&index){None}else{Some(child)}).collect();
        figures(&mut root,&mut figure_keys);
        // A classroom page boundary is never a paper-layout constraint.
        // Explicit material/figure anchors and page breaks remain in the tree;
        // free diagrams and all subtasks are arranged by the common print rules.
        combined.extend(root.children);
    }
    let mut merged=node("root",&[],combined);
    join_reply_notes(&mut merged);
    Ok(vec![json!({"id":pages[0].get("id").cloned().unwrap_or_else(||json!("print")),"html":merged.serialize()})])
}

fn leading_key(p:&Node,score:Option<&str>)->String{
    let mut root=node("root",&[],vec![p.clone().into()]);strip_repeated_score(&mut root,score);
    root.serialize().chars().filter(|c|!whitespace(*c)).collect()
}

fn score_pattern()->&'static Regex { static SCORE:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();SCORE.get_or_init(||Regex::new(r"^\s*[（(](?:本题满分|本小题(?:满分)?)\s*\d+(?:\.\d+)?\s*分[）)]\s*").unwrap()) }
fn first_score(root:&Node)->Option<String>{
    let p=root.children.iter().find(|c|!matches!(c,Tree::Text(t)if t.trim().is_empty()))?.element().filter(|n|n.tag=="p")?;
    score_pattern().find(&p.text()).map(|m|m.as_str().chars().filter(|c|!whitespace(*c)).map(|c|match c{'（'=>'(', '）'=>')', _=>c}).collect())
}
fn strip_repeated_score(root:&mut Node,score:Option<&str>){
    let Some(score)=score else{return;};
    // Only the leading paragraph's identical whole-question score is a page
    // header. Different scores and scores inside subsequent tasks are content.
    let Some(index)=root.children.iter().position(|c|!matches!(c,Tree::Text(t)if t.trim().is_empty()))else{return;};
    let Some(p)=root.children[index].element_mut().filter(|n|n.tag=="p")else{return;};
    let text=p.text();let Some(found)=score_pattern().find(&text)else{return;};
    let key:String=found.as_str().chars().filter(|c|!whitespace(*c)).map(|c|match c{'（'=>'(', '）'=>')', _=>c}).collect();
    if key!=score{return;}
    fn cut(n:&mut Node,remaining:&mut usize){for c in &mut n.children{match c{Tree::Text(t)=>{let count=t.chars().count().min(*remaining);*t=t.chars().skip(count).collect();*remaining-=count;},Tree::Element(n)=>cut(n,remaining)}}}
    cut(p,&mut text[..found.end()].chars().count());
    if p.text().trim().is_empty(){root.children.remove(index);}
}
#[cfg(test)]mod tests{
    #[test]fn marked_continuations_match_unmarked_original_subquestion_context(){
        use serde_json::json;
        let setup="<span>(2)</span>已知<math><mi>x</mi><mo>=</mo><mn>2</mn></math>.";
        let pages=vec![json!({"id":"a","html":format!("<p>公共条件.</p><p>{setup}</p>")}),json!({"id":"b","html":format!("<p class=\"continuation-context\">公共条件.</p><p class=\"continuation-context\">{setup}</p><p>(3)新问题.</p>")})];
        let old=pages.clone();let out=super::join_print_pages(&pages).unwrap();let html=out[0]["html"].as_str().unwrap();
        assert_eq!(pages,old);assert_eq!(html.matches(setup).count(),1);assert!(html.contains("(3)新问题"));
        for second in [format!("<p>{setup}</p>"),format!("<p class=\"continuation-context\">{}</p>",setup.replace("<mn>2</mn>","<mn>3</mn>"))]{
            let result=super::join_print_pages(&[pages[0].clone(),json!({"html":second})]).unwrap();assert!(result[0]["html"].as_str().unwrap().contains(&second));
        }
    }
    #[test]fn short_reply_notes_continue_the_prompt_with_formatting_and_identity_preserved(){
        use serde_json::json;
        for note in ["（只添一种情况即可）","(只需填写1种情况即可)","（只写出一个条件即可）","（只填写<b>一种</b>情况即可）"]{
            let pages=vec![json!({"id":"unrelated-source","html":format!("<p>请添加一个条件，使结论成立.</p>\n<p>{note}</p>")})];
            let old=pages.clone();let out=super::join_print_pages(&pages).unwrap();
            assert_eq!(old,pages);assert_eq!(out[0]["id"],"unrelated-source");
            let html=out[0]["html"].as_str().unwrap();assert_eq!(html.matches("<p>").count(),1);assert!(!html.contains("<br"));
            assert!(html.contains(&format!("成立.{note}</p>")));
            assert_eq!(out,super::join_print_pages(&out).unwrap());
        }
    }
    #[test]fn reply_notes_do_not_cross_structural_boundaries_or_consume_other_parentheses(){
        use serde_json::json;
        for html in [
            "<p>条件.</p><p>（提示：连接辅助线）</p>",
            "<p>条件.</p><p>（只填写AB＝CD即可）</p>",
            "<p>条件.</p><p>（只填写一种情况即可)</p>",
            "<p>条件.</p><p>（只填写<br>一种情况即可）</p>",
            "<p>条件.</p><p style=\"text-align:center\">（只填写一种情况即可）</p>",
            "<p style=\"break-after:page\">条件.</p><p>（只填写一种情况即可）</p>",
            "<p>条件.</p><div class=\"page-break\"></div><p>（只填写一种情况即可）</p>",
            "<p>条件.</p><p class=\"explicit-gap\"></p><p>（只填写一种情况即可）</p>",
            "<p>条件.<img src=\"/assets/a.png\"></p><p>（只填写一种情况即可）</p>",
            "<table><tr><td><p>条件.</p><p>（只填写一种情况即可）</p></td></tr></table>",
        ]{
            let out=super::join_print_pages(&[json!({"html":html})]).unwrap();
            assert_eq!(crate::export_tree::parse(out[0]["html"].as_str().unwrap()),crate::export_tree::parse(html),"{html}");
        }
    }
    #[test]fn missing_captions_alias_only_unambiguous_explicit_labels(){
        use serde_json::json;
        let group=|label:&str,extra:&str|format!("<div class=\"figure-group {extra}\"><img src=\"/assets/shared.png\">{}</div>",if label.is_empty(){String::new()}else{format!("<div class=\"figure-caption\">{label}</div>")});
        for labels in [["","图2"],["图2",""]]{
            let pages=labels.iter().enumerate().map(|(i,l)|json!({"id":i.to_string(),"html":format!("<p>（{}）条件.</p>{}",i+1,group(l,""))})).collect::<Vec<_>>();
            let out=super::join_print_pages(&pages).unwrap();let s=out[0]["html"].as_str().unwrap();assert_eq!(s.matches("<img").count(),1);assert_eq!(s.matches("图2").count(),1);
        }
        for (second,extra,count) in [("图3","",2),("","anchored-figure",2),("","",1)]{
            let out=super::join_print_pages(&[json!({"html":group("图2","")}),json!({"html":group(second,extra)})]).unwrap();assert_eq!(out[0]["html"].as_str().unwrap().matches("<img").count(),count);
        }
        let explicit=group("","").replace("class=\"figure-group ","data-print-repeat=\"true\" class=\"figure-group ");
        let out=super::join_print_pages(&[json!({"html":group("图2","")}),json!({"html":explicit})]).unwrap();assert_eq!(out[0]["html"].as_str().unwrap().matches("<img").count(),2);
    }
    #[test]fn score_headers_do_not_consume_explicit_gaps_or_scores_after_tables(){
        let mut root=crate::export_tree::parse("<p>（本小题12分）</p><p class=\"explicit-gap\"></p><p>(2)新条件.</p>");
        super::strip_repeated_score(&mut root,Some("(本小题12分)"));assert!(root.serialize().contains("class=\"explicit-gap\""));
        let source="<table><tr><td>材料</td></tr></table><p>（本小题12分）内部小问.</p>";
        let mut root=crate::export_tree::parse(source);super::strip_repeated_score(&mut root,Some("(本小题12分)"));assert_eq!(root.serialize(),source);
    }
    #[test]fn continuations_keep_subtasks_and_deduplicate_only_matching_context_and_figures(){
        let vectors:serde_json::Value=serde_json::from_str(include_str!("../../tests/fixtures/python-print-content.json")).unwrap();
        fn semantic(source:&str)->(String,Vec<String>){
            fn images(n:&crate::export_tree::Node,out:&mut Vec<String>){if n.tag=="img"{out.push(n.attr("src").unwrap_or("").into());}for child in n.children.iter().filter_map(crate::export_tree::Tree::element){images(child,out);}}
            fn prose(n:&crate::export_tree::Node)->String{if n.has_class("figure-group"){return String::new();}n.children.iter().map(|c|match c{crate::export_tree::Tree::Text(t)=>t.clone(),crate::export_tree::Tree::Element(n)=>prose(n)}).collect()}
            let root=crate::export_tree::parse(source);let mut pictures=vec![];images(&root,&mut pictures);(prose(&root),pictures)
        }
        for case in vectors["joined"].as_array().unwrap(){
            let actual=super::join_print_pages(case["pages"].as_array().unwrap()).unwrap();
            assert_eq!(actual[0]["id"],case["expected"][0]["id"]);
            assert_eq!(semantic(actual[0]["html"].as_str().unwrap()),semantic(case["expected"][0]["html"].as_str().unwrap()));
        }
    }
}
