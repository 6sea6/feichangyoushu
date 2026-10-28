//! Ordered export-only HTML/MathML tree. This does not mutate stored questions.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts, states::RawKind};

pub const VOID_TAGS:&[&str]=&["img","br","hr","input","meta","link","source","wbr"];
pub const BLOCK_TAGS:&[&str]=&["p","div","section","article","li","tr","h1","h2","h3","h4","blockquote"];
pub const SKIP_TAGS:&[&str]=&["script","style","annotation","annotation-xml","iframe","object","embed"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Tree {
    Text(String),
    Element(Node),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, Option<String>)>,
    pub children: Vec<Tree>,
}

/// Mathematics sentence punctuation is an English full stop in export copies.
/// Stored records, attributes, and immutable image bytes remain unchanged.
pub fn normalize_sentence_periods(node:&mut Node){for child in &mut node.children{match child{Tree::Text(text)=>*text=text.replace('。',"."),Tree::Element(node)=>normalize_sentence_periods(node)}}}

impl Node {
    pub fn new(tag: impl Into<String>) -> Self { Self { tag: tag.into(), ..Self::default() } }
    pub fn text(&self) -> String { self.children.iter().map(Tree::text).collect() }
    pub fn attr(&self, key: &str) -> Option<&str> { self.attrs.iter().find(|(name,_)|name==key).and_then(|(_,value)|value.as_deref()) }
    pub fn has_attr(&self, key: &str) -> bool { self.attrs.iter().any(|(name,_)|name==key) }
    pub fn set_attr(&mut self,key:&str,value:impl Into<String>) { let value=Some(value.into());if let Some((_,old))=self.attrs.iter_mut().find(|(name,_)|name==key){*old=value;}else{self.attrs.push((key.into(),value));} }
    pub fn has_class(&self,class:&str)->bool {self.attr("class").unwrap_or("").split_whitespace().any(|value|value==class)}
    pub fn serialize(&self)->String {
        let body=self.children.iter().map(Tree::serialize).collect::<String>();
        if self.tag=="root" {return body}
        let attrs=self.attrs.iter().map(|(key,value)|format!(" {}=\"{}\"",key,escape(value.as_deref().unwrap_or("")))).collect::<String>();
        format!("<{}{attrs}>{body}{}",self.tag,if VOID_TAGS.contains(&self.tag.as_str()){String::new()}else{format!("</{}>",self.tag)})
    }
}
impl Tree {
    pub fn text(&self)->String {match self {Self::Text(text)=>text.clone(),Self::Element(node)=>node.text()}}
    pub fn element(&self)->Option<&Node>{if let Self::Element(node)=self{Some(node)}else{None}}
    pub fn element_mut(&mut self)->Option<&mut Node>{if let Self::Element(node)=self{Some(node)}else{None}}
    pub fn has_class(&self,class:&str)->bool {self.element().is_some_and(|node|node.has_class(class))}
    pub fn serialize(&self)->String {match self {Self::Text(text)=>escape(text),Self::Element(node)=>node.serialize()}}
}
impl From<Node> for Tree {fn from(value:Node)->Self{Self::Element(value)}}

