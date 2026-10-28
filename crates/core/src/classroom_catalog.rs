//! Shared classroom directory rules, ported from backend/course_catalog.py.
use std::collections::HashMap;
use std::sync::OnceLock;
use regex::Regex;
use serde::{Serialize,Deserialize};
use serde_json::Value;
use crate::CoreError;

#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
pub struct CatalogNode{pub id:String,pub title:String,pub kind:String,pub context:String,pub children:Vec<CatalogNode>,pub questions:Vec<usize>}
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
pub struct CatalogBlock{pub title:String,pub questions:Vec<usize>}
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
pub struct CatalogColumn{pub base:String,pub title:String,pub blocks:Vec<CatalogBlock>}
#[derive(Clone,Debug,Default,PartialEq,Serialize,Deserialize)]
pub struct ColumnPlan{pub pages:Vec<Vec<CatalogColumn>>,pub column_height:f64}

#[derive(Deserialize)]
struct UnicodeData{wide:Vec<(u32,u32)>,decimal:Vec<u32>}
fn unicode()->&'static UnicodeData{static DATA:OnceLock<UnicodeData>=OnceLock::new();DATA.get_or_init(||serde_json::from_str(include_str!("../resources/classroom-unicode15.json")).expect("fixed Unicode15 classroom data"))}
fn whitespace(character:char)->bool{character.is_whitespace()||matches!(character,'\u{1c}'..='\u{1f}')}
fn repr(value:&Value,nested:bool)->String{match value{
    Value::String(text) if !nested=>text.clone(),
    Value::String(text)=>{let quote=if text.contains('\'')&&!text.contains('"'){'"'}else{'\''};let mut out=String::new();out.push(quote);for character in text.chars(){match character{'\\'=>out.push_str(r"\\"),'\n'=>out.push_str(r"\n"),'\r'=>out.push_str(r"\r"),'\t'=>out.push_str(r"\t"),character if character==quote=>{out.push('\\');out.push(character);},_=>out.push(character)}}out.push(quote);out},
    Value::Bool(value)=>if *value{"True"}else{"False"}.into(),Value::Null=>"None".into(),
    Value::Number(_)=>crate::compat_json::serialize(value,crate::compat_json::PythonJsonStyle::CourseCompact).unwrap_or_else(|_|value.to_string()),
    Value::Array(values)=>format!("[{}]",values.iter().map(|value|repr(value,true)).collect::<Vec<_>>().join(", ")),
    Value::Object(values)=>format!("{{{}}}",values.iter().map(|(key,value)|format!("{}: {}",repr(&Value::String(key.clone()),true),repr(value,true))).collect::<Vec<_>>().join(", ")),
}}
fn label_patterns()->&'static (Regex,Regex){
    static PATTERNS:OnceLock<(Regex,Regex)>=OnceLock::new();PATTERNS.get_or_init(||{
        let mut digits="[".to_owned();for start in &unicode().decimal{digits.push_str(&format!("\\u{{{start:x}}}-\\u{{{:x}}}",start+9));}digits.push(']');
        let space=r"[\s\x1c-\x1f]*";
        (Regex::new(&format!("^(?:第{space})?{digits}")).unwrap(),Regex::new(&format!("^第{space}({digits}+){space}题$")).unwrap())
    })
}
pub fn label(question:&Value,fallback:&str)->String{
    let mut selected=None;
    for field in ["label","number"]{if let Some(value)=question.get(field).filter(|value|!value.is_null()&&!value.is_boolean()){
        let text=repr(value,false);let text=text.trim_matches(whitespace);if !text.is_empty(){selected=Some(text.to_owned());break;}
    }}
    let selected=selected.unwrap_or_else(||fallback.into());
    label_patterns().1.captures(&selected).map(|capture|capture[1].to_owned()).unwrap_or(selected)
}
pub fn lines(text:&str,size:f64,width:f64)->usize{
    let units:f64=text.chars().map(|character|{
        let value=character as u32;let wide=unicode().wide.binary_search_by(|(low,high)|if *high<value{std::cmp::Ordering::Less}else if *low>value{std::cmp::Ordering::Greater}else{std::cmp::Ordering::Equal}).is_ok();
        if wide{1.0}else if whitespace(character){0.3}else{0.65}
    }).sum();
    ((units*size/width).ceil() as usize).max(1)
}
fn invalid(message:&str)->CoreError{CoreError::InvalidInput(message.into())}
fn section_blocks(node:&CatalogNode,parents:&[String],depth:usize,output:&mut Vec<CatalogBlock>)->Result<(),CoreError>{
    if depth>128{return Err(invalid("目录层级超出安全范围"));}
    if !node.questions.is_empty(){output.push(CatalogBlock{title:parents.join(" · "),questions:node.questions.clone()});}
    for child in &node.children{let mut parents=parents.to_vec();parents.push(child.title.clone());section_blocks(child,&parents,depth+1,output)?;}
    Ok(())
}
fn pack(groups:&[(String,Vec<CatalogBlock>)],slots:usize,height:f64,labels:&HashMap<usize,String>)->Result<Option<Vec<CatalogColumn>>,CoreError>{
    let width=(1452.0-20.0*(slots-1)as f64)/slots as f64-37.0;
    let touch_height=(44.0_f64/((1280.0_f64-138.0)/1600.0).min((720.0-24.0)/900.0)).ceil();
    let block_height=|block:&CatalogBlock|->Result<f64,CoreError>{
        let mut total=if block.title.is_empty(){0.0}else{lines(&block.title,22.0,width)as f64*28.6+16.0};
        for(index,questions)in block.questions.chunks(2).enumerate(){
            let mut largest=touch_height;
            for question in questions{let label=labels.get(question).ok_or_else(||invalid("目录题号标签缺失"))?;largest=largest.max(lines(label,24.0,(width-12.0)/2.0-22.0)as f64*29.0+24.0);}
            total+=largest;if index!=0{total+=12.0;}
        }Ok(total)
    };
    let used_height=|column:&CatalogColumn,blocks:&[CatalogBlock]|->Result<f64,CoreError>{let mut used=43.0+lines(&column.title,27.0,width)as f64*35.1+24.0;for block in blocks{used+=block_height(block)?;}Ok(used)};
    let mut result=Vec::new();
    for(heading,blocks)in groups{
        let mut column:Option<CatalogColumn>=None;
        for block in blocks{for question in &block.questions{
            let current=column.get_or_insert_with(||CatalogColumn{base:heading.clone(),title:heading.clone(),blocks:Vec::new()});
            let mut candidate=current.blocks.clone();
            if let Some(last)=candidate.last_mut().filter(|last|last.title==block.title){last.questions.push(*question);}else{candidate.push(CatalogBlock{title:block.title.clone(),questions:vec![*question]});}
            let count:usize=candidate.iter().map(|block|block.questions.len()).sum();
            if used_height(current,&candidate)?>height || count>10{
                if current.blocks.is_empty(){return Ok(None);}
                result.push(column.take().unwrap());
                column=Some(CatalogColumn{base:heading.clone(),title:heading.clone(),blocks:Vec::new()});
                candidate=vec![CatalogBlock{title:block.title.clone(),questions:vec![*question]}];
                if used_height(column.as_ref().unwrap(),&candidate)?>height{return Ok(None);}
            }
            column.as_mut().unwrap().blocks=candidate;
        }}
        if let Some(column)=column{result.push(column);}
    }
    Ok(Some(result))
}
pub fn plan_columns(node:&CatalogNode,has_sources:bool,labels:&HashMap<usize,String>)->Result<ColumnPlan,CoreError>{
    let context=!node.context.is_empty();
    let mut header=45.0+if context{29.0}else{0.0}+24.0+lines(&node.title,43.0,1452.0)as f64*55.9+27.0+22.0;
    if !context{header+=12.0;}
    let height=(697.0-header-if has_sources{94.0}else{30.0}).min(464.0);
    if height<150.0{return Err(invalid("目录题头过长，无法容纳题号；请保留合理的章节或课时名称"));}
    static CONTINUED:OnceLock<Regex>=OnceLock::new();let continued=CONTINUED.get_or_init(||Regex::new(r"[\s\x1c-\x1f]*[（(]续[）)][\s\x1c-\x1f]*$").unwrap());
    let mut groups=Vec::new();
    for child in &node.children{let mut blocks=Vec::new();section_blocks(child,&[],0,&mut blocks)?;groups.push((continued.replace(&child.title,"").into_owned(),blocks));}
    if !node.questions.is_empty(){groups.push(("题目".into(),vec![CatalogBlock{title:String::new(),questions:node.questions.clone()}]));}
    let mut slots=5;let mut columns=pack(&groups,slots,height,labels)?;
    if columns.is_none(){slots=1;columns=pack(&groups,slots,height,labels)?;}
    let columns=columns.ok_or_else(||invalid("目录栏目名称过长，无法容纳题号"))?;
    let mut pages:Vec<_>=columns.chunks(slots).map(|columns|columns.to_vec()).collect();if pages.is_empty(){pages.push(Vec::new());}
    Ok(ColumnPlan{pages,column_height:height})
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn labels_width_and_column_plans_match_isolated_python(){
        let fixture:Value=serde_json::from_str(include_str!("../tests/fixtures/python-classroom-catalog.json")).unwrap();
        for case in fixture["labels"].as_array().unwrap(){
            let mut question=case["question"].clone();
            let had_title=question.as_object_mut().unwrap().remove("title").is_some();
            let fallback=case["fallback"].as_str().unwrap();
            let expected=if had_title{Value::String(label(&question,fallback))}else{case["expected"].clone()};
            assert_eq!(label(&case["question"],fallback),expected,"{}",case["question"]);
        }
        for case in fixture["lines"].as_array().unwrap(){assert_eq!(lines(case["text"].as_str().unwrap(),case["size"].as_f64().unwrap(),case["width"].as_f64().unwrap()),case["expected"].as_u64().unwrap() as usize,"{}",case["text"]);}
        for case in fixture["plans"].as_array().unwrap(){
            let node:CatalogNode=serde_json::from_value(case["node"].clone()).unwrap();
            let labels=case["labels"].as_object().unwrap().iter().map(|(key,value)|(key.parse::<usize>().unwrap(),value.as_str().unwrap().to_owned())).collect();
            let result=plan_columns(&node,case["has_sources"].as_bool().unwrap(),&labels);
            if let Some(expected)=case["error"].as_str(){assert!(result.unwrap_err().to_string().contains(expected),"{}",case["name"]);}else{let plan=result.unwrap();assert!((plan.column_height-case["plan"]["column_height"].as_f64().unwrap()).abs()<1e-8);assert_eq!(serde_json::to_value(&plan.pages).unwrap(),case["plan"]["pages"],"{}",case["name"]);}
        }
    }
}
