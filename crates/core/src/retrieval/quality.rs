//! Deterministic authoring gates, not a mathematical proof checker. Bind every
//! usable draft to all source pages; ambiguous mathematics still needs human review.
use super::{Profile, invalid};
use crate::{CoreError, export_tree::{self,Node,Tree}};
use regex::Regex;
use serde_json::Value;
use std::{collections::{BTreeMap,BTreeSet},sync::LazyLock};

/// Read mathematics as mathematics, not as concatenated XML text nodes. This is
/// shared by authoring exports and gates; original HTML is never rewritten.
pub fn semantic_text(html:&str)->String { render(&export_tree::parse(html),false) }

fn render(n:&Node, prose_only:bool)->String {
    if export_tree::SKIP_TAGS.contains(&n.tag.as_str()) || matches!(n.tag.as_str(),"img"|"svg") {return String::new();}
    if prose_only && ["options","choices","option","choice","figure-caption"].iter().any(|c|n.has_class(c)){return String::new();}
    if prose_only && (matches!(n.tag.as_str(),"math"|"sup"|"sub") || n.has_class("fraction")) {return "~".into();}
    let children=||n.children.iter().map(|t|match t{Tree::Text(t)=>t.clone(),Tree::Element(n)=>render(n,prose_only)}).collect::<String>();
    if !prose_only {
        let c=n.children.iter().filter_map(Tree::element).map(|n|render(n,false)).collect::<Vec<_>>();
        if n.has_class("fraction") && c.len()==2 { return format!("({})/({})",c[0],c[1]); }
        match n.tag.as_str(){
            "sup"=>return format!("^({})",children()),
            "sub"=>return format!("_{}",children()),
            "msqrt"=>return format!("√({})",children()),
            // Presentation MathML often attaches the exponent to a closing
            // fence. Adding another pair of parentheses would invent "()".
            "msup" if c.len()==2 && matches!(c[0].as_str(),")"|"）"|"]"|"}")=>return format!("{}^({})",c[0],c[1]),
            "msup" if c.len()==2=>return format!("({})^({})",c[0],c[1]),
            "mfrac" if c.len()==2=>return format!("({})/({})",c[0],c[1]),
            "msub" if c.len()==2=>return format!("{}_{}",c[0],c[1]),
            "mfenced"=>return format!("{}{}{}",n.attr("open").unwrap_or("("),c.join(n.attr("separators").unwrap_or(",")),n.attr("close").unwrap_or(")")),
            _=>{}
        }
    }
    let s=children();
    if export_tree::BLOCK_TAGS.contains(&n.tag.as_str()) || n.has_class("option") || n.has_class("choice") {format!("\n{s}\n")}else{s}
}
fn compact(s:&str)->String{s.chars().filter(|c|!c.is_whitespace()).collect()}
fn citation(s:&str)->String { compact(s).replace("())^", ")^") }
// Preserve byte offsets into the readable answer while hiding formula operands
// from the subquestion lexer. A denominator '(2)' is not a second question.
fn label_mask(n:&Node)->String {
    if matches!(n.tag.as_str(),"math"|"sup"|"sub") || n.has_class("fraction") {let len=render(n,false).len();return if len==0 {String::new()}else{format!("~{}"," ".repeat(len-1))};}
    if export_tree::SKIP_TAGS.contains(&n.tag.as_str()) || matches!(n.tag.as_str(),"img"|"svg") {return String::new();}
    let s=n.children.iter().map(|t|match t{Tree::Text(t)=>t.clone(),Tree::Element(n)=>label_mask(n)}).collect::<String>();
    if export_tree::BLOCK_TAGS.contains(&n.tag.as_str()) || n.has_class("option") || n.has_class("choice") {format!("\n{s}\n")}else{s}
}
pub(super) fn source_html(q:&Value)->String {
    q["pages"].as_array().filter(|a|!a.is_empty()).map(|a|a.iter().filter_map(|p|p["html"].as_str()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_else(||q["stem_html"].as_str().unwrap_or("").into())
}
fn markup(n:&Node)->Result<(),CoreError>{
    if ["msub","msup","mfrac"].contains(&n.tag.as_str()) {
        let elements=n.children.iter().filter_map(Tree::element).count();
        let text=n.children.iter().any(|t|matches!(t,Tree::Text(s) if !s.trim().is_empty()));
        if elements!=2 || text {return Err(invalid(format!("解析MathML <{}> 必须恰有2个元素子节点",n.tag)));}
    }
    for c in n.children.iter().filter_map(Tree::element){markup(c)?;}
    Ok(())
}
pub(super) fn draft(html:&str)->Result<(),CoreError>{
    let tree=export_tree::parse(html);markup(&tree)?;
    // Preserve the semantic transcription used for citations. Only the
    // balance check discounts the opening delimiter of a genuine cases table.
    let mut checked = tree.clone();
    fn cases(n: &mut Node) {
        let elements: Vec<_> = n.children.iter().filter_map(Tree::element).collect();
        let table = |i| elements.get(i).is_some_and(|e: &&Node| e.tag == "mtable");
        if n.tag == "mfenced" && n.attr("open") == Some("{") && n.attr("close") == Some("") && table(0) && elements.len() == 1 {
            n.set_attr("open", "");
        } else if n.tag == "mrow" && elements.first().is_some_and(|e| e.tag == "mo" && e.text().trim() == "{") && table(1)
            && (elements.len() == 2 || elements.len() == 3 && elements[2].tag == "mo" && matches!(elements[2].text().trim(), ","|"，"|"."|"．"|"。"|";"|"；")) {
            n.children.iter_mut().find_map(Tree::element_mut).unwrap().children.clear();
        }
        for e in n.children.iter_mut().filter_map(Tree::element_mut) { cases(e); }
    }
    cases(&mut checked);
    balanced_math(&render(&checked,false))?;
    let text=compact(&tree.text());
    for forbidden in ["本草稿","未附新作图","未附作图","仅供检索","制包自检","后台骨架","教师审核后","待教师审核","缺失原答案图","原答案图所示","core_actions","support_steps","content_digest","source_key","retrieval_profile","needs_review"] {
        if text.contains(forbidden){return Err(invalid(format!("标准答案正文含审核元话术或内部字段：{forbidden}；请移至reasons或provenance")));}
    }
    Ok(())
}
/// Advisory diagnostics for authors. Never used to reject or mutate a draft.
#[derive(Default)]
pub(super) struct StyleReport {
    items: Vec<Value>,
    counts: BTreeMap<&'static str, usize>,
}

impl StyleReport {
    pub(super) fn entry(&mut self, profile: &Profile, source: Option<&Value>) {
        if let Some(d) = &profile.solution_draft {
            let source = source.map(source_html).unwrap_or_default();
            for (code, (message, count)) in style_checks(&d.html, &source) {
                *self.counts.entry(code).or_default() += count;
                self.items.push(serde_json::json!({"source_key":profile.source_key,"code":code,"message":message,"count":count}));
            }
        }
    }
    pub(super) fn finish(self, entries: usize, source_checked: bool) -> Value {
        serde_json::json!({"valid":true,"entries":entries,"source_checked":source_checked,"teacher_reviewed":false,
            "style_warnings":self.items,"style_warning_counts":self.counts})
    }
}

fn style_checks(html: &str, source: &str) -> BTreeMap<&'static str, (&'static str, usize)> {
    fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
        if n.tag == "svg" || export_tree::SKIP_TAGS.contains(&n.tag.as_str()) { return; }
        out.push(n);
        for child in n.children.iter().filter_map(Tree::element) { walk(child, out); }
    }
    let root = export_tree::parse(html);
    let mut nodes = Vec::new();
    walk(&root, &mut nodes);
    let mut issues = BTreeMap::new();
    let mut warn = |code, message| { issues.entry(code).or_insert((message, 0)).1 += 1; };
    let mut paragraphs = Vec::new();
    for n in &nodes {
        match n.tag.as_str() {
            "mi" => {
                let token = n.text(); let t = token.trim();
                let upright = n.attr("mathvariant")==Some("normal") &&
                    matches!(t,"sin"|"cos"|"tan"|"cot"|"lg"|"ln"|"log"|"min"|"max"|"Rt"|"cm"|"mm"|"km"|"kg"|"km/h"|"m/s");
                if t.len()>1 && t.chars().all(|c|c.is_ascii_alphabetic()) && !upright {
                    warn("multi_letter_mi","每个变量或点名分别使用一个 mi，函数与单位用正体");
                }
                if t.contains(['±','×','÷','△','∠','⊥','⟂','∥','≌','≅','∽','⊙','∵','∴','+','−','=','≤','≥']) {
                    warn("operator_in_mi","数学运算与几何符号请使用 mo");
                }
            }
            "mo" if n.text().trim()=="-" => warn("symbol_form","减号请使用 −"),
            "msup" if n.children.iter().filter_map(Tree::element).nth(1).is_some_and(|e|e.text().trim()=="∘") =>
                warn("symbol_form","角度请使用 °"),
            "p" => {
                let t = render(n, false); let t=t.trim().to_owned();
                if t.chars().filter(|c|!c.is_whitespace()).count()>150 { warn("long_paragraph","超过 150 字的段落请按步骤分行"); }
                paragraphs.push(t);
            }
            _ => {}
        }
    }
    let text=render(&root,false);
    if text.contains('⟂') {warn("symbol_form","垂直符号请使用 ⊥");}
    if text.contains('。') {warn("symbol_form","数学解答句末请使用实心句点");}
    if text.trim_start().starts_with("参考答案") || text.trim_start().starts_with("答案：") || text.trim_start().starts_with("答案:") {
        warn("redundant_heading","正文请直接给出简答或解题步骤");
    }
    let proof = text.contains("证明：") || text.contains("证明:") ||
        ((text.contains("≌")||text.contains("≅")||text.contains("∥")) && ["所以","从而","因此"].iter().filter(|w|text.contains(**w)).count()>=2);
    if proof && !(paragraphs.iter().any(|p|p.contains('∵')&&!p.contains('∴')) && paragraphs.iter().any(|p|p.contains('∴')&&!p.contains('∵'))) {
        warn("proof_steps","请将证明条件与推论分别写成 ∵、∴ 段");
    }
    let src=semantic_text(source);
    let concept_only = (src.contains("下列") || src.contains("说法"))
        && !["方程两边","解得","两边同乘"].iter().any(|k|text.contains(k));
    let rational = !concept_only && [&text,&src].iter().any(|s|s.contains("分式方程")
        || (s.contains("最简公分母") && [&text,&src].iter().any(|t|t.contains("方程") || t.contains("去分母") || t.contains("增根") || t.contains("无解")))
        || (s.contains("解方程") && s.contains(")/(") && s.split(")/(").skip(1).any(|d|d.split(')').next().unwrap_or("").chars().any(|c|c.is_ascii_lowercase()))));
    if rational && !paragraphs.iter().any(|p|p.trim_start().starts_with("检验：") || p.trim_start().starts_with("检验:")) {
        warn("rational_check","解分式方程应另起检验段，核对分母及原方程");
    }
    issues
}

