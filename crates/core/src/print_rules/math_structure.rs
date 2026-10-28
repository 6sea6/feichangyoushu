use crate::export_tree::{Node,Tree};
const LINEAR:&[&str]=&["math","mrow","mstyle","mpadded","mphantom","mtd","msqrt","menclose"];
fn closing(opening:&str)->Option<&'static str>{match opening{"("=>Some(")"),"["=>Some("]"),"{"=>Some("}"),"（"=>Some("）"),"［"=>Some("］"),"｛"=>Some("｝"),_=>None}}
fn is_closing(value:&str)->bool{[")","]","}","）","］","｝"].contains(&value)}
fn fence(tree:&Tree)->String{tree.element().filter(|node|node.tag=="mo").map_or_else(String::new,|node|node.text().trim().to_owned())}
fn walk(node:&mut Node,in_math:bool)->usize {
    let in_math=in_math||node.tag=="math";let mut repaired=0;
    for child in &mut node.children {if let Some(child)=child.element_mut(){repaired+=walk(child,in_math)}}
    if !in_math||!LINEAR.contains(&node.tag.as_str()){return repaired}
    let mut index=0;
    while index<node.children.len(){
        let Some(script)=node.children[index].element().filter(|n|["msup","msub","msubsup"].contains(&n.tag.as_str())&&!n.children.is_empty())else{index+=1;continue};
        let close=fence(&script.children[0]);if !is_closing(&close){index+=1;continue}
        let mut stack=vec![close];let mut start=None;
        for position in (0..index).rev(){let token=fence(&node.children[position]);if is_closing(&token){stack.push(token)}else if let Some(expected)=closing(&token){if stack.last().is_none_or(|last|last!=expected){break}stack.pop();if stack.is_empty(){start=Some(position);break}}}
        let Some(start)=start else{index+=1;continue};
        let mut script=script.clone();let mut grouped=node.children[start..index].to_vec();grouped.push(script.children[0].clone());script.children[0]=Node{tag:"mrow".into(),attrs:Vec::new(),children:grouped}.into();
        node.children.splice(start..=index,[script.into()]);repaired+=1;index=start+1;
    }
    repaired
}
pub fn normalize_math_tree(root:&mut Node)->usize {walk(root,false)}
pub fn normalize_math_groups(source:&str)->String {let mut root=crate::export_tree::parse(source);if normalize_math_tree(&mut root)==0{source.into()}else{root.serialize()}}
#[cfg(test)]mod tests{#[test]fn fixed_math_group_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["math"].as_array().unwrap(){assert_eq!(super::normalize_math_groups(case["source"].as_str().unwrap()),case["expected"].as_str().unwrap(),"{}",case["source"]);}}}
