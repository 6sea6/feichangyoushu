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
pub fn normalize_numbered_exercises(root:&mut Node){
    if ["options","subitems","source-panel"].iter().any(|class|root.has_class(class)){return}
    for child in &mut root.children{if let Some(child)=child.element_mut(){normalize_numbered_exercises(child)}}
    let source=std::mem::take(&mut root.children);let mut result:Vec<Tree>=Vec::new();let mut index=0;
    while index<source.len(){
        let paragraph=source[index].element().filter(|node|node.tag=="p");let Some((prefix,mut items))=paragraph.and_then(parts)else{result.push(source[index].clone());index+=1;continue};let paragraph=paragraph.unwrap();let prefix_text=text(&prefix).trim_matches(whitespace).to_owned();
        let previous=result.iter().rev().find(|node|node.element().is_some()||!node.text().trim_matches(whitespace).is_empty());let introduction=if !prefix_text.is_empty(){prefix_text.clone()}else{previous.and_then(Tree::element).filter(|node|node.tag=="p").map_or_else(String::new,|node|node.text().trim_matches(whitespace).to_owned())};
        static COMPUTATION:OnceLock<regex::Regex>=OnceLock::new();let calculation=COMPUTATION.get_or_init(||regex::Regex::new(r"(?:计算|化简|求值|解(?:下列)?(?:方程(?:组)?|不等式(?:组)?)|分解因式|因式分解|通分|约分)[\s\x1c-\x1f]*[:：。]?[\s\x1c-\x1f]*$").unwrap()).is_match(&introduction);
        let mut cursor=index+1;while cursor<source.len(){let following=&source[cursor];if matches!(following,Tree::Text(value)if value.trim_matches(whitespace).is_empty()){cursor+=1;continue}let other=following.element().filter(|n|n.tag=="p").and_then(parts);let Some((other_prefix,other_items))=other else{break};if !text(&other_prefix).trim_matches(whitespace).is_empty()||other_items[0].0!=items.last().unwrap().0+1{break}items.extend(other_items);cursor+=1;}
        let consecutive=items.iter().enumerate().all(|(i,(n,_))|*n==items[0].0+i);let prose=items.iter().any(|(_,body)|text(body).chars().any(|ch|('\u{3400}'..='\u{9fff}').contains(&ch)));let grouped=calculation&&consecutive&&items[0].0==1&&items.len()>=2&&!prose;
        let safe=grouped||(prefix_text.is_empty()&&(prose||calculation||(consecutive&&items.len()>1)));if !safe{result.push(source[index].clone());index+=1;continue}
        if !prefix.is_empty()&&!prefix_text.is_empty(){result.push(Node{tag:"p".into(),attrs:paragraph.attrs.clone(),children:prefix}.into())}
        let mut cells=Vec::new();for(number,body)in items{let mut label=with_class("span","item-label subquestion-label",vec![Tree::Text(format!("({number})"))]);label.set_attr("data-math-role","abbreviation");if grouped{let prompt=with_class("p","calculation-prompt",vec![label.into(),with_class("span","item-body",body).into()]);cells.push(with_class("div","math-item",vec![prompt.into()]).into())}else{let mut children=vec![label.into()];children.extend(body);result.push(Node{tag:"p".into(),attrs:paragraph.attrs.clone(),children}.into())}}
        if grouped{result.push(with_class("div","subitems cols2 calculation-items",cells).into())}index=cursor;
    }
    root.children=result;
}
pub fn configure_calculations(pages:&mut[Node],lines:u32,metrics:&impl super::PrintMetrics)->bool{
 configure_calculations_in(pages,lines,metrics,super::PAGE_WIDTH_MM)
}
pub(crate) fn configure_calculations_in(pages:&mut[Node],lines:u32,metrics:&impl super::PrintMetrics,width:f64)->bool{
 fn has_blank(node:&Node)->bool{node.has_class("blank")||node.has_class("answer-parentheses")||node.children.iter().filter_map(Tree::element).any(has_blank)}
 fn visit(node:&mut Node,lines:u32,metrics:&impl super::PrintMetrics,found:&mut bool,width:f64){
  if node.has_class("calculation-items"){
   *found=true;for cell in node.children.iter_mut().filter_map(Tree::element_mut){cell.children.retain(|child|!child.has_class("calculation-space"));}
   let cells=node.children.iter().filter_map(Tree::element).cloned().collect::<Vec<_>>();let columns=super::answer_space::option_columns(&cells,width/super::PT_MM,metrics,super::FONT_PT,8.,&[]).unwrap_or(1).min(2);
   node.set_attr("class",format!("subitems cols{columns} calculation-items"));node.set_attr("data-print-columns",columns.to_string());
   for cell in node.children.iter_mut().filter_map(Tree::element_mut){if lines>0&&!has_blank(cell){let mut space=with_class("div","calculation-space",Vec::new());space.set_attr("data-answer-lines",lines.to_string());cell.children.push(space.into());}}
  }
  for child in node.children.iter_mut().filter_map(Tree::element_mut){visit(child,lines,metrics,found,width)}
 }
 let(mut found,mut last)=(false,false);for page in pages{visit(page,lines,metrics,&mut found,width);if let Some(meaningful)=page.children.iter().rev().find(|tree|tree.element().is_some()||!tree.text().trim_matches(whitespace).is_empty()){last=meaningful.has_class("calculation-items")}}
 found&&last
}
#[cfg(test)]mod configuration_tests{#[test]fn working_areas_match_python(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["configured_calculations"].as_array().unwrap(){let mut tree=crate::export_tree::parse(case["source"].as_str().unwrap());super::normalize_numbered_exercises(&mut tree);let mut pages=vec![tree];let actual=super::configure_calculations(&mut pages,case["lines"].as_u64().unwrap()as u32,&crate::print_rules::answer_space::tests::Metrics);assert_eq!(pages[0].serialize(),case["expected"].as_str().unwrap(),"{case}");assert_eq!(actual,case["tail"].as_bool().unwrap());}}}
#[cfg(test)]mod tests{#[test]fn fixed_calculation_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["calculations"].as_array().unwrap(){let mut root=crate::export_tree::parse(case["source"].as_str().unwrap());super::normalize_numbered_exercises(&mut root);assert_eq!(root.serialize(),case["expected"].as_str().unwrap(),"{}",case["source"]);}}}