fn escape(value:&str)->String {value.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&#x27;")}

#[derive(Default)]
struct TextSink(RefCell<String>);
impl TokenSink for TextSink {
    type Handle=();
    fn process_token(&self,token:Token,_line:u64)->TokenSinkResult<()>{
        match token {Token::CharacterTokens(text)=>self.0.borrow_mut().push_str(&text),Token::NullCharacterToken=>self.0.borrow_mut().push('\0'),_=>{}}
        TokenSinkResult::Continue
    }
}
fn unescape(value:&str)->String {
    if !value.contains('&') {return value.to_owned()}
    let parser=Tokenizer::new(TextSink::default(),TokenizerOpts::default());
    let input=BufferQueue::default();input.push_back(StrTendril::from(value.replace('<',"&lt;").replace('\r',"&#13;")));
    let _=parser.feed(&input);parser.end();parser.sink.0.into_inner()
}

#[derive(Clone,Default)]
struct RawStart {name:String,attrs:Vec<(String,Option<String>)>,raw_body:Option<String>}
fn attributes(source:&str)->Vec<(String,Option<String>)>{
    let mut output:Vec<(String,Option<String>)>=Vec::new();let mut offset=0;
    let bytes=source.as_bytes();
    while offset<bytes.len(){
        while offset<bytes.len()&&(bytes[offset].is_ascii_whitespace()||bytes[offset]==b'/'){offset+=1;}
        if offset>=bytes.len()||bytes[offset]==b'>' {break}
        let start=offset;
        while offset<bytes.len()&&!bytes[offset].is_ascii_whitespace()&&!b"/=>".contains(&bytes[offset]){offset+=1;}
        if start==offset{offset+=1;continue}
        let name=source[start..offset].to_lowercase();
        while offset<bytes.len()&&bytes[offset].is_ascii_whitespace(){offset+=1;}
        let value=if offset<bytes.len()&&bytes[offset]==b'='{
            while offset<bytes.len()&&(bytes[offset].is_ascii_whitespace()||bytes[offset]==b'='){offset+=1;}
            let quote=bytes.get(offset).copied().filter(|value|[b'\'',b'"'].contains(value));
            if quote.is_some(){offset+=1;}
            let start=offset;
            while offset<bytes.len()&&match quote {Some(quote)=>bytes[offset]!=quote,None=>!bytes[offset].is_ascii_whitespace()&&bytes[offset]!=b'>'}{offset+=1;}
            let value=unescape(&source[start..offset]);
            if quote.is_some()&&offset<bytes.len(){offset+=1;}
            Some(value)
        }else{None};
        if let Some((_,old))=output.iter_mut().find(|(key,_)|key==&name){*old=value;}else{output.push((name,value));}
    }
    output
}
fn raw_starts(source:&str)->Vec<RawStart>{
    let mut starts=Vec::new();let mut offset=0;let lower=source.to_ascii_lowercase();
    while let Some(found)=source[offset..].find('<'){
        let begin=offset+found;
        if source[begin..].starts_with("<!--"){
            offset=source[begin+4..].find("-->").map_or(source.len(),|end|begin+4+end+3);continue;
        }
        let mut end=begin+1;let mut quote=None;
        while end<source.len(){let ch=source.as_bytes()[end];if let Some(q)=quote{if ch==q{quote=None}}else if ch==b'\''||ch==b'"'{quote=Some(ch)}else if ch==b'>'{break}end+=1;}
        if end>=source.len(){break}offset=end+1;
        if !source.as_bytes().get(begin+1).is_some_and(u8::is_ascii_alphabetic){continue}
        let name_end=source[begin+1..end].find(|ch:char|ch.is_ascii_whitespace()||ch=='/'||ch=='>').map_or(end,|i|begin+1+i);
        let name=source[begin+1..name_end].to_ascii_lowercase();
        let mut record=RawStart{name:name.clone(),attrs:attributes(&source[name_end..end]),raw_body:None};
        if ["script","style"].contains(&name.as_str())&&!source[begin..end].trim_end().ends_with('/'){
            if let Some(close)=lower[offset..].find(&format!("</{name}")){let close=offset+close;record.raw_body=Some(source[offset..close].to_owned());offset=close;}else{record.raw_body=Some(String::new());offset=source.len();}
        }
        starts.push(record);
    }
    starts
}

struct State {stack:Vec<Node>,pending:String,raw_starts:Vec<RawStart>,raw_index:usize,raw_body:Option<String>,literal_angle:bool}
impl State {
    fn flush(&mut self){if !self.pending.is_empty(){let text=std::mem::take(&mut self.pending);self.stack.last_mut().unwrap().children.push(Tree::Text(text));}}
    fn close(&mut self,index:usize){while self.stack.len()>index {let node=self.stack.pop().unwrap();self.stack.last_mut().unwrap().children.push(node.into());}}
}
struct TreeSink(RefCell<State>);
impl TokenSink for TreeSink {
    type Handle=();
    fn process_token(&self,token:Token,_line:u64)->TokenSinkResult<()>{
        let mut state=self.0.borrow_mut();
        match token {
            Token::CharacterTokens(text)=>{if state.raw_body.is_none(){if state.literal_angle&&text.as_ref()=="<"{state.flush();state.stack.last_mut().unwrap().children.push(Tree::Text("<".into()));state.literal_angle=false;}else{state.pending.push_str(&text);}}},
            Token::NullCharacterToken=>{if state.raw_body.is_none(){state.pending.push('\0');}},
            Token::TagToken(tag)=>{
                if let Some(text)=state.raw_body.take(){state.pending.push_str(&text);}
                state.flush();
                let raw_name=tag.name.as_ref();let name=raw_name.rsplit(':').next().unwrap_or(raw_name).to_lowercase();
                if tag.kind==TagKind::EndTag {
                    if let Some(index)=state.stack.iter().rposition(|node|node.tag==name).filter(|index|*index>0){state.close(index);}
                }else{
                    let record=state.raw_starts.get(state.raw_index).filter(|record|record.name==raw_name).cloned();
                    if record.is_some(){state.raw_index+=1;}
                    let attrs=record.as_ref().map_or_else(||tag.attrs.iter().map(|attr|(attr.name.local.to_string(),Some(attr.value.to_string()))).collect(),|record|record.attrs.clone());
                    let node=Node{tag:name.clone(),attrs,children:Vec::new()};
                    if VOID_TAGS.contains(&name.as_str()){state.stack.last_mut().unwrap().children.push(node.into());}else{state.stack.push(node);}
                    if tag.self_closing&&state.stack.last().is_some_and(|node|node.tag==raw_name)&&state.stack.len()>1{let len=state.stack.len();state.close(len-1);}
                    if !tag.self_closing&&["script","style"].contains(&name.as_str()){
                        state.raw_body=record.and_then(|record|record.raw_body).or(Some(String::new()));
                        return TokenSinkResult::RawData(if name=="script"{RawKind::ScriptData}else{RawKind::Rawtext});
                    }
                }
            }
            Token::CommentToken(_)|Token::DoctypeToken(_)=>state.flush(),
            Token::EOFToken=>{state.raw_body=None;state.flush();state.close(1);},
            Token::ParseError(message)=>{if message.contains("state TagOpen"){state.literal_angle=true;}},
        }
        TokenSinkResult::Continue
    }
}
pub fn parse(source:&str)->Node {
    let parser=Tokenizer::new(TreeSink(RefCell::new(State{stack:vec![Node::new("root")],pending:String::new(),raw_starts:raw_starts(source),raw_index:0,raw_body:None,literal_angle:false})),TokenizerOpts{exact_errors:true,..TokenizerOpts::default()});
    let input=BufferQueue::default();input.push_back(StrTendril::from(preserve_text_returns(source)));let _=parser.feed(&input);parser.end();
    parser.sink.0.into_inner().stack.pop().unwrap()
}
fn preserve_text_returns(source:&str)->String{
    let mut output=String::with_capacity(source.len());let mut tag=false;let mut quote=None;let mut chars=source.chars().peekable();
    while let Some(ch)=chars.next(){
        if !tag&&ch=='<'&&chars.peek().is_some_and(|next|next.is_ascii_alphabetic()||['/','!','?'].contains(next)){tag=true;}
        if tag{if let Some(q)=quote{if ch==q{quote=None}}else if ['\'','"'].contains(&ch){quote=Some(ch)}else if ch=='>'{tag=false}}
        if ch=='\r'&&!tag{output.push_str("&#13;")}else{output.push(ch)}
    }
    output
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_stack_tree_and_serialization_vectors(){
        let fixture:serde_json::Value=serde_json::from_str(include_str!("print_rules/fixtures/legacy_rules.json")).unwrap();
        for case in fixture["trees"].as_array().unwrap(){
            let actual=super::parse(case["source"].as_str().unwrap());
            assert_eq!(serde_json::to_value(&actual).unwrap(),case["tree"],"{}",case["source"]);
            assert_eq!(actual.serialize(),case["serialized"].as_str().unwrap());
        }
    }
}
