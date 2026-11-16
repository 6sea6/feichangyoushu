use crate::export_tree::{Node,Tree};
use super::{node,whitespace};
use regex::Regex;

#[derive(Clone)]enum Part{Content(Tree),Label(char,String)}
fn linear_parts(source:&Tree)->Vec<Part>{
    if let Tree::Text(text)=source{
        static OPTION_PART:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
        let pattern=OPTION_PART.get_or_init(||Regex::new(r"[（(]\s*([ABCD])\s*[）)]|([ABCD])[.．、]").unwrap());let mut result=vec![];let mut start=0;
        for found in pattern.captures_iter(text){let full=found.get(0).unwrap();if text[..full.start()].chars().next_back().is_some_and(|character|character.is_ascii_alphanumeric()){continue;}result.push(Part::Content(Tree::Text(text[start..full.start()].into())));result.push(Part::Label(found.get(1).or_else(||found.get(2)).unwrap().as_str().chars().next().unwrap(),full.as_str().into()));start=full.end();}
        result.push(Part::Content(Tree::Text(text[start..].into())));return result;
    }
    let current=source.element().unwrap();if !["root","p","span","math","mrow"].contains(&current.tag.as_str()){return vec![Part::Content(source.clone())];}
    let mut parts=vec![];let mut index=0;
    while index<current.children.len(){
        if ["math","mrow"].contains(&current.tag.as_str())&&index+2<current.children.len(){let trio=&current.children[index..index+3];if let (Some(left),Some(middle),Some(right))=(trio[0].element(),trio[1].element(),trio[2].element()){
            let label=middle.text();if left.tag=="mo"&&["(","（"].contains(&left.text().as_str())&&["mi","mtext"].contains(&middle.tag.as_str())&&label.chars().count()==1&&"ABCD".contains(&label)&&right.tag=="mo"&&[")","）"].contains(&right.text().as_str()){parts.push(Part::Label(label.chars().next().unwrap(),trio.iter().map(Tree::text).collect()));index+=3;continue;}
        }}
        parts.extend(linear_parts(&current.children[index]));index+=1;
    }
    let mut result=vec![];let mut children=vec![];
    fn flush(current:&Node,children:&mut Vec<Tree>,out:&mut Vec<Part>){if children.is_empty(){return;}let children=std::mem::take(children);if current.tag=="root"{out.extend(children.into_iter().map(Part::Content));}else{let mut wrapper=current.clone();wrapper.children=children;out.push(Part::Content(wrapper.into()));}}
    for part in parts{match part{Part::Label(..)=>{flush(current,&mut children,&mut result);result.push(part);},Part::Content(child)=>children.push(child)}}flush(current,&mut children,&mut result);result
}
pub(super) fn group_inline(root:&mut Node){
    if root.has_class("options")||root.has_class("subitems"){return;}
    for child in root.children.iter_mut().filter_map(Tree::element_mut){group_inline(child);}
    let source=std::mem::take(&mut root.children);let mut result=vec![];let mut index=0;
    while index<source.len(){
        if source[index].element().is_none_or(|node|node.tag!="p"){result.push(source[index].clone());index+=1;continue;}
        let mut cursor=index;let mut parts=vec![];let mut matched=false;
        while cursor<source.len(){
            if matches!(&source[cursor],Tree::Text(text) if text.chars().all(whitespace)){cursor+=1;continue;}
            let Some(paragraph)=source[cursor].element().filter(|node|node.tag=="p")else{break;};
            let section=linear_parts(&node("root",&[],paragraph.children.clone()).into());if !section.iter().any(|part|matches!(part,Part::Label(..))){break;}
            parts.extend(section);let meaningful=parts.iter().filter(|part|!matches!(part,Part::Content(Tree::Text(text)) if text.chars().all(whitespace))).cloned().collect::<Vec<_>>();let labels=meaningful.iter().filter_map(|part|if let Part::Label(label,_)=part{Some(*label)}else{None}).collect::<Vec<_>>();
            if !matches!(meaningful.first(),Some(Part::Label(..)))||labels.len()>4||labels.iter().copied().ne("ABCD".chars().take(labels.len())){break;}
            cursor+=1;
            if labels.len()==4{let mut cells:Vec<Node>=vec![];for part in meaningful{match part{Part::Label(_,text)=>cells.push(node("div",&[("class","option")],vec![node("span",&[("class","option-label"),("data-math-role","abbreviation")],vec![Tree::Text(text)]).into()])),Part::Content(child)=>cells.last_mut().unwrap().children.push(child)}}result.push(node("div",&[("class","options auto-options")],cells.into_iter().map(Tree::from).collect()).into());index=cursor;matched=true;break;}
        }
        if !matched{result.push(source[index].clone());index+=1;}
    }
    root.children=result;
}
fn explicit_label(tree:&Tree)->String{let Some(current)=tree.element().filter(|node|node.tag=="p"&&node.has_class("option"))else{return String::new();};current.children.iter().filter_map(Tree::element).find(|node|node.has_class("option-label")).map(|node|node.text().trim_matches(whitespace).trim_end_matches(['.','．','、',':','：']).to_owned()).unwrap_or_default()}
pub(super) fn group_explicit(root:&mut Node){
    for child in root.children.iter_mut().filter_map(Tree::element_mut){group_explicit(child);}if root.has_class("options"){return;}
    let source=std::mem::take(&mut root.children);let mut result=vec![];let mut index=0;
    while index<source.len(){let mut cursor=index;let mut choices=vec![];for expected in "ABCD".chars(){while cursor<source.len()&&matches!(&source[cursor],Tree::Text(text) if text.chars().all(whitespace)){cursor+=1;}if cursor>=source.len()||explicit_label(&source[cursor])!=expected.to_string(){break;}choices.push(source[cursor].clone());cursor+=1;}if choices.len()==4{result.push(node("div",&[("class","options auto-options")],choices).into());index=cursor;}else{result.push(source[index].clone());index+=1;}}
    root.children=result;
}
fn find_class<'a>(root:&'a Node,class:&str)->Option<&'a Node>{if root.has_class(class){return Some(root);}root.children.iter().filter_map(Tree::element).find_map(|child|find_class(child,class))}
fn find_class_mut<'a>(root:&'a mut Node,class:&str)->Option<&'a mut Node>{if root.has_class(class){return Some(root);}root.children.iter_mut().filter_map(Tree::element_mut).find_map(|child|find_class_mut(child,class))}
fn collect_class(root:&Node,class:&str,out:&mut Vec<Node>){if root.has_class(class){out.push(root.clone());}for child in root.children.iter().filter_map(Tree::element){collect_class(child,class,out);}}
pub(super) fn group_graphics(root:&mut Node){
    let mut figures=vec![];collect_class(root,"option-figure",&mut figures);
    let labels=find_class(root,"graphic-label-row").map(|node|node.children.iter().filter_map(Tree::element).cloned().collect::<Vec<_>>());
    // Some classroom authors used option-figure merely to put diagrams in a
    // horizontal row. An explicit diagram caption is positive semantic evidence;
    // the CSS class alone must not turn 图1/图2 into answer choices.
    static CHOICE_LABEL:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
    let choice_label=CHOICE_LABEL.get_or_init(||Regex::new(r"^[（(]?[A-D][）)]?[.．、:：]?$").unwrap());
    let bound_options=labels.as_ref().is_some_and(|cells|!figures.is_empty()&&cells.len()==figures.len()&&cells.iter().all(|cell|{
        let label=find_class(cell,"item-label").or_else(||find_class(cell,"option-label")).unwrap_or(cell);
        choice_label.is_match(label.text().trim())
    }));
    static DIAGRAM_LABEL:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
    let diagram_label=DIAGRAM_LABEL.get_or_init(||Regex::new(r"^图\s*(?:[0-9]+(?:[-－][0-9]+)?|[一二三四五六七八九十]+|[①②③④⑤⑥⑦⑧⑨⑩])$").unwrap());
    fn release(n:&mut Node,protected:bool,diagram_label:&Regex){
        let protected=protected||n.has_class("options")||n.has_class("graphic-options")||n.attr("data-print-role")==Some("option");
        if !protected&&n.has_class("option-figure")&&find_class(n,"figure-caption").is_some_and(|c|diagram_label.is_match(c.text().trim())){
            let classes=n.attr("class").unwrap_or("").split_whitespace().filter(|c|*c!="option-figure").collect::<Vec<_>>().join(" ");n.set_attr("class",classes);
        }
        for c in n.children.iter_mut().filter_map(Tree::element_mut){release(c,protected,diagram_label);}
    }
    if !bound_options{release(root,false,&diagram_label);}
    figures.clear();collect_class(root,"option-figure",&mut figures);
    if let Some(cells)=labels.filter(|cells|!figures.is_empty()&&cells.len()==figures.len()){
        for (cell,figure) in cells.iter().zip(&mut figures){let label=find_class(cell,"item-label").or_else(||find_class(cell,"option-label")).unwrap_or(cell);let trimmed=|value:String|value.trim_matches(whitespace).trim_end_matches(['.','．','、']).to_owned();figure.children.retain(|child|!child.element().is_some_and(|caption|caption.has_class("figure-caption")&&trimmed(caption.text())==trimmed(label.text())));figure.children.push(node("div",&[("class","figure-caption option-description")],cell.children.clone()).into());}
        fn remove(root:&mut Node){root.children.retain(|child|!child.has_class("option-figure"));for child in root.children.iter_mut().filter_map(Tree::element_mut){remove(child);}}
        remove(root);if let Some(labels)=find_class_mut(root,"graphic-label-row"){labels.set_attr("class","options graphic-options");labels.children=figures.into_iter().map(Tree::from).collect();}
    }
    let loose=root.children.iter().filter(|child|child.has_class("option-figure")).cloned().collect::<Vec<_>>();if !loose.is_empty(){let position=root.children.iter().position(|child|child.has_class("option-figure")).unwrap();root.children.retain(|child|!child.has_class("option-figure"));root.children.insert(position,node("div",&[("class","options graphic-options")],loose).into());}
}

#[cfg(test)]mod tests{
    #[test]fn numbered_diagrams_release_legacy_option_styling_but_real_choices_remain(){
        let group=|id:&str,label:&str,role:&str|format!("<div class=\"figure-group option-figure\" data-figure-id=\"{id}\" {role}><img src=\"/assets/x.png\"><div class=\"figure-caption\">{label}</div></div>");
        for label in ["图1","图 2","图三","图17-2"]{
            let source=group("source",label,"");let out=crate::print_content::normalize_print_html(&source,None).unwrap();assert!(!out.contains("option-figure"));assert!(out.contains("data-print-role=\"diagram\""));
            for protected in [group("choice",label,"data-print-role=\"option\""),format!("<div class=\"options\">{source}</div>"),format!("<div class=\"graphic-label-row\"><div><span class=\"item-label\">A.</span></div></div>{source}")]{let out=crate::print_content::normalize_print_html(&protected,None).unwrap();assert!(out.contains("option-figure"),"{protected}");}
        }
        for label in ["A.","B","无明确编号"]{assert!(crate::print_content::normalize_print_html(&group("choice",label,""),None).unwrap().contains("option-figure"));}
    }
}
