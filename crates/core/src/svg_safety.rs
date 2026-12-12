//! Static SVG baseline shared by editing, serving and printing.
use quick_xml::{Reader,events::Event};
type Result<T> = std::result::Result<T, String>;
fn invalid(message:&str)->String {message.into()}
const MAX_XML_DEPTH:usize=128;
const MAX_XML_ELEMENTS:usize=200_000;
fn css_unescape(source: &str) -> Result<String> {
    let mut output = String::with_capacity(source.len());
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        let Some(next) = characters.peek().copied() else {
            return Err(invalid("SVG样式转义不完整"));
        };
        if next.is_ascii_hexdigit() {
            let mut codepoint = String::new();
            while codepoint.len() < 6 && characters.peek().is_some_and(char::is_ascii_hexdigit) {
                codepoint.push(characters.next().unwrap());
            }
            if characters.peek().is_some_and(char::is_ascii_whitespace) {
                if characters.next() == Some('\r') && characters.peek() == Some(&'\n') {
                    characters.next();
                }
            }
            let number = u32::from_str_radix(&codepoint, 16).unwrap();
            output.push(char::from_u32(number).unwrap_or('\u{fffd}'));
        } else if matches!(next, '\n' | '\r' | '\u{c}') {
            characters.next();
            if next == '\r' && characters.peek() == Some(&'\n') {
                characters.next();
            }
        } else {
            output.push(characters.next().unwrap());
        }
    }
    Ok(output)
}

