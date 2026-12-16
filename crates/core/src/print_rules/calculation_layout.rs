use crate::export_tree::{Node,Tree};
use std::sync::OnceLock;
#[derive(Clone)]struct Atom{content:Tree,math:bool}
impl Atom{fn tape(&self)->String{match &self.content{Tree::Text(text)=>text.clone(),Tree::Element(node)if ["mo","mn","mtext","mi"].contains(&node.tag.as_str())=>node.text(),Tree::Element(node)if node.tag=="mspace"=>" ".into(),_=>"\u{fffc}".into()}}}
fn atoms(children:&[Tree],math:bool)->Vec<Atom>{let mut output=Vec::new();for child in children{if let Some(node)=child.element().filter(|node|["math","mrow"].contains(&node.tag.as_str())&&node.attrs.iter().all(|(key,_)|key=="xmlns")){output.extend(atoms(&node.children,math||node.tag=="math"));}else{output.push(Atom{content:child.clone(),math});}}output}
fn slice(atoms:&[Atom],start:usize,end:usize)->Vec<Atom>{let mut output=Vec::new();let mut offset=0;for atom in atoms{let tape:Vec<_>=atom.tape().chars().collect();let left=start.max(offset);let right=end.min(offset+tape.len());if left<right{if left==offset&&right==offset+tape.len(){output.push(atom.clone())}else{let text=tape[left-offset..right-offset].iter().collect::<String>();let content=match &atom.content{Tree::Text(_)=>Tree::Text(text),Tree::Element(node)=>Node{tag:node.tag.clone(),attrs:node.attrs.clone(),children:vec![Tree::Text(text)]}.into()};output.push(Atom{content,math:atom.math});}}offset+=tape.len();}output}
fn nodes(atoms:Vec<Atom>)->Vec<Tree>{fn flush(output:&mut Vec<Tree>,pending:&mut Vec<Tree>){if pending.is_empty(){return}let row=Node{tag:"mrow".into(),attrs:Vec::new(),children:std::mem::take(pending)};output.push(Node{tag:"math".into(),attrs:vec![("xmlns".into(),Some("http://www.w3.org/1998/Math/MathML".into()))],children:vec![row.into()]}.into());}let mut output=Vec::new();let mut pending=Vec::new();for atom in atoms{if atom.math{pending.push(atom.content)}else{flush(&mut output,&mut pending);output.push(atom.content)}}flush(&mut output,&mut pending);output}
fn text(children:&[Tree])->String{children.iter().map(Tree::text).collect()}
fn whitespace(ch:char)->bool{ch.is_whitespace()||('\u{1c}'..='\u{1f}').contains(&ch)}
type Parts=(Vec<Tree>,Vec<(usize,Vec<Tree>)>);
fn parts(paragraph:&Node)->Option<Parts>{static LABEL:OnceLock<regex::Regex>=OnceLock::new();let label=LABEL.get_or_init(||regex::Regex::new(r"[（(][\s\x1c-\x1f]*([1-9][0-9]?)[\s\x1c-\x1f]*[）)]").unwrap());let atoms=atoms(&paragraph.children,false);let tape=atoms.iter().map(Atom::tape).collect::<String>();let matches:Vec<_>=label.captures_iter(&tape).filter(|m|{let prefix=tape[..m.get(0).unwrap().start()].trim_end_matches(whitespace);prefix.is_empty()||prefix.ends_with([':', '：',';','；'])}).collect();if matches.is_empty(){return None}let index=|byte:usize|tape[..byte].chars().count();let prefix=nodes(slice(&atoms,0,index(matches[0].get(0).unwrap().start())));let mut items=Vec::new();for(i,m)in matches.iter().enumerate(){let end=matches.get(i+1).map_or(tape.len(),|m|m.get(0).unwrap().start());items.push((m[1].parse().unwrap(),nodes(slice(&atoms,index(m.get(0).unwrap().end()),index(end)))));}Some((prefix,items))}
fn with_class(tag:&str,class:&str,children:Vec<Tree>)->Node{Node{tag:tag.into(),attrs:vec![("class".into(),Some(class.into()))],children}}
fn is_han(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af)
}

