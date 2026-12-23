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
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct CardLayout{
    pub columns:usize,
    pub max_rows:usize,
    pub card_height:f64,
    pub font_size:f64,
    pub number_font_size:f64,
    pub number_width:f64,
    pub gap_y:f64,
    pub gap_x:f64,
    pub pad_y:f64,
    pub pad_x:f64,
    pub card_gap:f64,
    pub is_default:bool,
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct CardPage{pub start:usize,pub end:usize,pub layout:CardLayout}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct CardPlan{pub pages:Vec<CardPage>}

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

const CARD_GRID_WIDTH: f64 = 1452.0;
const CARD_SAFE_BOTTOM: f64 = 697.0;
const CARD_BORDER_PX: f64 = 3.0;
const CARD_LINE_HEIGHT: f64 = 1.2;
const CARD_TEXT_VERTICAL_BUFFER: f64 = 2.0;
const CARD_WIDTH_SAFETY: f64 = 0.95;

#[derive(Clone, Copy)]
struct CardPreset {
    columns: usize,
    card_height: f64,
    font_size: f64,
    number_font_size: f64,
    number_width: f64,
    gap_y: f64,
    gap_x: f64,
    pad_y: f64,
    pad_x: f64,
    card_gap: f64,
    max_lines: usize,
    is_default: bool,
}

const CARD_PRESETS: &[CardPreset] = &[
    // L0: legacy 3x5 default (emits zero extra attributes when feasible)
    CardPreset { columns: 3, card_height: 98.0, font_size: 30.0, number_font_size: 28.0, number_width: 40.0, gap_y: 12.0, gap_x: 18.0, pad_y: 8.0, pad_x: 18.0, card_gap: 14.0, max_lines: 2, is_default: true },
    // L1a: spacious 4x5 @30px / @28px (preserves 98px card height)
    CardPreset { columns: 4, card_height: 98.0, font_size: 30.0, number_font_size: 26.0, number_width: 36.0, gap_y: 12.0, gap_x: 16.0, pad_y: 8.0, pad_x: 14.0, card_gap: 10.0, max_lines: 2, is_default: false },
    CardPreset { columns: 4, card_height: 98.0, font_size: 28.0, number_font_size: 25.0, number_width: 34.0, gap_y: 12.0, gap_x: 16.0, pad_y: 8.0, pad_x: 14.0, card_gap: 10.0, max_lines: 2, is_default: false },
    // L1b: wide 3x6 @28px (pad-y=4px gives 73px inner height >= 2.4*28+2)
    CardPreset { columns: 3, card_height: 84.0, font_size: 28.0, number_font_size: 25.0, number_width: 36.0, gap_y: 10.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 12.0, max_lines: 2, is_default: false },
    // L2: balanced 4x6 @26px
    CardPreset { columns: 4, card_height: 84.0, font_size: 26.0, number_font_size: 23.0, number_width: 32.0, gap_y: 10.0, gap_x: 16.0, pad_y: 4.0, pad_x: 13.0, card_gap: 9.0, max_lines: 2, is_default: false },
    // L3a: compact 5x6 @24px
    CardPreset { columns: 5, card_height: 84.0, font_size: 24.0, number_font_size: 22.0, number_width: 30.0, gap_y: 10.0, gap_x: 14.0, pad_y: 4.0, pad_x: 11.0, card_gap: 8.0, max_lines: 2, is_default: false },
    // L3b: 4x7 @24px (wider card alternative for medium titles)
    CardPreset { columns: 4, card_height: 72.0, font_size: 24.0, number_font_size: 22.0, number_width: 30.0, gap_y: 8.0, gap_x: 16.0, pad_y: 4.0, pad_x: 13.0, card_gap: 9.0, max_lines: 2, is_default: false },
    // L4: dense 5x7 @24px (max 35 items/page; 51.4 CSS px at 1280x720)
    CardPreset { columns: 5, card_height: 72.0, font_size: 24.0, number_font_size: 22.0, number_width: 30.0, gap_y: 8.0, gap_x: 14.0, pad_y: 4.0, pad_x: 11.0, card_gap: 8.0, max_lines: 2, is_default: false },
    // Wide-card fallbacks (2-col / 1-col) for very long titles (20-35+ chars)
    CardPreset { columns: 2, card_height: 98.0, font_size: 28.0, number_font_size: 26.0, number_width: 38.0, gap_y: 12.0, gap_x: 18.0, pad_y: 8.0, pad_x: 18.0, card_gap: 14.0, max_lines: 2, is_default: false },
    CardPreset { columns: 2, card_height: 84.0, font_size: 26.0, number_font_size: 24.0, number_width: 36.0, gap_y: 10.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 12.0, max_lines: 2, is_default: false },
    CardPreset { columns: 2, card_height: 72.0, font_size: 24.0, number_font_size: 22.0, number_width: 32.0, gap_y: 8.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 10.0, max_lines: 2, is_default: false },
    CardPreset { columns: 1, card_height: 98.0, font_size: 28.0, number_font_size: 26.0, number_width: 38.0, gap_y: 12.0, gap_x: 18.0, pad_y: 8.0, pad_x: 18.0, card_gap: 14.0, max_lines: 2, is_default: false },
    CardPreset { columns: 1, card_height: 98.0, font_size: 24.0, number_font_size: 22.0, number_width: 34.0, gap_y: 12.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 12.0, max_lines: 3, is_default: false },
    CardPreset { columns: 1, card_height: 84.0, font_size: 24.0, number_font_size: 22.0, number_width: 34.0, gap_y: 10.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 12.0, max_lines: 2, is_default: false },
    CardPreset { columns: 1, card_height: 72.0, font_size: 24.0, number_font_size: 22.0, number_width: 34.0, gap_y: 8.0, gap_x: 18.0, pad_y: 4.0, pad_x: 16.0, card_gap: 10.0, max_lines: 2, is_default: false },
];

fn is_east_asian_wide(character: char) -> bool {
    let value = character as u32;
    unicode()
        .wide
        .binary_search_by(|(low, high)| {
            if *high < value {
                std::cmp::Ordering::Less
            } else if *low > value {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn card_char_width_em(character: char) -> f64 {
    if is_east_asian_wide(character) {
        1.02
    } else if whitespace(character) {
        0.33
    } else if matches!(character, 'W' | 'M' | '—' | '…') {
        0.98
    } else if matches!(
        character,
        'm' | 'w' | 'G' | 'O' | 'Q' | 'H' | 'D' | 'N' | 'U' | 'A' | 'K' | 'R' | 'V' | 'X' | 'Y'
    ) {
        0.80
    } else if character.is_ascii_uppercase() {
        0.72
    } else if character.is_ascii_digit() {
        0.56
    } else {
        0.62
    }
}

fn is_opening_punct(character: char) -> bool {
    matches!(character, '(' | '[' | '{' | '（' | '【' | '《' | '「' | '『' | '“' | '‘')
}

fn is_closing_kinsoku(character: char) -> bool {
    matches!(
        character,
        ')' | ']' | '}' | '）' | '】' | '》' | '」' | '』' | '”' | '’'
            | ',' | '.' | ';' | ':' | '!' | '?'
            | '，' | '。' | '、' | '；' | '：' | '！' | '？' | '·' | '—' | '%' | '°'
    )
}

/// Conservative per-line greedy wrap estimator matching CSS `overflow-wrap: anywhere`
/// with CJK kinsoku punctuation grouping and wide Latin glyphs.
pub fn estimate_card_lines(text: &str, font_size: f64, available_width: f64) -> usize {
    let limit = (available_width * CARD_WIDTH_SAFETY).max(font_size);
    let mut tokens: Vec<(Vec<f64>, bool)> = Vec::new(); // (char widths in px, is_space)
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if whitespace(ch) {
            let mut ws = Vec::new();
            while i < chars.len() && whitespace(chars[i]) {
                ws.push(card_char_width_em(chars[i]) * font_size);
                i += 1;
            }
            tokens.push((ws, true));
            continue;
        }
        let mut widths = Vec::new();
        // Keep opening punctuation attached to the following unit.
        while i < chars.len() && is_opening_punct(chars[i]) {
            widths.push(card_char_width_em(chars[i]) * font_size);
            i += 1;
        }
        if i < chars.len() && !whitespace(chars[i]) {
            if is_east_asian_wide(chars[i]) {
                widths.push(card_char_width_em(chars[i]) * font_size);
                i += 1;
            } else {
                while i < chars.len()
                    && !whitespace(chars[i])
                    && !is_east_asian_wide(chars[i])
                    && !is_opening_punct(chars[i])
                    && !is_closing_kinsoku(chars[i])
                {
                    widths.push(card_char_width_em(chars[i]) * font_size);
                    i += 1;
                }
                if widths.is_empty() && i < chars.len() {
                    widths.push(card_char_width_em(chars[i]) * font_size);
                    i += 1;
                }
            }
        }
        // Keep closing/kinsoku punctuation attached to the preceding unit.
        while i < chars.len() && is_closing_kinsoku(chars[i]) {
            widths.push(card_char_width_em(chars[i]) * font_size);
            i += 1;
        }
        if !widths.is_empty() {
            tokens.push((widths, false));
        }
    }
    if tokens.is_empty() {
        return 1;
    }
    let mut line_count = 1usize;
    let mut line_width = 0.0f64;
    for (widths, is_space) in tokens {
        let token_width: f64 = widths.iter().sum();
        if is_space {
            if line_width > 0.0 && line_width + token_width <= limit {
                line_width += token_width;
            } else if line_width > 0.0 {
                line_count += 1;
                line_width = 0.0;
            }
            continue;
        }
        if line_width > 0.0 && line_width + token_width > limit {
            line_count += 1;
            line_width = 0.0;
        }
        if token_width <= limit {
            line_width += token_width;
        } else {
            // `overflow-wrap: anywhere` breaks oversized unbroken tokens char-by-char.
            for w in widths {
                if line_width > 0.0 && line_width + w > limit {
                    line_count += 1;
                    line_width = 0.0;
                }
                line_width += w;
            }
        }
    }
    line_count.max(1)
}

fn preset_number_width(preset: &CardPreset, digits: usize) -> f64 {
    let required = (digits as f64 * preset.number_font_size * 0.60 + 4.0).ceil();
    preset.number_width.max(required)
}

fn preset_max_rows(preset: &CardPreset, available_height: f64) -> usize {
    if available_height + 1e-6 < preset.card_height {
        return 0;
    }
    ((available_height + preset.gap_y + 1e-6) / (preset.card_height + preset.gap_y)).floor() as usize
}

fn preset_title_width(preset: &CardPreset, effective_no_width: f64) -> f64 {
    let card_w = (CARD_GRID_WIDTH - preset.gap_x * (preset.columns - 1) as f64) / preset.columns as f64;
    card_w - CARD_BORDER_PX - 2.0 * preset.pad_x - effective_no_width - preset.card_gap
}

fn evaluate_preset(
    preset_index: usize,
    preset: &CardPreset,
    slice: &[String],
    available_height: f64,
    digits: usize,
    min_touch_height: f64,
) -> Option<((u8, usize, usize, i64, i64, usize), CardLayout)> {
    if preset.card_height + 1e-6 < min_touch_height {
        return None;
    }
    let max_rows = preset_max_rows(preset, available_height);
    if max_rows == 0 {
        return None;
    }
    let rows = slice.len().div_ceil(preset.columns).max(1);
    if rows > max_rows {
        return None;
    }
    let grid_height = rows as f64 * preset.card_height + (rows - 1) as f64 * preset.gap_y;
    if grid_height > available_height + 1e-6 {
        return None;
    }
    let effective_no_width = preset_number_width(preset, digits);
    let title_w = preset_title_width(preset, effective_no_width);
    if title_w < preset.font_size * 2.0 {
        return None;
    }
    let inner_height = preset.card_height - CARD_BORDER_PX - 2.0 * preset.pad_y;
    let mut max_lines = 1usize;
    let mut wrapped_count = 0usize;
    for title in slice {
        let l = estimate_card_lines(title, preset.font_size, title_w);
        if l > preset.max_lines {
            return None;
        }
        let needed_h = l as f64 * preset.font_size * CARD_LINE_HEIGHT + CARD_TEXT_VERTICAL_BUFFER;
        if needed_h > inner_height + 1e-6 {
            return None;
        }
        if l > 1 {
            wrapped_count += 1;
        }
        max_lines = max_lines.max(l);
    }
    let is_default = preset.is_default
        && (effective_no_width - preset.number_width).abs() < 1e-6;
    let layout = CardLayout {
        columns: preset.columns,
        max_rows,
        card_height: preset.card_height,
        font_size: preset.font_size,
        number_font_size: preset.number_font_size,
        number_width: effective_no_width,
        gap_y: preset.gap_y,
        gap_x: preset.gap_x,
        pad_y: preset.pad_y,
        pad_x: preset.pad_x,
        card_gap: preset.card_gap,
        is_default,
    };
    let rank = (
        if is_default { 0 } else { 1 },
        max_lines,
        wrapped_count,
        -(preset.font_size.round() as i64),
        -(preset.card_height.round() as i64),
        preset_index,
    );
    Some((rank, layout))
}

fn best_layout_for_slice(
    slice: &[String],
    available_height: f64,
    digits: usize,
    min_touch_height: f64,
) -> Option<CardLayout> {
    CARD_PRESETS
        .iter()
        .enumerate()
        .filter_map(|(idx, preset)| {
            evaluate_preset(idx, preset, slice, available_height, digits, min_touch_height)
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, layout)| layout)
}

pub fn plan_cards(
    title: &str,
    eyebrow: Option<&str>,
    items: &[String],
    has_sources: bool,
) -> Result<CardPlan, CoreError> {
    let min_touch_height =
        (44.0_f64 / ((1280.0_f64 - 138.0) / 1600.0).min((720.0 - 24.0) / 900.0)).ceil();
    let eyebrow_height = eyebrow
        .filter(|value| !value.trim().is_empty())
        .map(|value| estimate_card_lines(value, 25.0, CARD_GRID_WIDTH) as f64 * 32.5)
        .unwrap_or(0.0);
    let title_lines = estimate_card_lines(title, 40.0, CARD_GRID_WIDTH);
    let header_bottom = 45.0 + eyebrow_height + 6.0 + title_lines as f64 * 50.0 + 6.0 + 16.0 + 2.0;
    let grid_top = header_bottom + if has_sources { 86.0 } else { 18.0 };
    let available_height = CARD_SAFE_BOTTOM - grid_top;
    if available_height + 1e-6 < min_touch_height {
        return Err(invalid("目录题头过长，无法容纳卡片目录；请保留合理的标题"));
    }
    let digits = items.len().max(10).to_string().len();
    if items.is_empty() {
        let default = &CARD_PRESETS[0];
        let max_rows = preset_max_rows(default, available_height);
        return Ok(CardPlan {
            pages: vec![CardPage {
                start: 0,
                end: 0,
                layout: CardLayout {
                    columns: default.columns,
                    max_rows,
                    card_height: default.card_height,
                    font_size: default.font_size,
                    number_font_size: default.number_font_size,
                    number_width: default.number_width,
                    gap_y: default.gap_y,
                    gap_x: default.gap_x,
                    pad_y: default.pad_y,
                    pad_x: default.pad_x,
                    card_gap: default.card_gap,
                    is_default: true,
                },
            }],
        });
    }
    if let Some(layout) = best_layout_for_slice(items, available_height, digits, min_touch_height) {
        return Ok(CardPlan {
            pages: vec![CardPage {
                start: 0,
                end: items.len(),
                layout,
            }],
        });
    }
    let n = items.len();
    let max_cap = CARD_PRESETS
        .iter()
        .map(|preset| preset.columns * preset_max_rows(preset, available_height))
        .max()
        .unwrap_or(0);
    if max_cap == 0 {
        return Err(invalid("目录题头过长，无法容纳卡片目录；请保留合理的标题"));
    }
    // Verify every single item fits on at least one preset.
    for i in 0..n {
        if best_layout_for_slice(&items[i..i + 1], available_height, digits, min_touch_height).is_none() {
            return Err(invalid("目录项名称过长，无法在安全触控卡片内完整显示"));
        }
    }
    // Pass 1: find exact minimum page count for every suffix items[i..n].
    let mut min_pages = vec![usize::MAX; n + 1];
    min_pages[n] = 0;
    for i in (0..n).rev() {
        let upper = (i + max_cap).min(n);
        for j in (i + 1)..=upper {
            if best_layout_for_slice(&items[i..j], available_height, digits, min_touch_height).is_none() {
                break;
            }
            if min_pages[j] != usize::MAX {
                min_pages[i] = min_pages[i].min(1 + min_pages[j]);
            }
        }
    }
    let total_pages = min_pages[0];
    if total_pages == usize::MAX {
        return Err(invalid("目录项无法完成安全分页"));
    }
    // Pass 2: among all feasible total_pages partitions, pick the most balanced
    // split (e.g., 36 -> 18+18, 37 -> 19+18) without blindly cutting infeasible slices.
    let ideal = n as f64 / total_pages as f64;
    let mut best_cost = vec![f64::INFINITY; n + 1];
    let mut next_split = vec![n; n + 1];
    best_cost[n] = 0.0;
    for i in (0..n).rev() {
        let want_pages = min_pages[i];
        if want_pages == usize::MAX {
            continue;
        }
        let upper = (i + max_cap).min(n);
        for j in (i + 1)..=upper {
            if best_layout_for_slice(&items[i..j], available_height, digits, min_touch_height).is_none() {
                break;
            }
            if min_pages[j] + 1 != want_pages {
                continue;
            }
            let len = (j - i) as f64;
            let diff = len - ideal;
            // Weight under-ideal penalty by remaining pages so earlier pages fill slightly first (19+18 over 18+19).
            let bias = if diff < 0.0 {
                1e-4 * (want_pages as f64) * (-diff)
            } else {
                0.0
            };
            let candidate_cost = diff * diff + bias + best_cost[j];
            if candidate_cost < best_cost[i] {
                best_cost[i] = candidate_cost;
                next_split[i] = j;
            }
        }
    }
    let mut pages = Vec::with_capacity(total_pages);
    let mut cursor = 0;
    while cursor < n {
        let end = next_split[cursor];
        let layout = best_layout_for_slice(&items[cursor..end], available_height, digits, min_touch_height)
            .ok_or_else(|| invalid("目录分页方案无效"))?;
        pages.push(CardPage {
            start: cursor,
            end,
            layout,
        });
        cursor = end;
    }
    Ok(CardPlan { pages })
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

    fn make_items(count: usize, template: &str) -> Vec<String> {
        (1..=count).map(|i| template.replace("{i}", &i.to_string())).collect()
    }

    #[test]
    fn plan_cards_preserves_legacy_default_up_to_15_and_adapts_single_page_up_to_35() {
        // <= 15 normal items keep exact legacy default (3x5, 98px, 30px, zero extra attrs)
        for n in [0usize, 1, 15] {
            let items = make_items(n, "第{i}单元练习");
            let plan = plan_cards("主目录", None, &items, false).unwrap();
            assert_eq!(plan.pages.len(), 1, "n={n}");
            assert!(plan.pages[0].layout.is_default, "n={n}");
            assert_eq!(plan.pages[0].layout.columns, 3);
            assert_eq!(plan.pages[0].layout.card_height, 98.0);
            assert_eq!(plan.pages[0].layout.font_size, 30.0);
        }
        // 16..=20 short titles -> 4x5 @ 98px, 30px, single page
        for n in [16usize, 17, 18, 20] {
            let items = make_items(n, "第{i}周综合练习");
            let plan = plan_cards("主目录", None, &items, false).unwrap();
            assert_eq!(plan.pages.len(), 1, "n={n}");
            assert!(!plan.pages[0].layout.is_default, "n={n}");
            assert_eq!(plan.pages[0].layout.columns, 4, "n={n}");
            assert_eq!(plan.pages[0].layout.card_height, 98.0, "n={n}");
            assert_eq!(plan.pages[0].layout.font_size, 30.0, "n={n}");
            assert_eq!(plan.pages[0].start, 0);
            assert_eq!(plan.pages[0].end, n);
        }
        // 17 medium titles (11 CJK chars) -> prefers 3x6 @ 84px, 28px (pad-y=4) so every card is 1 line
        let medium17 = make_items(17, "第十一章全等三角形专题{i}");
        let p_med17 = plan_cards("主目录", None, &medium17, false).unwrap();
        assert_eq!(p_med17.pages.len(), 1);
        assert_eq!(p_med17.pages[0].layout.columns, 3);
        assert_eq!(p_med17.pages[0].layout.card_height, 84.0);
        assert_eq!(p_med17.pages[0].layout.pad_y, 4.0);

        // 24 -> 4x6 @ 84px, 26px
        let p24 = plan_cards("主目录", None, &make_items(24, "第{i}周综合练习"), false).unwrap();
        assert_eq!(p24.pages.len(), 1);
        assert_eq!(p24.pages[0].layout.columns, 4);
        assert_eq!(p24.pages[0].layout.card_height, 84.0);
        assert_eq!(p24.pages[0].layout.font_size, 26.0);

        // 28 / 30 short -> 5x6 @ 84px, 24px
        for n in [28usize, 30] {
            let p = plan_cards("主目录", None, &make_items(n, "第{i}周练习"), false).unwrap();
            assert_eq!(p.pages.len(), 1, "n={n}");
            assert_eq!(p.pages[0].layout.columns, 5, "n={n}");
            assert_eq!(p.pages[0].layout.card_height, 84.0, "n={n}");
            assert_eq!(p.pages[0].layout.font_size, 24.0, "n={n}");
        }

        // 28 medium (10 CJK chars) -> prefers 4x7 @ 72px, 24px (1 line) over 5x6 wrapping
        let med28 = make_items(28, "全等三角形专题练习{i}");
        let p_med28 = plan_cards("主目录", None, &med28, false).unwrap();
        assert_eq!(p_med28.pages.len(), 1);
        assert_eq!(p_med28.pages[0].layout.columns, 4);
        assert_eq!(p_med28.pages[0].layout.card_height, 72.0);
        assert_eq!(p_med28.pages[0].layout.pad_y, 4.0);

        // 35 short -> 5x7 @ 72px, 24px
        let p35 = plan_cards("主目录", None, &make_items(35, "第{i}周练习"), false).unwrap();
        assert_eq!(p35.pages.len(), 1);
        assert_eq!(p35.pages[0].layout.columns, 5);
        assert_eq!(p35.pages[0].layout.card_height, 72.0);
        assert_eq!(p35.pages[0].layout.font_size, 24.0);
        assert_eq!(p35.pages[0].layout.pad_y, 4.0);
    }

    #[test]
    fn plan_cards_balances_multipage_handles_three_digit_numbers_long_titles_and_two_line_headings() {
        // 36 short -> 2 balanced pages (18 + 18), each spacious 4x5 @ 98px, 30px
        let p36 = plan_cards("主目录", None, &make_items(36, "第{i}周练习"), false).unwrap();
        assert_eq!(p36.pages.len(), 2);
        assert_eq!((p36.pages[0].end - p36.pages[0].start, p36.pages[1].end - p36.pages[1].start), (18, 18));
        assert_eq!(p36.pages[0].layout.columns, 4);
        assert_eq!(p36.pages[1].layout.columns, 4);

        // 37 short -> 19 + 18 (slightly fuller earlier page)
        let p37 = plan_cards("主目录", None, &make_items(37, "第{i}周练习"), false).unwrap();
        assert_eq!(p37.pages.len(), 2);
        assert_eq!((p37.pages[0].end - p37.pages[0].start, p37.pages[1].end - p37.pages[1].start), (19, 18));

        // 100 items -> 3 balanced pages (34 + 33 + 33), 3-digit number slot >= 44px
        let p100 = plan_cards("主目录", None, &make_items(100, "第{i}周练习"), false).unwrap();
        assert_eq!(p100.pages.len(), 3);
        let lens: Vec<usize> = p100.pages.iter().map(|p| p.end - p.start).collect();
        assert_eq!(lens, vec![34, 33, 33]);
        for page in &p100.pages {
            assert!(page.layout.number_width >= 42.0, "3-digit number width too narrow: {}", page.layout.number_width);
            assert!(!page.layout.is_default);
        }

        // Mixed long (28 CJK chars, max 10-14/page) + short (26 items): DP never blindly cuts infeasible 18+18
        let mut mixed = make_items(10, "三角形全等判定与角平分线性质综合提升专题训练第{i}讲");
        mixed.extend(make_items(26, "第{i}周练习"));
        let p_mixed = plan_cards("主目录", None, &mixed, false).unwrap();
        assert_eq!(p_mixed.pages.len(), 2);
        assert_eq!(p_mixed.pages.first().unwrap().start, 0);
        assert_eq!(p_mixed.pages.last().unwrap().end, mixed.len());
        assert_eq!(p_mixed.pages[0].layout.columns, 2);

        // Very wide Latin W/M & long 2-line heading: 15 items must not use legacy 3x5 (which would reach y=731 > 697)
        let two_line_heading = "这是一段专门构造用于测试目录主标题换行成为两行时可用高度自动收紧的通用长标题文字示例";
        let p_two_line = plan_cards(two_line_heading, None, &make_items(15, "第{i}单元"), false).unwrap();
        assert_eq!(p_two_line.pages.len(), 1);
        assert!(!p_two_line.pages[0].layout.is_default, "2-line heading must not overflow with default 5x98=538 > 504");
        let rows = 15usize.div_ceil(p_two_line.pages[0].layout.columns);
        let grid_h = rows as f64 * p_two_line.pages[0].layout.card_height + (rows - 1) as f64 * p_two_line.pages[0].layout.gap_y;
        assert!(193.0 + grid_h <= 697.0 + 1e-6, "bottom={} exceeds 697", 193.0 + grid_h);

        // Wide W/M chars conservatively wrap
        let wide_wm = "WWWWWWWWWWWWWW";
        assert!(estimate_card_lines(wide_wm, 30.0, 274.0) >= 2);

        // Impossible single item -> explicit error, never silent clipping
        let huge = vec!["超长标题文字".repeat(80)];
        assert!(plan_cards("主目录", None, &huge, false).is_err());

        // Equivalent lengths with renamed titles yield identical plan
        let a = plan_cards("甲目录", None, &make_items(17, "甲部第{i}单元"), false).unwrap();
        let b = plan_cards("乙目录", None, &make_items(17, "乙部第{i}单元"), false).unwrap();
        assert_eq!(a, b);
    }
}