#[cfg(test)]
mod style_tests {
    use super::*;
    #[test]
    fn advisories_cover_each_category() {
        let draft=format!("<div class='answer-key'><p>答案：A。</p></div><p>证明：{}⟂<math><mi>ABC</mi><mi>±</mi><mo>-</mo><msup><mn>30</mn><mo>∘</mo></msup></math></p>","边".repeat(151));
        let issues=style_checks(&draft,"解分式方程");
        assert_eq!(issues.len(),7);
        assert_eq!(issues["symbol_form"].1,4);
        assert_eq!(issues["operator_in_mi"].1,1);
    }
    #[test]
    fn structured_proof_and_independent_check_have_no_advisories() {
        let html=r#"<div class="answer-key"><p>2</p></div><div class="answer-solution"><p>证明：∵ <math><mi>A</mi><mi>B</mi><mo>⊥</mo><mi>C</mi><mi>D</mi></math>，</p><p>∴ 两直线所成的角是直角.</p><p>检验：分母非零.</p><p><math><mi mathvariant="normal">sin</mi><mi>α</mi><mo>=</mo><mn>1</mn></math>.</p></div>"#;
        assert!(style_checks(html,"解分式方程").is_empty());
    }
}

fn balanced_math(s:&str)->Result<(),CoreError>{
    let mut stack=vec![];
    for c in s.chars(){match c {
        '('|'（'|'['|'［'|'{' =>stack.push(c),
        ')'|'）'|']'|'］'|'}' =>{
            let Some(open)=stack.pop() else{return Err(invalid("解析数学括号不配对，请检查公式与跨MathML片段"));};
            let same=match c {')'|'）'=>matches!(open,'('|'（'),']'|'］'=>matches!(open,'['|'［'),_=>open=='{'};
            if !same{return Err(invalid("解析数学括号类型不配对"));}
        },_=>{}
    }}
    if !stack.is_empty(){return Err(invalid("解析数学括号未闭合"));}Ok(())
}
/// Label positions are retained so action citations cannot borrow a different part.
fn labels(html:&str)->Vec<(String,usize,usize)> {
    let plain=render(&export_tree::parse(html),true);
    // Worked examples may themselves number their solving steps. Only an
    // explicit subsequent exercise directive changes the source task boundary.
    static EXERCISE:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:仿照|模仿|尝试|应用|练习|请完成)[^。；\n]{0,80}[：:]").unwrap());
    static AFTER_STEPS:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:根据|按照|由)上述").unwrap());
    let mut start=if ["示例","阅读理解","阅读材料","解法示范"].iter().any(|s|plain.contains(s)) {
        EXERCISE.find_iter(&plain).last().map(|m|m.end()).unwrap_or(0)
    }else{0};
    if ["过程如下","步骤如下"].iter().any(|s|plain[start..].contains(s)) {
        if let Some(m)=AFTER_STEPS.find(&plain[start..]) {
            start += m.start();
        } else if plain[start..].contains("步骤如下") {
            // Declarative numbered procedure steps (e.g. "步骤如下：(1)...____ (2)...____ (3)...过程.")
            // where at least one step has no blank and no question mark are a single whole-question fill/card.
            let raw=labels_plain(&plain[start..]);
            let has_declarative_step=raw.iter().enumerate().any(|(i,(_,_,end))|{
                let next=raw.get(i+1).map(|m|m.1).unwrap_or(plain[start..].len());
                let seg=&plain[start+*end..start+next];
                !seg.contains('_') && !seg.contains('＿') && !seg.contains('?') && !seg.contains('？')
                    && !["求值","求解","求证:","求证：","计算","请写出","请证明"].iter().any(|k|seg.contains(k))
            });
            if has_declarative_step { return vec![]; }
        }
    }
    labels_plain(&plain[start..])
}
fn labels_plain(plain:&str)->Vec<(String,usize,usize)> {
    static MARK:LazyLock<Regex>=LazyLock::new(||Regex::new(r"[（(]([1-9][0-9]?)[）)]|[①②③④⑤⑥⑦⑧⑨⑩]").unwrap());
    static FIG_REF:LazyLock<Regex>=LazyLock::new(||Regex::new(r"图(?:(?:[（(][1-9][0-9]?[)）]|[①②③④⑤⑥⑦⑧⑨⑩])[、和与或至到\-—～]?)*$").unwrap());
    static CHOICE_LIST_CUE:LazyLock<Regex>=LazyLock::new(||Regex::new(r"填序号|选填|选择正确的|下列[^。\n]{0,12}(?:结论|说法|命题)|正确的结论|其中正确的").unwrap());
    let mut out=vec![];let mut parent=String::new();let mut parent_start=0usize;let mut seen=BTreeSet::new();
    for c in MARK.captures_iter(plain){
        let m=c.get(0).unwrap();let prefix=plain[..m.start()].trim_end();
        let prefix_clean=prefix.trim_end_matches(['：',':']).trim_end();
        if ["由","根据","利用","第","问","见","结论","上述"].iter().any(|s|prefix_clean.ends_with(s)){continue;}
        if FIG_REF.is_match(prefix_clean){continue;}
        if c.get(1).is_none() && plain[m.end()..].split('\n').next().unwrap_or("").trim().is_empty() {continue;}
        let label=if let Some(n)=c.get(1){
            let line_prefix=plain[..m.start()].rsplit('\n').next().unwrap_or("").trim_end();
            let opt_prefix=line_prefix.trim_end_matches(['.','．','、',':','：',' ']);
            let is_option_item=line_prefix!=opt_prefix
                && opt_prefix.ends_with(|ch:char|('A'..='H').contains(&ch))
                && {
                    let before=opt_prefix[..opt_prefix.len()-1].trim_end();
                    before.is_empty() || before.ends_with([')','）',';','；'])
                };
            if line_prefix.ends_with([')','）'])
                || is_option_item
                || plain[m.end()..].split('\n').next().unwrap_or("").trim().is_empty()
            {continue;}
            parent=format!("第（{}）问",n.as_str());parent_start=m.end();parent.clone()
        } else if !parent.is_empty(){
            if CHOICE_LIST_CUE.is_match(&plain[parent_start..m.start()]) {continue;}
            format!("{parent}·{}",&c[0])
        } else {continue};
        if seen.insert(label.clone()){out.push((label,m.start(),m.end()));}
    }
    out
}
fn leaves(labels:&[(String,usize,usize)])->BTreeSet<String>{
    labels.iter().filter(|(s,_,_)|!labels.iter().any(|(other,_,_)|other.starts_with(&format!("{s}·")))).map(|(s,_,_)|s.clone()).collect()
}
pub(super) fn profile(p:&Profile)->Result<(),CoreError>{
    if p.quality_version>1 {return Err(invalid("未知制包质量门禁版本"));}
    if p.quality_version==0 || p.status!="usable" {return Ok(());}
    let Some(draft)=p.solution_draft.as_ref() else{return Ok(());};
    let plain=render(&export_tree::parse(&draft.html),false);
    let marks=labels_plain(&label_mask(&export_tree::parse(&draft.html)));
    for part in &p.parts {
        let section=if part.scope=="整题" {plain.as_str()}else {
            let Some((i,(_,_,begin)))=marks.iter().enumerate().find(|(_,m)|m.0==part.scope) else{return Err(invalid(format!("草稿缺少{}",part.scope)));};
            let end=marks.iter().skip(i+1).find(|(s,_,_)|!s.starts_with(&format!("{}·",part.scope))).map(|m|m.1).unwrap_or(plain.len());
            &plain[*begin..end]
        };
        let section=citation(section);
        for route in part.routes.iter().filter(|r|r.status=="checked") {
            let actions:BTreeSet<_>=route.core_actions.iter().map(|a|super::vocabulary::canonical_action(a).unwrap_or(a)).collect();
            let citations:BTreeSet<_>=route.action_evidence.keys().map(String::as_str).collect();
            if actions!=citations {return Err(invalid(format!("{}的逐动作证据键必须与实际核心动作一致",part.scope)));}
            for (action,quotes) in &route.action_evidence {
                if quotes.is_empty() || quotes.iter().any(|q|citation(q).chars().count()<4 || !section.contains(&citation(q))) {
                    return Err(invalid(format!("{}的动作{action}没有该分问解析中的可回溯原文",part.scope)));
                }
            }
        }
    }
    Ok(())
}
pub(super) fn bound(q:&Value,p:&Profile)->Result<(),CoreError>{
    if p.status!="usable" {return Ok(());}
    if p.quality_version==1 && p.solution_draft.is_none(){return Err(invalid("质量门禁v1的可用描述必须有完整解析草稿"));}
    let html=source_html(q);
    let required=leaves(&labels(&html));
    let declared:BTreeSet<_>=p.parts.iter().map(|p|p.scope.clone()).collect();
    let missing=required.difference(&declared).cloned().collect::<Vec<_>>();
    if !missing.is_empty(){return Err(invalid(format!("{}：检索骨架遗漏源题显式分问：{}（核对全部pages）",p.source_key,missing.join("、"))));}
    if let Some(d)=&p.solution_draft {
        // Sub-case enumerations (①②③) inside a solved subquestion must not erase the parent scope.
        let solved:BTreeSet<_>=labels(&d.html).into_iter().map(|(s,_,_)|s).collect();
        let missing=required.difference(&solved).cloned().collect::<Vec<_>>();
        if !missing.is_empty(){return Err(invalid(format!("{}：解析遗漏源题显式分问：{}（核对全部pages）",p.source_key,missing.join("、"))));}
        choices_by_scope(&html,&d.html).map_err(|e|invalid(format!("{}：{e}",p.source_key)))?;
        source_numeric_consistency(&html,p)?;
        metadata_choices(p)?;
    }
    Ok(())
}
fn options(html:&str)->BTreeMap<char,String>{
    let plain=render(&export_tree::parse(html),false);
    static OPTION:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:^|[\s；;。])([A-H])[.．、:：)）]\s*").unwrap());
    let marks=OPTION.captures_iter(&plain).map(|c|(c[1].chars().next().unwrap(),c.get(0).unwrap().start(),c.get(0).unwrap().end())).collect::<Vec<_>>();
    // Point names at sentence endings (e.g. "取点E.") are not option lists.
    // A valid list starts at A and has consecutive labels; repeated lists are
    // separated by subquestion scope before calling this function.
    if marks.len()<2 || marks[0].0!='A' || !marks.iter().enumerate().all(|(i,m)|m.0 as u8==b'A'+i as u8){return BTreeMap::new();}
    marks.iter().enumerate().map(|(i,(letter,_,start))|(*letter,plain[*start..marks.get(i+1).map(|m|m.1).unwrap_or(plain.len())].trim().to_owned())).collect()
}
fn choices_by_scope(source:&str,draft:&str)->Result<(),CoreError>{
    fn sections(html:&str)->BTreeMap<String,String>{
        let tree=export_tree::parse(html);let plain=render(&tree,false);let mask=label_mask(&tree);
        let marks=labels_plain(&mask);let mut result=BTreeMap::new();
        for (i,(scope,_,begin)) in marks.iter().enumerate(){
            let end=marks.iter().skip(i+1).find(|(s,_,_)|!s.starts_with(&format!("{scope}·"))).map(|m|m.1).unwrap_or(plain.len());
            result.insert(scope.clone(),format!("<p>{}</p>",plain[*begin..end].replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;")));
        }result
    }
    let source_parts=sections(source);let draft_parts=sections(draft);
    if source_parts.len()>1 {
        for (scope,html) in source_parts {
            if !options(&html).is_empty(){let d=draft_parts.get(&scope).ok_or_else(||invalid(format!("选择小问{scope}缺少解析")))?;choices(&html,d)?;}
        }Ok(())
    }else{choices(source,draft)}
}
fn choices(source:&str,draft:&str)->Result<(),CoreError>{
    let options=options(source);if options.is_empty(){return Ok(());}
    let plain=render(&export_tree::parse(draft),false);
    let Some((letter,offset))=final_choice(&plain) else{return Err(invalid("选择题解析缺少可核对的最终选择字母"));};
    let option=options.get(&letter).ok_or_else(||invalid("解析所选字母不存在于源题选项中"))?;
    // Three-side right-triangle recognition is a fully specified numerical
    // predicate. Evaluate the original options, including radicals, not a draft's
    // possibly mistranscribed numbers. Other geometric propositions remain unknown.
    let stem=render(&export_tree::parse(source),true);
    if (stem.contains("组成直角三角形") || stem.contains("为直角三角形的三边"))
        && !["不能","不可能","不一定","错误"].iter().any(|s|stem.contains(s)) {
        let triples=options.iter().map(|(k,v)|Some((*k,numeric_list(v)?))).collect::<Option<Vec<_>>>();
        if let Some(triples)=triples.filter(|t|t.iter().all(|(_,v)|v.len()==3)) {
            let correct=triples.into_iter().filter(|(_,v)|{
                let mut v=v.clone();v.sort_by(f64::total_cmp);v[0]>0. && v[0]+v[1]>v[2] && close(v[0]*v[0]+v[1]*v[1],v[2]*v[2])
            }).map(|(k,_)|k).collect::<Vec<_>>();
            if correct.len()==1 && correct[0]!=letter {return Err(invalid("选择字母与源题三边数值（含根式）的勾股逆定理核验不一致"));}
        }
    }
    let Some(expected)=number(option) else{return Ok(());};
    let prefix=&plain[..offset];
    // Only explicit terminal numerical conclusions are compared. Unknown expressions,
    // sets, diagrams and multi-result choices are never flattened into fake numbers.
    // Read the latest computable conclusion, across comma clauses and chained
    // equalities. A failed parse after '=' must not hide a later '面积为5'.
    for actual in conclusions(prefix).into_iter().rev().take(1) {
            if options.values().any(|o|number(o).is_some_and(|v|close(v,actual))) && !close(expected,actual) {
                return Err(invalid(format!("选择字母{letter}与草稿最终计算结果不一致；请核对原选项")));
            }
    }
    Ok(())
}
fn final_choice(s:&str)->Option<(char,usize)>{
    static CHOICE:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:故选|所以选|应选|选择|选|(?:正确|错误)的是|答案[为是:：]?|结论[:：])\s*([A-H])(?:[.。．（(，,\s]|$)").unwrap());
    CHOICE.captures_iter(s).last().map(|c|(c[1].chars().next().unwrap(),c.get(0).unwrap().start()))
}
fn conclusions(s:&str)->Vec<f64>{
    s.split(['\n','。','；',';',',','，']).flat_map(|clause|{
        clause.char_indices().filter(|(_,c)|matches!(c,'='|'为'|'是')).filter_map(|(i,c)|number(&clause[i+c.len_utf8()..])).collect::<Vec<_>>()
    }).collect()
}
fn numeric_list(s:&str)->Option<Vec<f64>>{
    let s=s.trim().trim_end_matches(['.','。','．']);let mut level=0;let mut at=0;let mut out=vec![];
    for (i,c) in s.char_indices(){match c {'('|'（'=>level+=1,')'|'）'=>level-=1,','|'，'|'、' if level==0=>{out.push(number(&s[at..i])?);at=i+c.len_utf8();},_=>{}}}
    out.push(number(&s[at..])?);Some(out)
}
fn metadata_choices(p:&Profile)->Result<(),CoreError>{
    let Some(d)=&p.solution_draft else{return Ok(());};
    // Only explicit conclusions, never letters appearing in givens/options.
    let draft=semantic_text(&d.html);
    if p.parts.len()==1 {if let Some((expected,_))=final_choice(&draft){
        for text in p.facts.iter().filter(|f|f.origin=="derived").map(|f|f.statement.as_str())
            .chain(p.parts.iter().flat_map(|p|p.routes.iter()).flat_map(|r|r.support_steps.iter().map(String::as_str))) {
            if final_choice(text).is_some_and(|(letter,_)|letter!=expected) {
                return Err(invalid("事实/支撑步骤中的最终选项与解析正文不一致"));
            }
        }
    }}
    Ok(())
}
// A small source-bound coordinate fact check. General proofs remain outside this
// gate; only literal numeric coordinates and an explicitly requested origin distance
// are resolved. Root and fraction values must survive every read path.
fn source_numeric_consistency(source:&str,p:&Profile)->Result<(),CoreError>{
    let s=compact(&semantic_text(source));
    static START:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:点)?([A-Z](?:_?\d+)?['′]*)(?:的)?坐标(?:为|是)?[（(]").unwrap());
    let Some(draft)=&p.solution_draft else{return Ok(());};
    for cap in START.captures_iter(&s){
        let begin=cap.get(0).unwrap().end();let mut depth=1;let mut end=None;
        for (i,c) in s[begin..].char_indices(){match c{'('|'（'=>depth+=1,')'|'）'=>{depth-=1;if depth==0 {end=Some(begin+i);break;}},_=>{}}}
        let Some(values)=end.and_then(|e|numeric_list(&s[begin..e])).filter(|v|v.len()==2) else{continue;};
        let point=&cap[1];
        // Exact quoted coordinates in stem facts cannot contradict the source.
        for fact in p.facts.iter().filter(|f|f.origin=="stem") {
            let fact=compact(&fact.statement);let marker=format!("{point}坐标(");
            if let Some(at)=fact.find(&marker) {let rest=&fact[at+marker.len()..];if let Some(stop)=rest.find(')') {
                if let Some(actual)=numeric_list(&rest[..stop]).filter(|v|v.len()==2) {
                    if !actual.iter().zip(&values).all(|(a,b)|close(*a,*b)){return Err(invalid("骨架题干坐标事实与源题MathML数值不一致"));}
                }
            }}
        }
        let requested=[format!("O{point}的长"),format!("{point}O的长")].iter().any(|x|s.contains(x));
        if !requested || !(s.contains("坐标系")||s.contains("原点")){continue;}
        let d=compact(&semantic_text(&draft.html));
        let assignment=Regex::new(&format!(r"(?:O{0}|{0}O)=([^。；;\n，]+)",regex::escape(point))).unwrap();
        for cap in assignment.captures_iter(&d) {
            if let Some(actual)=cap[1].split('=').rev().find_map(number) {
                if !close(actual,values[0].hypot(values[1])) {return Err(invalid("原点距离结论与源题MathML坐标核验不一致"));}
            }
        }
    }
    Ok(())
}
fn close(a:f64,b:f64)->bool{(a-b).abs()<=1e-9*(1.+a.abs().max(b.abs()))}
fn number(s:&str)->Option<f64>{
    let s=compact(s).replace('−',"-").replace('²',"^2").replace('³',"^3").replace('×',"*").replace('÷',"/");
    let s=s.trim_end_matches(['.','。','．',',','，',';','；']);
    let s=if let Some(idx)=s.rfind(['(','（']){
        let tail=&s[idx..];
        let open=tail.chars().next().unwrap();
        let close=tail.chars().last().unwrap();
        if (open=='(' && close==')') || (open=='（' && close=='）') {
            let unit=&tail[open.len_utf8()..tail.len()-close.len_utf8()];
            if matches!(unit,"cm"|"mm"|"dm"|"m"|"km"|"cm^2"|"m^2"|"平方厘米"|"平方米"|"°"|"度"|"元"|"支"|"个"|"人"|"小时"|"h"|"min"|"s"|"秒"|"分钟"|"天"|"件") {
                &s[..idx]
            } else { s }
        } else { s }
    } else { s };
    let s=s.strip_suffix("平方厘米").or_else(||s.strip_suffix("cm^2")).or_else(||s.strip_suffix("cm")).or_else(||s.strip_suffix('°')).unwrap_or(s);
    let mut p=Number {s:s.chars().collect(),at:0};let n=p.sum()?;
    (p.at==p.s.len() && n.is_finite()).then_some(n)
}
struct Number{s:Vec<char>,at:usize}
impl Number {
    fn eat(&mut self,c:char)->bool{if self.s.get(self.at)==Some(&c){self.at+=1;true}else{false}}
    fn sum(&mut self)->Option<f64>{let mut v=self.product()?;loop{if self.eat('+'){v+=self.product()?;}else if self.eat('-'){v-=self.product()?;}else{break;}}Some(v)}
    fn product(&mut self)->Option<f64>{let mut v=self.power()?;loop{if self.eat('*'){v*=self.power()?;}else if self.eat('/'){v/=self.power()?;}else if self.s.get(self.at).is_some_and(|c|matches!(c,'√'|'(')){v*=self.power()?;}else{break;}}Some(v)}
    fn power(&mut self)->Option<f64>{let mut v=self.atom()?;if self.eat('^'){v=v.powf(self.power()?);}Some(v)}
    fn atom(&mut self)->Option<f64>{if self.eat('-'){return Some(-self.atom()?);}if self.eat('+'){return self.atom();}if self.eat('√'){return Some(self.atom()?.sqrt());}if self.eat('('){let v=self.sum()?;return self.eat(')').then_some(v);}let start=self.at;while self.s.get(self.at).is_some_and(|c|c.is_ascii_digit()||*c=='.'){self.at+=1;}self.s[start..self.at].iter().collect::<String>().parse().ok()}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn parentheses_and_compound_conclusions_keep_semantics(){
        assert!(draft("<p>故∠R=2()α+β)=78°。</p>").is_err());
        assert!(draft("<p>故∠R=2(α+β)=78°。</p>").is_ok());
        assert_eq!(conclusions("AB²=2²+1²=5，正方形面积为5，"),vec![5.,5.]);
        assert_eq!(numeric_list("1，√(2)，√(3)").unwrap().len(),3);
    }
    #[test]fn choice_values_keep_radical_fraction_and_power_roles(){
        let source="<p>面积为（ ）</p><p>A.√3</p><p>B.<math><msqrt><mn>5</mn></msqrt></math></p><p>C.3</p><p>D.5</p>";
        assert!(choices(source,"<p>解：面积=5。</p><p>故选B。</p>").is_err());
        assert!(choices(source,"<p>解：面积=5。</p><p>故选D。</p>").is_ok());
        assert!(choices(source,"<p>故选H。</p>").is_err());
        assert!(choices(source,"<p>解：面积=5。选 D（已核对）。</p>").is_ok());
        assert!(choices("<p>取点E.连接F.证明G.</p>","<p>证明完成。</p>").is_ok());
        assert!(choices_by_scope("<p>（1）求值</p><p>A.1</p><p>B.2</p><p>（2）求值</p><p>A.3</p><p>B.4</p>","<p>（1）结果为2。选B。</p><p>（2）结果为3。选A。</p>").is_ok());
        assert!(choices_by_scope("<p>（1）求值</p><p>A.1</p><p>B.2</p><p>（2）求值</p><p>A.3</p><p>B.4</p>","<p>（1）结果为2. 故选 B.</p><p>（2）结果为3. 故选 A.</p>").is_ok());
        assert_eq!(leaves(&labels("<p>（1）证全等（SAS）</p><p>（2）过点 E 作垂线交 AB 于 F.</p><p>（3）求面积.</p>")),BTreeSet::from(["第（1）问".into(),"第（2）问".into(),"第（3）问".into()]));
        assert!(choices(source,"<p>解：边长=√5。</p><p>故选B。</p>").is_ok());
        assert!(close(number("(6)/(2)").unwrap(),3.));assert!(close(number("√(9)").unwrap(),3.));
        assert_eq!(number("AB=5"),None);assert_eq!(number("(2,3)"),None);
    }
    #[test]fn math_arity_and_authoring_comments_are_not_answers(){
        assert!(draft("<p><math><msup><mi>a</mi><mn>2</mn><mn>3</mn></msup></math></p>").is_err());
        assert!(draft("<p><math><mfrac><mn>1</mn><mn>2</mn></mfrac></math></p>").is_ok());
        assert!(draft("<p>本草稿用文字说明作图，未附新作图成果。</p>").is_err());
    }
    #[test]fn source_labels_read_all_pages_and_ignore_formula_operands(){
        let q=serde_json::json!({"pages":[{"html":"<p>(1)①求值；②证明。</p>"},{"html":"<p>(2)分解<math><mi>f</mi><mo>(</mo><mn>3</mn><mo>)</mo></math>。</p>"}]});
        assert_eq!(leaves(&labels(&source_html(&q))),BTreeSet::from(["第（1）问·①".into(),"第（1）问·②".into(),"第（2）问".into()]));
        let example="<p>阅读理解：示例（1）方法。（2）①试算；②试算。</p><p>仿照以上方法，完成练习：</p><p>（1）求值，如图①。</p><p>①</p><p>（2）①求边长；②求面积。</p>";
        assert_eq!(leaves(&labels(example)),BTreeSet::from(["第（1）问".into(),"第（2）问·①".into(),"第（2）问·②".into()]));
        // Consecutive figure references, captions, option pairs, candidate lists, and given steps
        assert_eq!(leaves(&labels("<p>（1）设图①②的面积为S。</p><p>（2）写出等式。</p>")),BTreeSet::from(["第（1）问".into(),"第（2）问".into()]));
        assert_eq!(leaves(&labels("<p>下列图形是轴对称的是（ ）</p><p>A.（1）（2）</p><div class=\"figure-caption\">（1）</div>")),BTreeSet::new());
        assert_eq!(leaves(&labels("<p>(1)求证。</p><p>(2)下列两个结论：①a不变；②b不变，选择正确的结论求其值。</p>")),BTreeSet::from(["第（1）问".into(),"第（2）问".into()]));
        assert_eq!(leaves(&labels("<p>(1)探究。</p><p>(2)猜想（填序号）：①x；②y；③z。</p>")),BTreeSet::from(["第（1）问".into(),"第（2）问".into()]));
        assert_eq!(leaves(&labels("<p>作图过程如下：(1)画弧；(2)交点；(3)连线。根据上述作图过程，求角度。</p>")),BTreeSet::new());
        assert_eq!(leaves(&labels("<p>证明一个命题的步骤如下：(1)明确____和____；(2)用____表示已知和求证；(3)经过分析，写出证明过程。</p>")),BTreeSet::new());
        // Parenthesized unit in choice conclusion
        assert!(choices("<p>斜边长为（ ）</p><p>A.2 cm</p><p>B.4 cm</p>","<p>直角边为2 cm，斜边长为2×2=4（cm）。故选B。</p>").is_ok());
        // Pure LCD / concept-choice questions must not trigger rational_check
        assert!(style_checks("<p>最简公分母是 15abx.</p>","<p>分式的最简公分母是（ ）</p>").is_empty());
        assert!(style_checks("<p>选项C分母含x. 故选C.</p>","<p>下列方程是分式方程的为（ ）</p>").is_empty());
        assert!(style_checks("<p>增根是去分母后整式方程的根. 故选B.</p>","<p>对于分式方程，下列说法正确的是（ ）</p>").is_empty());
    }
}

#[cfg(test)]
mod cases_tests {
    #[test]
    fn balance_exempts_only_the_structural_cases_fence() {
        let table="<mtable><mtr><mtd><mi>x</mi></mtd></mtr></mtable>";
        for body in [format!("<mrow><mo>{{</mo>{table}<mo>，</mo></mrow>"),format!("<mfenced open='{{' close=''>{table}</mfenced>")] {
            super::draft(&format!("<math>{body}</math>")).unwrap();
        }
        for html in ["<math><mrow><mo>{</mo><mi>x</mi></mrow></math>","<p>[x)</p>","<p>(x</p>","<math><mfenced open='{' close=''><mi>x</mi></mfenced></math>","<p>}</p>"] {
            assert!(super::draft(html).is_err(),"{html}");
        }
    }
}