fn contains_disallowed_block(nodes: &[Tree]) -> bool {
    nodes.iter().filter_map(Tree::element).any(|n| {
        matches!(n.tag.as_str(), "img" | "svg" | "table" | "div" | "p" | "br")
            || ["page-break", "explicit-gap", "source-panel", "figure-group", "anchored-figure"]
                .iter()
                .any(|c| n.has_class(c))
            || contains_disallowed_block(&n.children)
    })
}

fn strip_leading_source_badge(s: &str) -> &str {
    let trimmed = s.trim_start_matches(whitespace);
    let (open_len, close_char) = if let Some(rest) = trimmed.strip_prefix('[') {
        (trimmed.len() - rest.len(), ']')
    } else if let Some(rest) = trimmed.strip_prefix('【') {
        (trimmed.len() - rest.len(), '】')
    } else {
        return trimmed;
    };
    let rest = &trimmed[open_len..];
    let Some(end) = rest.find(close_char) else {
        return trimmed;
    };
    let inner = rest[..end].trim_matches(whitespace);
    let len = inner.chars().count();
    if !(1..=16).contains(&len)
        || inner.chars().any(|c| {
            matches!(
                c,
                '[' | ']' | '【' | '】' | '。' | '！' | '？' | '；' | ';' | '，' | ',' | '=' | '<' | '>' | '≤' | '≥' | '≠' | '\n' | '\r'
            )
        })
    {
        return trimmed;
    }
    rest[end + close_char.len_utf8()..].trim_start_matches(whitespace)
}

fn is_simple_assignment_list(clause: &str) -> bool {
    let trimmed = clause.trim_matches(whitespace);
    if trimmed.is_empty() || trimmed.chars().count() > 28 || trimmed.chars().any(is_han) {
        return false;
    }
    let parts: Vec<&str> = trimmed
        .split(|c| matches!(c, ',' | '，' | '、'))
        .map(|p| p.trim_matches(whitespace))
        .filter(|p| !p.is_empty())
        .collect();
    if !(1..=2).contains(&parts.len()) {
        return false;
    }
    parts.iter().all(|part| {
        let Some((lhs, rhs)) = part.split_once('=') else {
            return false;
        };
        if rhs.contains('=') {
            return false;
        }
        let lhs = lhs.trim_matches(whitespace);
        let rhs = rhs.trim_matches(whitespace);
        let lhs_ok = !lhs.is_empty()
            && lhs.chars().count() <= 3
            && lhs.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || ('α'..='ω').contains(&c))
            && lhs.chars().skip(1).all(|c| c.is_ascii_alphanumeric() || c == '_');
        let rhs_ok = !rhs.is_empty() && !rhs.chars().any(is_han);
        lhs_ok && rhs_ok
    })
}

fn strip_trailing_evaluation_clause(s: &str) -> &str {
    let trimmed = s.trim_end_matches(|c| whitespace(c) || matches!(c, '.' | '。' | ';' | '；'));
    for (idx, ch) in trimmed.char_indices().rev() {
        if !matches!(ch, ',' | '，') {
            continue;
        }
        let tail = trimmed[idx + ch.len_utf8()..].trim_matches(whitespace);
        if let Some(rest) = tail.strip_prefix("其中")
            && is_simple_assignment_list(rest)
        {
            return trimmed[..idx].trim_end_matches(whitespace);
        }
        if let Some(rest) = tail.strip_prefix('当').and_then(|r| r.strip_suffix('时'))
            && is_simple_assignment_list(rest)
        {
            return trimmed[..idx].trim_end_matches(whitespace);
        }
    }
    trimmed
}

fn is_calculation_item_body(body: &[Tree], allow_evaluation: bool) -> bool {
    if contains_disallowed_block(body) {
        return false;
    }
    let flat = atoms(body, false);
    let tape: String = flat.iter().map(Atom::tape).collect();
    let after_badge = strip_leading_source_badge(&tape);
    let core = if allow_evaluation {
        strip_trailing_evaluation_clause(after_badge)
    } else {
        after_badge
    };
    let core_trimmed = core.trim_matches(|c| whitespace(c) || matches!(c, '.' | '。' | ';' | '；' | ',' | '，'));
    !core_trimmed.is_empty() && !core_trimmed.chars().any(is_han)
}