fn css_without_comments(source: &str) -> Result<String> {
    let mut output = String::with_capacity(source.len());
    let mut characters = source.chars().peekable();
    let mut quote = None;
    while let Some(character) = characters.next() {
        if let Some(current) = quote {
            output.push(character);
            if character == current {
                quote = None;
            }
        } else if matches!(character, '\'' | '"') {
            quote = Some(character);
            output.push(character);
        } else if character == '/' && characters.peek() == Some(&'*') {
            characters.next();
            let mut closed = false;
            while let Some(comment) = characters.next() {
                if comment == '*' && characters.peek() == Some(&'/') {
                    characters.next();
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(invalid("SVG样式注释不完整"));
            }
        } else {
            output.push(character);
        }
    }
    Ok(output)
}

fn local_fragment(value: &str) -> bool {
    let value = value.trim();
    value.starts_with('#')
        && !value
            .chars()
            .any(|character| character.is_control() || matches!(character, '<' | '>' | '"' | '\''))
}

pub fn safe_css(source: &str) -> Result<()> {
    let decoded = css_unescape(source)?;
    let normalized = css_without_comments(&decoded)?.to_ascii_lowercase();
    let compact = normalized
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect::<String>();
    if [
        "@import",
        "@font-face",
        "@keyframes",
        "@-webkit-keyframes",
        "expression(",
        "javascript:",
        "vbscript:",
        "behavior:",
        "-moz-binding",
        "image-set(",
        "image(",
        "src(",
        "animation:",
        "animation-",
        "transition:",
        "transition-",
    ]
    .iter()
    .any(|pattern| compact.contains(pattern))
    {
        return Err(invalid("SVG样式含外部或动态内容"));
    }
    let mut remaining = normalized.as_str();
    while let Some(position) = remaining.find("url") {
        remaining = &remaining[position + 3..];
        let after = remaining.trim_start();
        let Some(argument) = after.strip_prefix('(') else {
            continue;
        };
        let end = argument
            .find(')')
            .ok_or_else(|| invalid("SVG URL语法无效"))?;
        let value = argument[..end].trim();
        let value = if value.starts_with('\'') || value.starts_with('"') {
            let quote = value.as_bytes()[0] as char;
            value
                .strip_prefix(quote)
                .and_then(|value| value.strip_suffix(quote))
                .ok_or_else(|| invalid("SVG URL引号无效"))?
        } else {
            value
        };
        if !local_fragment(value) {
            return Err(invalid("SVG URL只允许本地片段"));
        }
        remaining = &argument[end + 1..];
    }
    Ok(())
}

pub fn validate(source:&str, print:bool)->Result<bool>{
    let mut reader = Reader::from_str(source);
    let mut depth = 0usize;
    let mut elements = 0usize;
    let mut root_seen = false;
    let mut style_depth = None;
    let mut style = String::new();
    let mut requires_fonts = false;
    loop {
        let event = reader.read_event().map_err(|e|e.to_string())?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let local = element.local_name();
                let name = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                if print && matches!(name.as_str(),"image"|"style"){ return Err(invalid("打印SVG不支持图片或样式元素")); }
                if depth == 0 {
                    if root_seen || name != "svg" {
                        return Err(invalid("SVG须为单一svg根元素"));
                    }
                    root_seen = true;
                }
                if style_depth.is_some() {
                    return Err(invalid("SVG样式元素不能嵌套其他元素"));
                }
                if matches!(
                    name.as_str(),
                    "script"
                        | "foreignobject"
                        | "iframe"
                        | "object"
                        | "embed"
                        | "animate"
                        | "animatetransform"
                        | "animatemotion"
                        | "animatecolor"
                        | "set"
                        | "discard"
                        | "handler"
                        | "listener"
                        | "audio"
                        | "video"
                        | "img"
                        | "link"
                        | "meta"
                        | "base"
                        | "input"
                        | "source"
                        | "track"
                        | "frame"
                        | "frameset"
                        | "applet"
                        | "portal"
                        | "fencedframe"
                        | "form"
                        | "body"
                ) {
                    return Err(invalid("SVG含执行内容、嵌入网页或动画"));
                }
                requires_fonts |= matches!(name.as_str(), "text" | "tspan" | "textpath");
                for attribute in element.attributes() {
                    let attribute = attribute.map_err(|_| invalid("SVG属性无效或重复"))?;
                    let local = attribute.key.local_name();
                    let key = String::from_utf8_lossy(local.as_ref()).to_ascii_lowercase();
                    let value = attribute.decode_and_unescape_value(reader.decoder()).map_err(|e|e.to_string())?;
                    if key.starts_with("on")
                        || key == "base"
                        || (matches!(key.as_str(), "href" | "src") && !local_fragment(&value))
                    {
                        return Err(invalid("SVG属性含执行内容或外部引用"));
                    }
                    safe_css(&value)?;
                }
                elements += 1;
                if elements > MAX_XML_ELEMENTS || depth + 1 > MAX_XML_DEPTH {
                    return Err(invalid("SVG结构超过安全限额"));
                }
                if !empty {
                    depth += 1;
                    if name == "style" {
                        style_depth = Some(depth);
                        style.clear();
                    }
                }
            }
            Event::End(_) => {
                if style_depth == Some(depth) {
                    safe_css(&style)?;
                    style_depth = None;
                    style.clear();
                }
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid("SVG结束元素不匹配"))?;
            }
            Event::Text(text) => {
                let text = text.decode().map_err(|_| invalid("SVG文字编码无效"))?;
                if style_depth.is_some() {
                    style.push_str(&text);
                } else if depth == 0 && !text.trim().is_empty() {
                    return Err(invalid("SVG根元素外含非空文字"));
                }
            }
            Event::CData(text) => {
                let text = text.decode().map_err(|_| invalid("SVG文字编码无效"))?;
                if style_depth.is_some() {
                    style.push_str(&text);
                } else if depth == 0 {
                    return Err(invalid("SVG根元素外含CDATA"));
                }
            }
            Event::GeneralRef(reference) => {
                if depth==0 {return Err(invalid("SVG根元素外含实体"));}
                let character =
                    reference
                        .resolve_char_ref().map_err(|e|e.to_string())?
                        .or_else(|| match reference.as_ref() {
                            b"amp" => Some('&'),
                            b"lt" => Some('<'),
                            b"gt" => Some('>'),
                            b"quot" => Some('"'),
                            b"apos" => Some('\''),
                            _ => None,
                        });
                let character = character.ok_or_else(|| invalid("SVG不允许自定义实体"))?;
                if style_depth.is_some() {
                    style.push(character);
                }
            }
            Event::DocType(_) | Event::PI(_) => {
                return Err(invalid("SVG不允许DTD或处理指令"));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !root_seen || depth != 0 {
        return Err(invalid("SVG结构不完整"));
    }
    Ok(requires_fonts)
}
