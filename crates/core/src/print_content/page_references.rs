use crate::export_tree::{Node,Tree};
use std::collections::{HashMap,HashSet};
use regex::Regex;
use super::{node,whitespace};
struct Leaf{start:usize,end:usize,path:Vec<usize>,parent:Vec<usize>,ancestors:Vec<Vec<usize>>,text:String}
fn at<'a>(root:&'a Node,path:&[usize])->&'a Node{if let Some((first,rest))=path.split_first(){at(root.children[*first].element().unwrap(),rest)}else{root}}
fn collect(root:&Node,path:&mut Vec<usize>,ancestors:&mut Vec<Vec<usize>>,tape:&mut String,leaves:&mut Vec<Leaf>){
    if ["msub","msup","msubsup","mfrac","msqrt","mroot","mmultiscripts","annotation","svg","script","style"].contains(&root.tag.as_str()){tape.push('\u{fffc}');return;}
    let block=["p","div","section","li","td","th","h1","h2","h3","br"].contains(&root.tag.as_str());if block{tape.push('\n');}
    ancestors.push(path.clone());
    for (index,child) in root.children.iter().enumerate(){path.push(index);match child{Tree::Text(text)=>{let start=tape.len();tape.push_str(text);let mut parent=path.clone();parent.pop();leaves.push(Leaf{start,end:tape.len(),path:path.clone(),parent,ancestors:ancestors.clone(),text:text.clone()});},Tree::Element(child)=>collect(child,path,ancestors,tape,leaves)}path.pop();}
    ancestors.pop();if block{tape.push('\n');}
}
fn mark(current:&mut Node){current.set_attr("data-math-role","abbreviation");current.set_attr("mathvariant","normal");let mut classes=current.attr("class").unwrap_or("").split_whitespace().filter(|class|*class!="math-letter").map(str::to_owned).collect::<Vec<_>>();classes.sort();classes.dedup();if classes.is_empty(){current.attrs.retain(|(key,_)|key!="class");}else{current.set_attr("class",classes.join(" "));}}
pub(super) fn normalize(root:&mut Node){
    static REFS:std::sync::OnceLock<(Regex,Regex,Regex,Regex,Regex)>=std::sync::OnceLock::new();
    let (pattern,full,fragment,marker_only,cue)=REFS.get_or_init(||{
        let reference=r"[Pp]{1,2}\.?\s*\d+(?:\s*[–—\-~～至、,，]\s*\d+)*";
        (
            Regex::new(r"(?P<marker>[Pp]{1,2}\.?)\s*\d+(?:\s*[–—\-~～至、,，]\s*\d+)*").unwrap(),
            Regex::new(&format!("^(?:{reference})$")).unwrap(),
            Regex::new(r"^(?:[Pp]{1,2}\.?|\d+|[.\s]+)$").unwrap(),
            Regex::new(r"^[Pp]{1,2}\.?\s*\d*$").unwrap(),
            Regex::new(r"(?:教+材+|课+本+|教+科+书+|参考书|参见|参考|见)\s*$").unwrap(),
        )
    });
    let mut tape=String::new();let mut leaves=vec![];collect(root,&mut vec![],&mut vec![],&mut tape,&mut leaves);
    let mut edits:HashMap<Vec<usize>,Vec<(usize,usize)>>=HashMap::new();let mut marks=HashSet::new();
    for matched in pattern.captures_iter(&tape){let found=matched.get(0).unwrap();let ascii_word=|character:char|character.is_ascii_alphanumeric()||character=='_';if tape[..found.start()].chars().next_back().is_some_and(ascii_word)||tape[found.end()..].chars().next().is_some_and(ascii_word){continue;}
        let before=tape[..found.start()].rsplit('\n').next().unwrap_or("");let after=&tape[found.end()..];if !cue.is_match(before)&&!after.starts_with('页')&&!matched["marker"].contains('.'){continue;}
        let affected=leaves.iter().filter(|leaf|leaf.start<found.end()&&leaf.end>found.start()).collect::<Vec<_>>();
        let invalid=affected.iter().flat_map(|leaf|leaf.ancestors.iter()).any(|path|{let current=at(root,path);current.tag=="math"&&!full.is_match(current.text().trim_matches(whitespace))&&!fragment.is_match(&current.text())});if invalid{continue;}
        for leaf in affected{let parent=at(root,&leaf.parent);if ["mn","mo"].contains(&parent.tag.as_str())||parent.attr("data-math-role")==Some("abbreviation")&&parent.attr("mathvariant")==Some("normal"){continue;}
            if ["mi","mtext"].contains(&parent.tag.as_str()){if marker_only.is_match(&parent.text()){marks.insert(leaf.parent.clone());}continue;}
            let left=found.start().saturating_sub(leaf.start);let right=found.end().min(leaf.end)-leaf.start;if left<=right&&right<=leaf.text.len(){edits.entry(leaf.path.clone()).or_default().push((left,right));}
        }
    }
    fn apply(root:&mut Node,path:&mut Vec<usize>,marks:&HashSet<Vec<usize>>,edits:&HashMap<Vec<usize>,Vec<(usize,usize)>>){
        if marks.contains(path){root.tag="mtext".into();mark(root);}
        let source=std::mem::take(&mut root.children);let mut children=vec![];
        for (index,mut child) in source.into_iter().enumerate(){path.push(index);if let Tree::Text(text)=&child{if let Some(ranges)=edits.get(path){let mut start=0;for (left,right) in ranges{if *left<start{continue;}children.push(Tree::Text(text[start..*left].into()));let mut marked=node(if ["math","mrow"].contains(&root.tag.as_str()){"mtext"}else{"span"},&[],vec![Tree::Text(text[*left..*right].into())]);mark(&mut marked);children.push(marked.into());start=*right;}children.push(Tree::Text(text[start..].into()));path.pop();continue;}}else if let Tree::Element(node)=&mut child{apply(node,path,marks,edits);}children.push(child);path.pop();}root.children=children;
    }
    apply(root,&mut vec![],&marks,&edits);
}