fn contains_answer_slot(nodes: &[Tree]) -> bool {
    nodes.iter().filter_map(Tree::element).any(|n| {
        n.has_class("blank")
            || n.has_class("answer-parentheses")
            || n.attr("data-math-role") == Some("blank")
            || contains_answer_slot(&n.children)
    })
}

fn is_fraction_atom(atom: &Atom) -> bool {
    matches!(
        &atom.content,
        Tree::Element(n) if n.tag == "mfrac" || n.has_class("fraction")
    )
}

fn is_unary_sign_atom(atom: &Atom) -> bool {
    let raw = atom.tape();
    let trimmed = raw.trim_matches(whitespace);
    matches!(trimmed, "+" | "-" | "−" | "±")
}

/// Strict fraction-list grammar for `通分:` exercises only:
/// optional leading source badge + 2..=3 fraction atoms (each with optional unary sign)
/// separated solely by top-level `与`, `和`, `,`, `，`, or `、`, with optional trailing
/// sentence punctuation and zero prose/blanks/disallowed blocks.
fn is_common_denominator_item_body(body: &[Tree]) -> bool {
    if contains_disallowed_block(body) || contains_answer_slot(body) {
        return false;
    }
    let flat = atoms(body, false);
    if flat.is_empty() {
        return false;
    }
    // Skip an optional leading source badge (e.g. `[教材P145...]`) if present.
    let tape: String = flat.iter().map(Atom::tape).collect();
    let after_badge = strip_leading_source_badge(&tape);
    let badge_chars = tape.chars().count().saturating_sub(after_badge.chars().count());
    let flat = if badge_chars > 0 {
        slice(&flat, badge_chars, tape.chars().count())
    } else {
        flat
    };

    #[derive(PartialEq)]
    enum State {
        ExpectFraction,
        ExpectFractionAfterSign,
        ExpectSeparator,
    }
    let mut state = State::ExpectFraction;
    let mut fractions = 0usize;
    let mut idx = 0usize;
    while idx < flat.len() {
        let atom = &flat[idx];
        let is_trailing_punct = |s: &str| {
            s.chars()
                .all(|c| whitespace(c) || matches!(c, '.' | '。' | ';' | '；'))
        };
        if is_fraction_atom(atom) {
            if matches!(state, State::ExpectFraction | State::ExpectFractionAfterSign) {
                fractions += 1;
                state = State::ExpectSeparator;
                idx += 1;
                continue;
            }
            return false;
        }
        let raw = atom.tape();
        let trimmed = raw.trim_matches(whitespace);
        if trimmed.is_empty() {
            idx += 1;
            continue;
        }
        match state {
            State::ExpectFraction => {
                if is_unary_sign_atom(atom) {
                    state = State::ExpectFractionAfterSign;
                    idx += 1;
                } else {
                    return false;
                }
            }
            State::ExpectFractionAfterSign => return false,
            State::ExpectSeparator => {
                if matches!(trimmed, "与" | "和" | "," | "，" | "、") {
                    state = State::ExpectFraction;
                    idx += 1;
                } else if is_trailing_punct(trimmed)
                    && flat[idx + 1..].iter().all(|a| is_trailing_punct(&a.tape()))
                {
                    break;
                } else {
                    return false;
                }
            }
        }
    }
    state == State::ExpectSeparator && (2..=3).contains(&fractions)
}

fn is_computation_introduction(intro: &str) -> (bool, bool, bool) {
    static COMPUTATION: OnceLock<regex::Regex> = OnceLock::new();
    static EVALUATION: OnceLock<regex::Regex> = OnceLock::new();
    static COMMON_DENOM: OnceLock<regex::Regex> = OnceLock::new();
    if ["说明", "证明", "求证", "理由", "为何", "为什么"]
        .iter()
        .any(|word| intro.contains(word))
    {
        return (false, false, false);
    }
    let calc = COMPUTATION
        .get_or_init(|| {
            regex::Regex::new(
                r"(?:计算|化简|求值|解(?:下列)?(?:方程(?:组)?|不等式(?:组)?)|分解因式|因式分解|通分|约分)[\s\x1c-\x1f]*[:：。]?[\s\x1c-\x1f]*$",
            )
            .unwrap()
        })
        .is_match(intro);
    let eval = EVALUATION
        .get_or_init(|| regex::Regex::new(r"(?:先?化简.*求值|求值)").unwrap())
        .is_match(intro);
    let common_denom = COMMON_DENOM
        .get_or_init(|| regex::Regex::new(r"通分[\s\x1c-\x1f]*[:：。]?[\s\x1c-\x1f]*$").unwrap())
        .is_match(intro);
    (calc, eval, common_denom)
}

fn parse_single_item_number(text: &str) -> Option<usize> {
    let trimmed = text.trim_matches(whitespace);
    let inner = trimmed
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .or_else(|| trimmed.strip_prefix('（').and_then(|s| s.strip_suffix('）')))?
        .trim_matches(whitespace);
    if inner.is_empty() || inner.len() > 2 || !inner.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: usize = inner.parse().ok()?;
    (1..=99).contains(&n).then_some(n)
}

fn find_item_label_number(cell: &Node) -> Option<usize> {
    if cell.has_class("item-label") {
        return parse_single_item_number(&cell.text());
    }
    for child in cell.children.iter().filter_map(Tree::element) {
        if let Some(n) = find_item_label_number(child) {
            return Some(n);
        }
    }
    None
}

fn calculation_group_numbers(node: &Node) -> Option<Vec<usize>> {
    if !node.has_class("calculation-items")
        || node.has_attr("data-print-columns")
        || node.has_attr("data-answer-lines")
    {
        return None;
    }
    let mut nums = Vec::new();
    for child in &node.children {
        match child {
            Tree::Text(t) if t.trim_matches(whitespace).is_empty() => continue,
            Tree::Element(cell) if cell.has_class("math-item") => {
                if cell.has_attr("data-answer-lines")
                    || cell.children.iter().filter_map(Tree::element).any(|c| {
                        c.has_class("calculation-space") && c.has_attr("data-answer-lines")
                    })
                {
                    return None;
                }
                nums.push(find_item_label_number(cell)?);
            }
            _ => return None,
        }
    }
    if nums.is_empty() {
        return None;
    }
    let consecutive = nums.iter().enumerate().all(|(i, n)| *n == nums[0] + i);
    consecutive.then_some(nums)
}

fn normalize_intro_for_match(raw: &str) -> String {
    static SCORE_RE: OnceLock<regex::Regex> = OnceLock::new();
    let trimmed = raw.trim_matches(whitespace);
    let stripped = SCORE_RE
        .get_or_init(|| {
            regex::Regex::new(
                r"^(?:[（(]\s*(?:(?:本题|本小题)(?:满分)?\s*)?\d+(?:\.\d+)?\s*分\s*[）)]|(?:本题|本小题)(?:满分)?\s*\d+(?:\.\d+)?\s*分[，,:：]?)\s*",
            )
            .unwrap()
        })
        .replace(trimmed, "");
    stripped
        .trim_matches(whitespace)
        .replace('：', ":")
        .replace('。', ".")
}

fn merge_adjacent_calculation_groups(children: &mut Vec<Tree>) {
    let mut merged: Vec<Tree> = Vec::with_capacity(children.len());
    let mut i = 0;
    while i < children.len() {
        let Some(mut group) = children[i]
            .element()
            .filter(|n| calculation_group_numbers(n).is_some_and(|ns| ns[0] == 1))
            .cloned()
        else {
            merged.push(children[i].clone());
            i += 1;
            continue;
        };
        let intro_norm = merged
            .iter()
            .rev()
            .find(|n| n.element().is_some() || !n.text().trim_matches(whitespace).is_empty())
            .and_then(Tree::element)
            .filter(|n| n.tag == "p")
            .map(|n| normalize_intro_for_match(&n.text()));
        let mut last_num = *calculation_group_numbers(&group).unwrap().last().unwrap();
        let mut cursor = i + 1;
        while cursor < children.len() {
            let mut look = cursor;
            while look < children.len()
                && matches!(&children[look], Tree::Text(t) if t.trim_matches(whitespace).is_empty())
            {
                look += 1;
            }
            if look >= children.len() {
                break;
            }
            // Skip an optional strictly equivalent repeated calculation intro paragraph
            // (e.g. from a continuation page that repeated "(12分)计算：").
            let after_intro = if let Some(ref base_intro) = intro_norm
                && !base_intro.is_empty()
                && let Some(p) = children[look].element().filter(|n| n.tag == "p")
                && normalize_intro_for_match(&p.text()) == *base_intro
            {
                let mut next_look = look + 1;
                while next_look < children.len()
                    && matches!(&children[next_look], Tree::Text(t) if t.trim_matches(whitespace).is_empty())
                {
                    next_look += 1;
                }
                next_look
            } else {
                look
            };
            if after_intro >= children.len() {
                break;
            }
            if let Some(next_group) = children[after_intro].element()
                && let Some(next_nums) = calculation_group_numbers(next_group)
                && next_nums[0] == last_num + 1
            {
                group.children.extend(
                    next_group
                        .children
                        .iter()
                        .filter(|c| c.element().is_some_and(|e| e.has_class("math-item")))
                        .cloned(),
                );
                last_num = *next_nums.last().unwrap();
                cursor = after_intro + 1;
                continue;
            }
            break;
        }
        merged.push(group.into());
        i = cursor;
    }
    *children = merged;
}

pub fn normalize_numbered_exercises(root:&mut Node){
    if ["options","subitems","source-panel"].iter().any(|class|root.has_class(class)){return}
    for child in &mut root.children{if let Some(child)=child.element_mut(){normalize_numbered_exercises(child)}}
    let source=std::mem::take(&mut root.children);let mut result:Vec<Tree>=Vec::new();let mut index=0;
    while index<source.len(){
        let paragraph=source[index].element().filter(|node|node.tag=="p");let Some((prefix,mut items))=paragraph.and_then(parts)else{result.push(source[index].clone());index+=1;continue};let paragraph=paragraph.unwrap();let prefix_text=text(&prefix).trim_matches(whitespace).to_owned();
        let previous=result.iter().rev().find(|node|node.element().is_some()||!node.text().trim_matches(whitespace).is_empty());let introduction=if !prefix_text.is_empty(){prefix_text.clone()}else{previous.and_then(Tree::element).filter(|node|node.tag=="p").map_or_else(String::new,|node|node.text().trim_matches(whitespace).to_owned())};
        let (calculation, allow_evaluation, is_common_denominator) = is_computation_introduction(&introduction);
        let mut cursor=index+1;while cursor<source.len(){let following=&source[cursor];if matches!(following,Tree::Text(value)if value.trim_matches(whitespace).is_empty()){cursor+=1;continue}let other=following.element().filter(|n|n.tag=="p").and_then(parts);let Some((other_prefix,other_items))=other else{break};if !text(&other_prefix).trim_matches(whitespace).is_empty()||other_items[0].0!=items.last().unwrap().0+1{break}items.extend(other_items);cursor+=1;}
        let consecutive=items.iter().enumerate().all(|(i,(n,_))|*n==items[0].0+i);let prose=items.iter().any(|(_,body)|text(body).chars().any(|ch|('\u{3400}'..='\u{9fff}').contains(&ch)));
        let valid_items = if is_common_denominator {
            items.iter().all(|(_, body)| is_common_denominator_item_body(body))
        } else {
            !prose || items.iter().all(|(_, body)| is_calculation_item_body(body, allow_evaluation))
        };
        let grouped=calculation&&consecutive&&items[0].0==1&&items.len()>=2&&valid_items;
        let safe=grouped||(prefix_text.is_empty()&&(prose||calculation||(consecutive&&items.len()>1)));if !safe{result.push(source[index].clone());index+=1;continue}
        if !prefix.is_empty()&&!prefix_text.is_empty(){result.push(Node{tag:"p".into(),attrs:paragraph.attrs.clone(),children:prefix}.into())}
        let mut cells=Vec::new();for(number,body)in items{let mut label=with_class("span","item-label subquestion-label",vec![Tree::Text(format!("({number})"))]);label.set_attr("data-math-role","abbreviation");if grouped{let prompt=with_class("p","calculation-prompt",vec![label.into(),with_class("span","item-body",body).into()]);cells.push(with_class("div","math-item",vec![prompt.into()]).into())}else{let mut children=vec![label.into()];children.extend(body);result.push(Node{tag:"p".into(),attrs:paragraph.attrs.clone(),children}.into())}}
        if grouped{result.push(with_class("div","subitems cols2 calculation-items",cells).into())}index=cursor;
    }
    merge_adjacent_calculation_groups(&mut result);
    root.children=result;
}
pub fn configure_calculations(pages:&mut[Node],lines:u32,metrics:&impl super::PrintMetrics)->bool{
 configure_calculations_in(pages,lines,metrics,super::PAGE_WIDTH_MM)
}
pub(crate) fn configure_calculations_in(pages:&mut[Node],lines:u32,metrics:&impl super::PrintMetrics,width:f64)->bool{
 fn has_blank(node:&Node)->bool{node.has_class("blank")||node.has_class("answer-parentheses")||node.children.iter().filter_map(Tree::element).any(has_blank)}
 fn visit(node:&mut Node,lines:u32,metrics:&impl super::PrintMetrics,found:&mut bool,width:f64){
  if node.has_class("calculation-items"){
   *found=true;for cell in node.children.iter_mut().filter_map(Tree::element_mut){cell.children.retain(|child|!child.has_class("calculation-space"));cell.attrs.retain(|(k,_)|k!="data-print-span");}
   let cells=node.children.iter().filter_map(Tree::element).cloned().collect::<Vec<_>>();let mut columns=super::answer_space::option_columns(&cells,width/super::PT_MM,metrics,super::FONT_PT,12.,&[]).unwrap_or(1).min(2);
   // When an all-2-column layout fails only because one or more items exceed half
   // width, allow mixed rows (adjacent short pairs in 2 columns + wide items spanning
   // 2 columns in original order) provided at least one pair actually saves a row.
   if columns==1&&cells.len()>=3{
    let half_pt=(width/super::PT_MM)/2.0;
    if let Some(fits)=cells.iter().map(|c|super::answer_space::item_fits_width(c,half_pt,metrics,super::FONT_PT,12.)).collect::<Option<Vec<bool>>>(){
     let(mut i,mut paired)=(0,0usize);
     while i<fits.len(){
      if fits[i]&&i+1<fits.len()&&fits[i+1]{paired+=1;i+=2;}else{i+=1;}
     }
     if paired>=1{
      columns=2;
      let mut idx=0usize;
      for cell in node.children.iter_mut().filter_map(Tree::element_mut){
       if !fits[idx]{cell.set_attr("data-print-span","2");}
       idx+=1;
      }
     }
    }
   }
   node.set_attr("class",format!("subitems cols{columns} calculation-items"));node.set_attr("data-print-columns",columns.to_string());
   for cell in node.children.iter_mut().filter_map(Tree::element_mut){if lines>0&&!has_blank(cell){let mut space=with_class("div","calculation-space",Vec::new());space.set_attr("data-answer-lines",lines.to_string());cell.children.push(space.into());}}
  }
  for child in node.children.iter_mut().filter_map(Tree::element_mut){visit(child,lines,metrics,found,width)}
 }
 let(mut found,mut last)=(false,false);for page in pages{visit(page,lines,metrics,&mut found,width);if let Some(meaningful)=page.children.iter().rev().find(|tree|tree.element().is_some()||!tree.text().trim_matches(whitespace).is_empty()){last=meaningful.has_class("calculation-items")}}
 found&&last
}
#[cfg(test)]mod configuration_tests{#[test]fn working_areas_match_python(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["configured_calculations"].as_array().unwrap(){let mut tree=crate::export_tree::parse(case["source"].as_str().unwrap());super::normalize_numbered_exercises(&mut tree);let mut pages=vec![tree];let actual=super::configure_calculations(&mut pages,case["lines"].as_u64().unwrap()as u32,&crate::print_rules::answer_space::tests::Metrics);assert_eq!(pages[0].serialize(),case["expected"].as_str().unwrap(),"{case}");assert_eq!(actual,case["tail"].as_bool().unwrap());}}}
#[cfg(test)]mod tests{
    #[test]fn fixed_calculation_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["calculations"].as_array().unwrap(){let mut root=crate::export_tree::parse(case["source"].as_str().unwrap());super::normalize_numbered_exercises(&mut root);assert_eq!(root.serialize(),case["expected"].as_str().unwrap(),"{}",case["source"]);}}
    #[test]fn source_badges_and_short_evaluations_enter_calculation_grid_while_prose_stays_rejected(){
        let with_badge = "<p>[教材<math><mrow><mi>P</mi><mn>147</mn></mrow></math>例2变式]计算:</p><p>(1)<math><mfrac><mi>a</mi><mi>b</mi></mfrac></math>;(2)[<math><mn>2025</mn></math>崇川期末]<math><mfrac><mi>x</mi><mi>y</mi></mfrac></math>;</p>";
        let mut root = crate::export_tree::parse(with_badge);
        super::normalize_numbered_exercises(&mut root);
        let out = root.serialize();
        assert!(out.contains("calculation-items"), "{out}");
        assert!(out.contains("崇川期末"), "Source badge must be preserved verbatim");

        let eval = "<p>先化简,再求值:</p><p>(1)<math><mfrac><mi>x</mi><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow></mfrac></math>,其中 <math><mi>x</mi><mo>=</mo><mo>−</mo><mfrac><mn>1</mn><mn>3</mn></mfrac></math>;(2)<math><mfrac><mi>x</mi><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></mfrac></math>,其中 <math><mi>x</mi><mo>=</mo><mfrac><mn>1</mn><mn>2026</mn></mfrac></math>.</p>";
        let mut root = crate::export_tree::parse(eval);
        super::normalize_numbered_exercises(&mut root);
        let out = root.serialize();
        assert!(out.contains("calculation-items"), "{out}");
        assert!(out.contains("2026"), "{out}");

        // Reject narrative prose, prose inside "其中", empty body after badge, and explanation prompts.
        for rejected in [
            "<p>计算：</p><p>(1)[2025期末]；(2)<math><mi>x</mi></math></p>",
            "<p>先化简，再求值：</p><p>(1)<math><mi>x</mi></math>，其中 <math><mi>x</mi></math> 是方程的根；(2)<math><mi>y</mi></math>，其中 <math><mi>y</mi><mo>=</mo><mn>1</mn></math>.</p>",
            "<p>请说明为何不能直接计算：</p><p>(1)<math><mi>x</mi><mo>+</mo><mn>1</mn></math>；(2)<math><mi>x</mi><mo>−</mo><mn>1</mn></math>.</p>",
            "<p>计算：</p><p>(1)[2025期末]求三角形面积；(2)<math><mi>x</mi><mo>+</mo><mn>1</mn></math></p>",
        ] {
            let mut root = crate::export_tree::parse(rejected);
            super::normalize_numbered_exercises(&mut root);
            assert!(!root.serialize().contains("calculation-items"), "Must not group prose: {rejected}");
        }
    }

    #[test]
    fn mixed_pair_and_wide_calculation_items_span_wide_items_in_order() {
        let wide_body = "[2026 启东期末长题干来源标注测试超半栏宽占位符占位符] <math><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow></math>";
        let short_short_wide = format!(
            "<p>计算：</p><div class=\"subitems calculation-items\"><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(1)</span><span class=\"item-body\"><math><mrow><mn>2</mn><mi>x</mi></mrow></math>；</span></span></div><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(2)</span><span class=\"item-body\"><math><mrow><mn>3</mn><mi>y</mi></mrow></math>；</span></span></div><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(3)</span><span class=\"item-body\">{wide_body}.</span></span></div></div>"
        );
        let mut pages = vec![crate::export_tree::parse(&short_short_wide)];
        assert!(super::configure_calculations(
            &mut pages,
            3,
            &crate::print_rules::answer_space::tests::Metrics
        ));
        let out = pages[0].serialize();
        assert!(out.contains("data-print-columns=\"2\""), "{out}");
        assert_eq!(out.matches("data-print-span=\"2\"").count(), 1, "{out}");

        // Wide + short + wide has zero adjacent short pairs -> must stay 1-column.
        let wide_short_wide = format!(
            "<p>计算：</p><div class=\"subitems calculation-items\"><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(1)</span><span class=\"item-body\">{wide_body}；</span></span></div><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(2)</span><span class=\"item-body\"><math><mrow><mn>3</mn><mi>y</mi></mrow></math>；</span></span></div><div class=\"math-item\"><span class=\"calculation-prompt\"><span class=\"item-label\">(3)</span><span class=\"item-body\">{wide_body}.</span></span></div></div>"
        );
        let mut pages2 = vec![crate::export_tree::parse(&wide_short_wide)];
        assert!(super::configure_calculations(
            &mut pages2,
            3,
            &crate::print_rules::answer_space::tests::Metrics
        ));
        let out2 = pages2[0].serialize();
        assert!(out2.contains("data-print-columns=\"1\""), "{out2}");
        assert!(!out2.contains("data-print-span="), "{out2}");
    }

    #[test]
    fn common_denominator_fraction_lists_group_strictly_and_reject_prose_or_blanks() {
        for valid in [
            "<p>通分:</p><p><math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mfrac><mn>2</mn><mrow><mn>3</mn><mi>a</mi></mrow></mfrac></mrow></math>与<math><mrow><mfrac><mn>3</mn><mrow><mn>4</mn><mi>a</mi><msup><mi>b</mi><mn>2</mn></msup></mrow></mfrac></mrow></math>;<math><mrow><mo>(</mo><mn>2</mn><mo>)</mo><mfrac><mn>1</mn><mrow><mi>x</mi><mo>−</mo><mi>y</mi></mrow></mfrac></mrow></math>与<math><mrow><mfrac><mn>2</mn><mrow><msup><mi>x</mi><mn>2</mn></msup><mo>−</mo><msup><mi>y</mi><mn>2</mn></msup></mrow></mfrac></mrow></math>.</p>",
            "<p>[教材P145变式]通分:</p><p><math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mo>−</mo><mfrac><mrow><mn>2</mn><mi>y</mi></mrow><mrow><mn>3</mn><mi>a</mi></mrow></mfrac></mrow></math>和<math><mrow><mfrac><mrow><mn>5</mn><mi>b</mi></mrow><mrow><mn>8</mn><mi>y</mi></mrow></mfrac></mrow></math>;<math><mrow><mo>(</mo><mn>2</mn><mo>)</mo><mfrac><mi>a</mi><mi>x</mi></mfrac></mrow></math>,<math><mrow><mfrac><mi>b</mi><mi>y</mi></mfrac></mrow></math>,<math><mrow><mfrac><mi>c</mi><mi>z</mi></mfrac></mrow></math>.</p>",
        ] {
            let mut root = crate::export_tree::parse(valid);
            super::normalize_numbered_exercises(&mut root);
            let out = root.serialize();
            assert!(out.contains("calculation-items"), "Expected grouping for: {out}");
        }

        for rejected in [
            "<p>通分:</p><p>(1)把几个异分母分式化为<span class=\"blank\"></span>的分式；(2)最简公分母是<span class=\"blank\"></span>.</p>",
            "<p>通分:</p><p>(1)<math><mfrac><mn>1</mn><mi>x</mi></mfrac></math>与<math><mfrac><mn>2</mn><mi>y</mi></mfrac></math>的和；(2)<math><mfrac><mn>1</mn><mi>a</mi></mfrac></math>与<math><mfrac><mn>2</mn><mi>b</mi></mfrac></math>.</p>",
            "<p>计算:</p><p>(1)<math><mfrac><mn>1</mn><mi>x</mi></mfrac></math>与<math><mfrac><mn>2</mn><mi>y</mi></mfrac></math>；(2)<math><mfrac><mn>1</mn><mi>a</mi></mfrac></math>与<math><mfrac><mn>2</mn><mi>b</mi></mfrac></math>.</p>",
            "<p>通分:</p><p>(1)<math><mfrac><mn>1</mn><mi>a</mi></mfrac></math>,<math><mfrac><mn>1</mn><mi>b</mi></mfrac></math>,<math><mfrac><mn>1</mn><mi>c</mi></mfrac></math>,<math><mfrac><mn>1</mn><mi>d</mi></mfrac></math>;(2)<math><mfrac><mn>1</mn><mi>x</mi></mfrac></math>与<math><mfrac><mn>1</mn><mi>y</mi></mfrac></math>.</p>",
        ] {
            let mut root = crate::export_tree::parse(rejected);
            super::normalize_numbered_exercises(&mut root);
            assert!(
                !root.serialize().contains("calculation-items"),
                "Must not group invalid common-denominator item: {rejected}"
            );
        }
    }
}
