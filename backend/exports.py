"""Self-contained classroom HTML and editable Word / A4 PDF question exports.

No skill files or hosted services are used at runtime. Source images are preserved;
WEBP is decoded to PNG only when required by the Word/PDF containers.
"""
from __future__ import annotations

import base64
import html
import hashlib
import io
import json
import mimetypes
import re
import uuid
from dataclasses import dataclass, field
from functools import lru_cache
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlparse

from PIL import Image, ImageDraw, ImageFont


@dataclass
class Node:
    tag: str
    attrs: dict = field(default_factory=dict)
    children: list = field(default_factory=list)

    def text(self):
        return ''.join(c if isinstance(c, str) else c.text() for c in self.children)


class TreeParser(HTMLParser):
    VOID = {'img', 'br', 'hr', 'input', 'meta', 'link', 'source', 'wbr'}

    def __init__(self, source):
        super().__init__(convert_charrefs=True)
        self.root = Node('root')
        self.stack = [self.root]
        self.feed(source or '')

    def handle_starttag(self, tag, attrs):
        tag = tag.split(':')[-1].lower()
        node = Node(tag, dict(attrs))
        self.stack[-1].children.append(node)
        if tag not in self.VOID:
            self.stack.append(node)

    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
        if self.stack[-1].tag == tag:
            self.stack.pop()

    def handle_endtag(self, tag):
        tag = tag.split(':')[-1].lower()
        for i in range(len(self.stack) - 1, 0, -1):
            if self.stack[i].tag == tag:
                del self.stack[i:]
                break

    def handle_data(self, data):
        self.stack[-1].children.append(data)


def _group_options(node):
    """Group adjacent, explicit A-D paragraphs in an export-only parsed tree."""
    if isinstance(node, str):
        return node
    for child in node.children:
        _group_options(child)
    if 'options' in node.attrs.get('class','').split():
        return node
    def label(item):
        if not isinstance(item, Node) or item.tag != 'p' or 'option' not in item.attrs.get('class', '').split():
            return ''
        for child in item.children:
            if isinstance(child, Node) and 'option-label' in child.attrs.get('class', '').split():
                return re.sub(r'[.．、:：]$', '', child.text().strip())
        return ''
    children=node.children; result=[]; index=0
    while index<len(children):
        cursor=index; choices=[]
        for expected in 'ABCD':
            while cursor<len(children) and isinstance(children[cursor],str) and not children[cursor].strip(): cursor+=1
            if cursor>=len(children) or label(children[cursor])!=expected: break
            choices.append(children[cursor]); cursor+=1
        if len(choices)==4:
            result.append(Node('div',{'class':'options auto-options'},choices)); index=cursor
        else:
            result.append(children[index]); index+=1
    node.children=result
    return node


def _option_columns(choices, available_width, text_width, font_size=10.5, gap=8, classes=()):
    """Measure the export's actual font and formula layout, in points, without scaling."""
    def graphic(node):
        return isinstance(node,Node) and (node.tag in {'img','svg'} or any(graphic(child) for child in node.children))
    if any(graphic(choice) for choice in choices):
        longest=max((len(choice.text()) for choice in choices),default=0)
        limit=1 if 'cols1' in classes or longest>35 else (2 if 'cols2' in classes or longest>16 else 4)
        def image_width(node,inherited=0):
            if not isinstance(node,Node):return 0
            width=float(node.attrs.get('data-print-width-mm',inherited))
            return width*72/25.4 if node.tag=='img' else max((image_width(c,width) for c in node.children),default=0)
        required=max((image_width(choice) for choice in choices),default=0)
        return next((n for n in (4,2,1) if n<=limit and required<=(available_width-(n-1)*gap)/n),1)
    def width(node):
        if isinstance(node,str): return text_width(node)
        if node.tag in SKIP: return 0
        if node.tag=='math': return _math_image(node)[1][0]*font_size/54
        if node.tag in {'sub','sup'}: return text_width(node.text())*.7
        if 'fraction' in node.attrs.get('class','').split():
            children=[child for child in node.children if isinstance(child,Node)]
            if len(children)>=2:
                return _math_image(Node('math',children=[Node('mfrac',children=[_html_to_math(child) for child in children[:2]])]))[1][0]*font_size/54
        return sum(width(child) for child in node.children)
    widest=max((width(choice) for choice in choices),default=0)
    return next((columns for columns in (4,2,1) if widest+gap<=available_width/columns),1)


def _image_bytes(src: str, asset_dir: Path) -> tuple[bytes, str]:
    """Resolve managed assets only; never fetch an external URL during export."""
    if src.startswith('data:'):
        header, encoded = src.split(',', 1)
        data = base64.b64decode(encoded) if ';base64' in header else unquote(encoded).encode()
        mime = header[5:].split(';')[0]
    else:
        parsed = urlparse(src)
        if parsed.scheme or parsed.netloc:
            raise ValueError('导出素材必须已导入本地：' + src[:120])
        relative = unquote(parsed.path).replace('\\', '/')
        relative = relative.split('/assets/', 1)[-1] if '/assets/' in relative else relative.lstrip('/')
        root = Path(asset_dir).resolve()
        target = (root / relative).resolve()
        if not target.is_relative_to(root) or not target.is_file():
            raise ValueError('缺少题目图片素材：' + src[:120])
        data = target.read_bytes()
        mime = mimetypes.guess_type(target.name)[0] or ''
    # MIME-less imported WEBP and other data URIs must retain their real type.
    if data.lstrip().startswith(b'<svg') or b'<svg' in data[:256]:
        return data, 'image/svg+xml'
    try:
        with Image.open(io.BytesIO(data)) as picture:
            mime = Image.MIME.get(picture.format, mime)
    except Exception:
        if not mime.startswith('image/'):
            raise ValueError('无法识别图片格式')
    return data, mime or 'image/png'


def _raster_image(src, asset_dir):
    data, mime = _image_bytes(src, asset_dir)
    if mime == 'image/svg+xml':
        try:
            import cairosvg
            data = cairosvg.svg2png(bytestring=data)
        except Exception:
            # Pure-Python SVG -> ReportLab PDF -> MuPDF avoids native Cairo on
            # Windows. Local SVG defs/use remain vector paths during conversion.
            try:
                from svglib.svglib import svg2rlg
                from reportlab.graphics import renderPDF
                import pymupdf as fitz
                drawing = svg2rlg(io.BytesIO(data))
                if drawing is None or not drawing.width or not drawing.height:
                    raise ValueError('empty SVG')
                vector = renderPDF.drawToString(drawing)
                pdf = fitz.open(stream=vector, filetype='pdf')
                data = pdf[0].get_pixmap(matrix=fitz.Matrix(2, 2), alpha=False).tobytes('png')
                pdf.close()
            except Exception as exc:
                raise ValueError('SVG 导出需要安装 svglib 和 PyMuPDF，或可用的 CairoSVG') from exc
    with Image.open(io.BytesIO(data)) as image:
        image.load()
        rgba = image.convert('RGBA')
    white = Image.new('RGBA', rgba.size, 'white')
    white.alpha_composite(rgba)
    output = io.BytesIO()
    white.convert('RGB').save(output, 'PNG')
    output.seek(0)
    return output, rgba.size


def _blank_glyphs_only(node):
    """Ignore text styling, but never erase a formula or graphic in a blank."""
    return all(isinstance(child, str) or
               (child.tag in {'span', 'i', 'em', 'b', 'strong', 'u'} and _blank_glyphs_only(child))
               for child in node.children)


def _safe_html(node, asset_dir, allow_layout=False, _in_math=False):
    if isinstance(node, str):
        return html.escape(node)
    if node.tag in {'script', 'style', 'iframe', 'object', 'embed', 'input', 'button', 'link', 'meta'}:
        return ''
    in_math = _in_math or node.tag == 'math'
    blank = not in_math and ('blank' in node.attrs.get('class', '').split()
                             or node.attrs.get('data-math-role') == 'blank')
    # Legacy answer sites contain underscore glyphs as well as a CSS border.
    # Serialize one empty site, preserving its typographic length and any
    # explicit source width. Work on output attributes, never the source tree.
    blank_line = blank and _blank_glyphs_only(node) and re.fullmatch(r'[\s_＿]*', node.text()) is not None
    content = '' if blank_line else ''.join(_safe_html(child, asset_dir, allow_layout, in_math) for child in node.children)
    if node.tag == 'root':
        return content
    attrs = {}
    for key, value in node.attrs.items():
        if (key in {'class', 'alt', 'title', 'colspan', 'rowspan', 'display', 'mathvariant', 'encoding', 'width', 'height', 'open', 'close', 'separators', 'data-math-role'} or (in_math and key == 'stretchy' and value in {'true', 'false'}) or (allow_layout and key == 'style')) and value:
            attrs[key] = value
    if blank:
        if 'blank' not in attrs.get('class', '').split():
            attrs['class'] = (attrs.get('class', '') + ' blank').strip()
        line = re.sub(r'[ \t\r\n\f]+', ' ', node.text()).strip(' ')
        width = sum({'_':.5, '＿':1, '\u3000':1, '\u00a0':.25, ' ':.25}.get(char, 0) for char in line)
        style = attrs.get('style', '')
        if blank_line and width and not re.search(r'(?:^|;)\s*width\s*:', style, re.I):
            attrs['style'] = style.rstrip('; ') + (';' if style.strip() else '') + f'width:{width:g}em'
    if node.tag == 'img':
        data, mime = _image_bytes(node.attrs.get('src', ''), asset_dir)
        attrs['src'] = 'data:' + mime + ';base64,' + base64.b64encode(data).decode('ascii')
        attrs['draggable'] = 'false'
        attrs['class'] = (attrs.get('class', '') + ' question-image').strip()
    elif node.tag == 'math':
        attrs['xmlns'] = 'http://www.w3.org/1998/Math/MathML'
    attr = ''.join(' ' + k + '="' + html.escape(str(v), quote=True) + '"' for k, v in attrs.items())
    return '<' + node.tag + attr + '>' + content + ('' if node.tag in TreeParser.VOID else '</' + node.tag + '>')


def _question_pages(question):
    stem = question.get('stem_html') or ''
    pages = question.get('pages') or []
    # Managed imports aggregate all pages into stem_html. The individual pages
    # are authoritative, so never emit that aggregate a second time.
    result = []
    for index, page in enumerate(pages):
        source = page.get('html', '') if isinstance(page, dict) else str(page)
        if source.strip():
            identifier = page.get('id') if isinstance(page, dict) else None
            result.append((str(identifier or f"{question.get('id', 'q')}-page-{index + 1}"), source))
    if not result and stem:
        result.append((str(question.get('id', 'q')) + '-stem', stem))
    if not result:
        text = html.escape(question.get('plain_text') or question.get('title') or '')
        result.append((str(question.get('id', 'q')) + '-stem', '<p>' + text + '</p>'))
    return result


@lru_cache(maxsize=1)
def _source_layouts():
    return json.loads(Path(__file__).with_name('source_layouts.json').read_text(encoding='utf-8'))


def _html_source_pages(question):
    """Use imported originals, while respecting reviewed or edited question bodies."""
    source_pages = question.get('source_pages') or []
    current_pages = question.get('pages') or []
    if not source_pages or question.get('body_edited') or question.get('reviewed') or question.get('transcription_status') == 'reviewed':
        return None
    unchanged = current_pages == source_pages
    candidate = (question.get('transcription_status') == 'structured_candidate'
                 and question.get('transcription', {}).get('method') == 'svg-data-text-coordinate-v4'
                 and [p.get('id') for p in current_pages] == [p.get('id') for p in source_pages])
    if not (unchanged or candidate):
        return None
    layouts = _source_layouts()
    if question.get('source_sha256') != layouts['source_sha256']:
        return None
    result = []
    for page in source_pages:
        layout = layouts['pages'].get(question.get('source_key', '') + '::' + page['id'])
        if not layout or hashlib.sha256(page['html'].encode()).hexdigest() != layout['sha256']:
            return None
        tree = TreeParser(page['html']).root
        for styled in layout['styles']:
            node = tree
            for index in styled['path']:
                node = [child for child in node.children if isinstance(child, Node)][index]
            node.attrs['style'] = styled['style']
        result.append((page['id'], tree, layout['classes']))
    return result


def _label(question, number):
    score = question.get('score')
    suffix = f'（{float(score):g} 分）' if score is not None else ''
    return f'第 {number} 题{suffix}'


def _metadata(question):
    chunks = []
    for name, key in [('知识点', 'knowledge'), ('方法', 'methods'), ('难度', 'difficulty')]:
        value = question.get(key)
        if value:
            if isinstance(value, (list, tuple)):
                value = '、'.join(str(item) for item in value)
            chunks.append(f'{name}：{value}')
    return '  '.join(chunks)


def _export_html(questions, teacher, output_path, asset_dir, title):
    rendered = []
    for number, question in enumerate(questions, 1):
        label = f'第 {number} 题'
        originals = _html_source_pages(question)
        pages = originals or [(page_id, _group_options(TreeParser(source).root), None) for page_id, source in _question_pages(question)]
        for index, (page_id, tree, source_classes) in enumerate(pages):
            unique = str(question.get('id', number)) + '::' + page_id
            continuation = f' · 续页 {index + 1}/{len(pages)}' if len(pages) > 1 else ''
            content = _safe_html(tree, asset_dir, allow_layout=source_classes is not None)
            answer = None
            if teacher and index == len(pages) - 1 and question.get('answer_reviewed') is True and question.get('answer_html'):
                answer = '<details open><summary>参考答案</summary>' + _safe_html(TreeParser(question['answer_html']).root, asset_dir) + '</details>'
                if not originals:
                    content += answer
            rendered.append({'id': unique, 'label': label + continuation, 'html': content,
                             'sourceLayout': source_classes,
                             'answerSpace': max(0, min(100, int(question.get('answer_space', 0)))) if index == len(pages) - 1 else 0})
            if answer and originals:
                rendered.append({'id': unique + '-answer', 'label': label + ' · 参考答案',
                                 'html': answer, 'sourceLayout': None, 'answerSpace': 0})
    data = json.dumps(rendered, ensure_ascii=False).replace('</', '<\\/')
    runtime = Path(__file__).with_name('touch_runtime.js').read_text(encoding='utf-8')
    # HTML raw-text parsing closes scripts even inside JS string literals.
    runtime = re.sub(r'</script', lambda match: '<\\/script', runtime, flags=re.I)
    safe_title = html.escape(title)
    document = (HTML_TEMPLATE.replace('{{TITLE}}', safe_title)
                .replace('{{EXPORT_ID}}', uuid.uuid4().hex)
                .replace('{{PAGES}}', data).replace('{{RUNTIME}}', runtime))
    output_path.write_text(document, encoding='utf-8')


HTML_TEMPLATE = '''<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no"><meta name="renderer" content="webkit"><title>{{TITLE}}</title>
<style>
*{box-sizing:border-box}html,body{margin:0;width:100%;height:100%;overflow:hidden;background:#171a20;color:#111;font-family:'Times New Roman',SimSun,'Songti SC',STSong,serif}body,.sheet,#ink,.question-image{touch-action:none;overscroll-behavior:none}button,select,input{font:inherit}button,select{min-width:44px;min-height:44px;cursor:pointer}button:focus-visible,select:focus-visible{outline:3px solid #5478a6;outline-offset:3px}button:disabled{opacity:.3;cursor:default}button{border:1px solid #cbd3de;border-radius:6px;background:#fbfcfe;color:#111;padding:8px 14px}.workspace{position:fixed;inset:0;overflow:hidden}.sheet{position:absolute;left:50%;top:50%;width:1600px;height:900px;transform-origin:center;background:#fff;overflow:hidden;box-shadow:0 18px 65px #0005}.content{position:relative;width:1600px;height:900px;padding:108px 86px 120px;font-size:35px;line-height:1.65;overflow:hidden;overflow-wrap:anywhere}.page-head{position:absolute;left:86px;right:86px;top:28px;min-height:49px;border-bottom:2px solid #28313e;display:flex;justify-content:space-between;align-items:flex-end;padding-bottom:10px;gap:30px}.page-head h2{font-size:31px;line-height:1.3;margin:0}.lesson-context{font-size:22px;line-height:1.3;color:#606e7f;text-align:right;max-width:650px}.content p{margin:0 0 18px}.content img{max-width:1428px;max-height:650px;height:auto;object-fit:contain;display:inline-block;transform-origin:0 0;vertical-align:middle;-webkit-user-drag:none;user-select:none}.content math{font-family:'Times New Roman','Cambria Math',serif}.content table{border-collapse:collapse;max-width:100%;font-size:inherit}.content td,.content th{border:1px solid #bbc4d0;padding:8px 16px}.content aside{font-size:23px;color:#4b607a;margin-top:25px}.content details{border-top:1px solid #dae2ee;margin-top:25px;padding:15px 0}.content summary{cursor:pointer}.content pre{white-space:pre-wrap;font-size:inherit}.content .options,.content .subitems{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:36px 28px;margin:0 0 18px;align-items:baseline;list-style:none;padding:0}.content .options.cols4{grid-template-columns:repeat(4,minmax(0,1fr))}.content .options.cols1,.content .subitems.cols1{grid-template-columns:minmax(0,1fr)}.content .options>p.option{margin:0;min-width:0}.content .option-label{margin-right:.4em}.content .math-item{display:flex;align-items:baseline;gap:0;min-width:0}.content .item-label{flex:0 0 2.6em;font-style:normal;white-space:nowrap}.content .subitems .item-label{flex-basis:2.6em}.content .item-body{min-width:0}.content .blank{display:inline-block;min-width:3em;border-bottom:2px solid #222;height:1em;vertical-align:baseline}.content .fraction{display:inline-flex;vertical-align:middle;flex-direction:column;line-height:1.1;text-align:center}.content .fraction>span:first-child{border-bottom:1.5px solid;padding-bottom:3px}.content .fraction>span:last-child{padding-top:3px}.content .figure-group{display:inline-block;max-width:720px;vertical-align:top;padding:8px}.content .figure-group img{max-width:680px;max-height:430px}.content .source-panel{max-width:100%}.content .source-panel img{max-width:1428px;max-height:650px}.content .figure-caption{font-size:35px;text-align:center}.content .graphic-options{grid-template-columns:repeat(4,minmax(0,1fr));gap:28px;margin-top:18px;align-items:start}.content .graphic-options .figure-group{display:block;width:100%;max-width:100%;padding:8px}.content .graphic-options img{display:block;width:100%;max-width:100%;height:300px;object-fit:contain}.content .graphic-options .figure-caption{margin-top:12px}.content .with-figure{display:grid;grid-template-columns:minmax(0,845px) minmax(0,1fr);gap:35px;align-items:start}.content .with-figure .figure-group{display:block;width:100%;max-width:100%}.content .with-figure img{display:block;max-width:100%;max-height:550px}.content .subq{margin-left:32px}.content i,.content em{font-family:'Times New Roman',serif}.content .answer-space{height:calc(var(--lines)*55px);max-height:160px}.content .slide-head{display:flex;align-items:baseline;gap:30px;margin-bottom:20px}.content .slide-title{font-size:31px;font-weight:bold}.content .lesson-label{font-size:22px;color:#606e7f}.math-letter,[data-math-role=variable],[data-math-role=identifier]{font-family:'Times New Roman',serif;font-style:italic}.unit,.math-abbreviation,[data-math-role=unit],[data-math-role=abbreviation],mn,mo,mtext{font-style:normal}
#ink{position:absolute;inset:0;width:1600px;height:900px;z-index:5;touch-action:none;pointer-events:none}.drawing #ink{pointer-events:auto}.images .question-image{touch-action:none;cursor:grab}.toolbar{position:fixed;z-index:120;left:50%;bottom:13px;transform:translateX(-50%);display:flex;align-items:center;gap:5px;padding:6px;background:#202b3a;border-radius:9px;white-space:nowrap;max-width:calc(100vw - 20px)}.toolbar button,.toolbar summary,.toolbar select{border:0;border-radius:5px;min-height:46px;background:#394657;color:white;font-size:20px;padding:0 12px}.toolbar button.active{background:#edf2f8;color:#111;font-weight:bold}.toolbar details>summary{display:flex;align-items:center;cursor:pointer;list-style:none;min-width:64px}.toolbar summary::-webkit-details-marker{display:none}.tool-panel{position:absolute;right:0;bottom:70px;display:flex;flex-wrap:wrap;gap:8px;align-items:center;width:580px;max-width:calc(100vw - 20px);padding:14px;border-radius:10px;background:#202b3a;color:white;white-space:normal;box-shadow:0 6px 28px #0004}.tool-panel label{display:flex;align-items:center;gap:8px;min-height:46px}.tool-panel #page-select{width:100%}.tool-panel input[type=color]{width:46px;height:46px;padding:0;border:0}.tool-panel input[type=range]{width:120px;min-height:46px}.tool-panel #status{font-size:16px;line-height:1.4;width:100%;color:#d7dfeb}.toolbar [hidden]{display:none!important}#restore-file{display:none}.nav-arrow{position:fixed;top:50%;transform:translateY(-50%);width:54px;height:94px;border:0;border-radius:10px;background:#202b3a44;color:#fff;font-family:serif;font-size:46px;z-index:30;padding:0}#prev{left:12px}#next{right:12px}.page-counter{position:absolute;right:40px;bottom:100px;color:#637084;font-size:20px;pointer-events:none}.mode-hint{position:absolute;bottom:78px;left:50%;transform:translateX(-50%);font-size:18px;color:#68768a;white-space:nowrap;pointer-events:none}.directory{position:absolute;inset:0;z-index:40;padding:45px 74px 145px;background:#fff}.directory[hidden]{display:none}.directory-top{display:flex;gap:24px;align-items:center;border-bottom:2px solid #29303c;padding-bottom:16px}.directory-top h2{flex:1;font-size:40px;line-height:1.25;margin:6px 0;overflow-wrap:anywhere}.directory button{min-width:var(--touch-size,46px);min-height:var(--touch-size,46px)}.directory-top button,.directory-pages button{font-size:24px}.directory-grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:12px 18px;margin-top:18px}.directory-grid button{display:flex;align-items:center;gap:14px;height:98px;text-align:left;padding:8px 18px;min-width:0}.card-no{flex:0 0 40px;font-size:28px;color:#738296}.card-title{font-size:30px;line-height:1.2;overflow-wrap:anywhere;min-width:0}.directory-pages{position:absolute;right:74px;bottom:124px;display:flex;gap:15px}.directory-pages[hidden]{display:none}@media(max-width:700px){.toolbar{flex-wrap:wrap;justify-content:center;width:max-content;bottom:8px;gap:4px}.toolbar button,.toolbar summary{font-size:16px;padding:0 8px;min-height:44px}.tool-panel{bottom:114px}.nav-arrow{width:44px;height:64px;font-size:36px}#prev{left:2px}#next{right:2px}}@media print{.toolbar,.nav-arrow,.directory,.mode-hint,.page-counter{display:none!important}.sheet{box-shadow:none}}
/* Original imported page geometry: styles come from the static layout map. */
.content.source-layout{padding:0;overflow:hidden;overflow-wrap:normal}.content.source-layout .qtext{position:absolute;left:86px;top:108px;width:1428px;font-size:35px;line-height:1.65;max-height:none}.content.source-layout.layout-right .qtext{width:845px}.content.source-layout .figure-group{position:absolute;display:block;max-width:none;padding:8px;border:2px solid transparent;border-radius:8px;background:#fff}.content.source-layout .figure-group img{display:block;width:100%;max-width:100%;height:auto;max-height:none}.content.source-layout .option-figure img{aspect-ratio:1.08;object-fit:contain}.content.source-layout .figure-caption{font-size:28px;text-align:center;margin-top:10px}.content.source-layout .option-figure .figure-caption{font-size:38px;line-height:1.25}.content.source-layout .source-panel{display:block;width:100%;height:auto;max-height:none;max-width:100%}.content.source-layout .options,.content.source-layout .subitems{grid-template-columns:repeat(2,minmax(0,1fr));gap:1.028571em .8em;line-height:1.685714}.content.source-layout .options.cols1,.content.source-layout .subitems.cols1{grid-template-columns:minmax(0,1fr)}.content.source-layout .options.graphic-label-row{grid-template-columns:repeat(4,minmax(0,1fr))}.content.source-layout.layout-compact .qtext{font-size:30px;line-height:1.65}.content.source-layout .item-label{flex:0 0 1.6em;white-space:nowrap}.content.source-layout .subitems .item-label{flex-basis:2.057143em;white-space:normal}.content.source-layout .answer-space{display:none}
.source-layout .math-letter,.source-layout [data-math-role=variable],.source-layout [data-math-role=identifier]{font-family:'Times New Roman',serif!important;font-style:italic!important}.source-layout .unit,.source-layout .math-abbreviation,.source-layout [data-math-role=unit],.source-layout [data-math-role=abbreviation],.source-layout [data-math-role=number],.source-layout [data-math-role=symbol],.source-layout mn,.source-layout mo,.source-layout mtext{font-family:'Times New Roman',serif!important;font-style:normal!important}.source-layout mi[data-math-role=variable],.source-layout mi[data-math-role=identifier]{math-style:normal}.source-layout .unit *,.source-layout .math-abbreviation *,.source-layout [data-math-role=unit] *,.source-layout [data-math-role=abbreviation] *{font-style:normal!important}
</style></head><body>
<main class="workspace"><section class="sheet" id="sheet"><article class="content" id="content"></article><canvas id="ink" aria-label="板书画布"></canvas><div id="page-counter" class="page-counter"></div><div id="mode-hint" class="mode-hint">浏览 · 可切换画笔或图片手势</div><section id="directory" class="directory" hidden><div class="directory-top"><h2>{{TITLE}}</h2><button id="close-directory">返回题目</button></div><div id="directory-grid" class="directory-grid"></div><div id="directory-pages" class="directory-pages" hidden><button id="directory-prev">上一页目录</button><button id="directory-next">下一页目录</button></div></section></section></main>
<button id="prev" class="nav-arrow" aria-label="上一页">&#8249;</button><button id="next" class="nav-arrow" aria-label="下一页">&#8250;</button>
<nav class="toolbar" aria-label="课件工具"><button id="directory-button">目录</button><button id="mode-view" class="active">浏览</button><button id="mode-pen">画笔</button><button id="mode-erase">橡皮擦</button><button id="mode-image">图片手势</button><button id="undo">撤销</button><button id="clear">清除本页</button><button id="fullscreen">全屏</button><button id="save-html">保存含笔迹 HTML</button><details id="more-tools"><summary>更多</summary><div class="tool-panel"><select id="page-select" aria-label="选择题目页"></select><label>颜色<input type="color" id="ink-color" value="#df2435"></label><label>笔宽<input type="range" id="ink-width" min="2" max="18" value="4"></label><button id="reset-images">图片复位</button><button id="save-state">保存记录</button><button id="restore">恢复记录</button><input id="restore-file" type="file" accept="application/json,.json"><div id="status" role="status" aria-live="polite">画笔模式可直接板书；图片手势模式支持拖动、双指缩放和鼠标滚轮缩放。</div></div></details></nav>
<script type="application/json" id="export-id">"{{EXPORT_ID}}"</script><script type="application/json" id="course-data">{{PAGES}}</script><script type="application/json" id="saved-state">{}</script><script>{{RUNTIME}}</script>
</body></html>'''


BLOCKS = {'p', 'div', 'section', 'article', 'li', 'tr', 'h1', 'h2', 'h3', 'h4', 'blockquote'}
SKIP = {'script', 'style', 'annotation', 'annotation-xml', 'iframe', 'object', 'embed'}


def _tokens(node, image_context='diagram'):
    """Ordered text, image and formula tokens, with paragraph boundaries."""
    if isinstance(node, str):
        if node:
            yield ('text', node)
        return
    if node.tag in SKIP:
        return
    classes = set(node.attrs.get('class', '').split())
    if classes & {'slide-head', 'lesson-label', 'slide-title'}:
        return
    if 'options' in classes:
        yield ('options', node)
        return
    if 'source-panel' in classes:
        image_context = 'source'
    elif 'print-figure' in classes:
        image_context = 'print'
    if node.tag == 'img':
        yield ('image', {'src': node.attrs.get('src', ''), 'full_width': image_context == 'source', 'print_figure': image_context == 'print'})
        return
    if node.tag == 'math':
        yield ('math', node)
        return
    if node.tag == 'table':
        yield ('table', node)
        return
    if 'blank' in classes:
        yield ('text', node.text() or '________')
        return
    if 'fraction' in classes:
        items = [c for c in node.children if isinstance(c, Node)]
        if len(items) >= 2:
            yield ('math', Node('math', children=[Node('mfrac', children=[_html_to_math(items[0]), _html_to_math(items[1])])]))
            return
    if node.tag in {'sup', 'sub'}:
        yield (node.tag, node.text())
        return
    if node.tag in {'br', 'hr'}:
        yield ('break', '')
        return
    if node.tag in BLOCKS:
        yield ('break', '')
    for child in node.children:
        yield from _tokens(child, image_context)
    if node.tag in {'td', 'th'}:
        yield ('text', '  ')
    if node.tag in BLOCKS:
        yield ('break', '')


def _html_to_math(node):
    if isinstance(node, str):
        return Node('mtext', children=[node])
    if node.tag == 'math':
        return Node('mrow', children=node.children)
    return Node('mrow', children=[_html_to_math(child) for child in node.children])


def _table_rows(node):
    if isinstance(node, str):
        return []
    if node.tag == 'tr':
        return [[c for c in node.children if isinstance(c, Node) and c.tag in {'td', 'th'}]]
    return [row for child in node.children for row in _table_rows(child)]


def _math_children(node):
    return [child for child in node.children if isinstance(child, Node) and child.tag not in SKIP]


def _math_to_omml(node):
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn
    tag = node.tag
    children = _math_children(node)

    def element(name, values=()):
        el = OxmlElement('m:' + name)
        for value in values:
            if name in {'e', 'num', 'den', 'sup', 'sub', 'lim'} and value.tag == qn('m:e'):
                for child in list(value):
                    el.append(child)
            else:
                el.append(value)
        return el

    def sequence(source):
        return element('e', [_math_to_omml(item) for item in _math_children(source)])

    def term(i, name):
        return element(name, [_math_to_omml(children[i])]) if i < len(children) else element(name)

    if tag == 'mspace':
        match = re.fullmatch(r'\s*([0-9.]+)\s*(em|ex|mm|cm|in|pt|px)?\s*', node.attrs.get('width', '2em'))
        value, unit = (float(match[1]), match[2] or 'em') if match else (2, 'em')
        width = value * {'em':10.5,'ex':5.25,'mm':72/25.4,'cm':720/25.4,'in':72,'pt':1,'px':.75}[unit]
        # A normal math run supports Word character spacing in twentieths of a
        # point. One TNR nonbreaking space is .25 em; spacing preserves fractions
        # and physical units while leaving the formula fully editable.
        run = element('r'); prop = element('rPr'); prop.append(element('nor')); run.append(prop)
        fonts = OxmlElement('w:rPr'); spacing = OxmlElement('w:spacing')
        spacing.set(qn('w:val'), str(round((max(0,width)-2.625)*20))); fonts.append(spacing); run.append(fonts)
        content = element('t'); content.set(qn('xml:space'), 'preserve'); content.text = '\u00a0'; run.append(content)
        return run
    if tag in {'mi', 'mn', 'mo', 'mtext', 'ms'}:
        run = element('r')
        if tag in {'mn', 'mo', 'mtext'}:
            prop = element('rPr')
            sty = element('sty')
            sty.set(qn('m:val'), 'p')
            prop.append(sty)
            run.append(prop)
        text = element('t')
        text.text = node.text()
        run.append(text)
        return run
    if tag == 'mfrac':
        return element('f', [term(0, 'num'), term(1, 'den')])
    if tag in {'msup', 'msub'}:
        return element('sSup' if tag == 'msup' else 'sSub', [term(0, 'e'), term(1, 'sup' if tag == 'msup' else 'sub')])
    if tag == 'msubsup':
        return element('sSubSup', [term(0, 'e'), term(1, 'sub'), term(2, 'sup')])
    if tag in {'msqrt', 'mroot'}:
        pr = element('radPr')
        hide = element('degHide')
        hide.set(qn('m:val'), '1' if tag == 'msqrt' else '0')
        pr.append(hide)
        return element('rad', [pr, term(1, 'deg') if tag == 'mroot' else element('deg'), term(0, 'e') if tag == 'mroot' else sequence(node)])
    if tag == 'mfenced':
        pr = element('dPr')
        for attr, name, default in [('open', 'begChr', '('), ('close', 'endChr', ')'), ('separators', 'sepChr', ',')]:
            value = element(name)
            value.set(qn('m:val'), node.attrs.get(attr, default))
            pr.append(value)
        return element('d', [pr] + [element('e', [_math_to_omml(child)]) for child in children])
    if tag in {'mover', 'munder', 'munderover'}:
        if tag in {'mover','munder'} and len(children)==2 and children[1].text().strip() in {'¯','‾','―'}:
            position=element('pos');position.set(qn('m:val'),'top' if tag=='mover' else 'bot')
            return element('bar',[element('barPr',[position]),term(0,'e')])
        if tag == 'munderover':
            lower = element('limLow', [term(0, 'e'), term(1, 'lim')])
            return element('limUpp', [element('e', [lower]), term(2, 'lim')])
        return element('limUpp' if tag == 'mover' else 'limLow', [term(0, 'e'), term(1, 'lim')])
    if tag == 'mtable':
        rows = []
        for row in children:
            rows.append(element('mr', [element('e', [_math_to_omml(cell)]) for cell in _math_children(row)]))
        return element('m', rows)
    # mrow/math/semantics and unknown presentation wrappers retain their children.
    if not children and node.text():
        return _math_to_omml(Node('mtext', children=[node.text()]))
    return sequence(node)


def _font_path(math=False):
    paths = [Path('C:/Windows/Fonts/times.ttf'), Path('C:/Windows/Fonts/cambria.ttc')] if math else [Path('C:/Windows/Fonts/simsun.ttc'), Path('C:/Windows/Fonts/msyh.ttc')]
    paths += [Path('/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf')]
    return next((path for path in paths if path.exists()), None)


def _math_image(node, size=54):
    """Render presentation MathML fractions, radicals, scripts, fences and rows.

    Formula remains native editable OMML in Word. This local Pillow renderer is
    only used for PDF figures and has no network/CDN dependency.
    """
    from functools import lru_cache

    @lru_cache(maxsize=64)
    def font(px, chinese=False):
        path = _font_path(not chinese)
        return ImageFont.truetype(str(path), max(10, px)) if path else ImageFont.load_default()

    def text_box(text, px):
        text = text or ' '
        # Full-width source operators have the same mathematical meaning, but
        # Times New Roman lacks their glyphs. Normalize only these operators.
        text = text.translate(str.maketrans({'＋': '+', '－': '−', '＝': '=', '（': '(', '）': ')'}))
        f = font(px, bool(re.search('[\u3400-\u9fff]', text)))
        bbox = f.getbbox(text)
        picture = Image.new('RGBA', (max(1, bbox[2] - min(0, bbox[0]) + 6), max(1, px + 10)), (255, 255, 255, 0))
        ImageDraw.Draw(picture).text((3 - min(0, bbox[0]), 1 - bbox[1]), text, fill='black', font=f)
        return picture, px * .8

    def row(boxes, gap=3):
        if not boxes:
            return text_box('', size)
        baseline = max(b[1] for b in boxes)
        under = max(b[0].height - b[1] for b in boxes)
        picture = Image.new('RGBA', (sum(b[0].width for b in boxes) + gap * (len(boxes) - 1), int(baseline + under + 2)), (255, 255, 255, 0))
        x = 0
        for b, base in boxes:
            picture.alpha_composite(b, (x, int(baseline - base)))
            x += b.width + gap
        return picture, baseline

    def layout(n, px):
        children = _math_children(n)
        if n.tag in {'mi', 'mn', 'mo', 'mtext', 'ms'} or not children:
            return text_box(n.text(), px)
        if n.tag == 'mfrac' and len(children) >= 2:
            a, _ = layout(children[0], int(px * .84))
            b, _ = layout(children[1], int(px * .84))
            w = max(a.width, b.width) + 14
            gap = max(5, px // 9)
            out = Image.new('RGBA', (w, a.height + b.height + gap * 2 + 3), (255, 255, 255, 0))
            out.alpha_composite(a, ((w - a.width) // 2, 0))
            y = a.height + gap
            ImageDraw.Draw(out).line((2, y, w - 2, y), fill='black', width=max(2, px // 25))
            out.alpha_composite(b, ((w - b.width) // 2, y + gap))
            return out, y + px * .2
        if n.tag in {'msup', 'msub', 'msubsup'} and len(children) >= 2:
            base, baseline = layout(children[0], px)
            sub = layout(children[1], int(px * .63))[0] if n.tag in {'msub', 'msubsup'} else None
            sup = layout(children[2 if n.tag == 'msubsup' else 1], int(px * .63))[0] if n.tag in {'msup', 'msubsup'} else None
            top = int(px * .4) if sup else 0
            bottom = int(px * .3) if sub else 0
            out = Image.new('RGBA', (base.width + max(i.width for i in [sub, sup] if i is not None), base.height + top + bottom), (255, 255, 255, 0))
            out.alpha_composite(base, (0, top))
            if sup is not None:
                out.alpha_composite(sup, (base.width, 0))
            if sub is not None:
                out.alpha_composite(sub, (base.width, top + int(baseline * .8)))
            return out, baseline + top
        if n.tag in {'msqrt', 'mroot'}:
            body, baseline = row([layout(c, px) for c in (children[:1] if n.tag == 'mroot' else children)])
            left = int(px * .6)
            top = 8
            out = Image.new('RGBA', (body.width + left + 8, body.height + top + 2), (255, 255, 255, 0))
            out.alpha_composite(body, (left + 3, top))
            d = ImageDraw.Draw(out)
            d.line([(2, int(body.height * .55)), (left // 4, int(body.height * .5)), (left // 2, body.height), (left - 2, 4), (out.width - 2, 4)], fill='black', width=max(2, px // 24))
            if n.tag == 'mroot' and len(children) > 1:
                degree = layout(children[1], int(px * .4))[0]
                out.alpha_composite(degree, (0, 0))
            return out, baseline + top
        if n.tag == 'mfenced':
            boxes = [text_box(n.attrs.get('open', '('), px)]
            for i, c in enumerate(children):
                if i:
                    boxes.append(text_box(n.attrs.get('separators', ','), px))
                boxes.append(layout(c, px))
            boxes.append(text_box(n.attrs.get('close', ')'), px))
            return row(boxes)
        if n.tag in {'mover', 'munder', 'munderover'} and len(children) >= 2:
            body, baseline = layout(children[0], px)
            under = layout(children[1], int(px * .65))[0] if n.tag in {'munder', 'munderover'} else None
            over = layout(children[2 if n.tag == 'munderover' else 1], int(px * .65))[0] if n.tag in {'mover', 'munderover'} else None
            w = max(i.width for i in [body, under, over] if i is not None)
            top = over.height + 3 if over is not None else 0
            out = Image.new('RGBA', (w, body.height + top + (under.height + 3 if under is not None else 0)), (255, 255, 255, 0))
            out.alpha_composite(body, ((w - body.width) // 2, top))
            if over is not None:
                out.alpha_composite(over, ((w - over.width) // 2, 0))
            if under is not None:
                out.alpha_composite(under, ((w - under.width) // 2, top + body.height + 3))
            return out, baseline + top
        if n.tag == 'mtable':
            rows = [layout(c, px)[0] for c in children]
            w = max(r.width for r in rows)
            out = Image.new('RGBA', (w, sum(r.height for r in rows) + 10 * (len(rows) - 1)), (255, 255, 255, 0))
            y = 0
            for r in rows:
                out.alpha_composite(r, (0, y))
                y += r.height + 10
            return out, out.height / 2
        return row([layout(c, px) for c in children])

    image, _ = layout(node, size)
    background = Image.new('RGBA', image.size, 'white')
    background.alpha_composite(image)
    output = io.BytesIO()
    background.convert('RGB').save(output, 'PNG')
    output.seek(0)
    return output, image.size


def _export_docx(questions, teacher, output_path, asset_dir, title):
    from .word_export import export_docx
    return export_docx(questions, teacher, output_path, asset_dir, title)


def _export_pdf(questions, teacher, output_path, asset_dir, title):
    from .paper_export import export_pdf
    return export_pdf(questions, teacher, output_path, asset_dir, title)


def export_questions(questions: list[dict], format: str, teacher: bool, output_path: Path,
                     asset_dir: Path, title: str = '数学练习', settings: dict | None = None) -> dict:
    """Export selected questions. Supported formats: html, docx and pdf.

    All continuation pages and referenced local images are included. Raises a
    descriptive error rather than silently dropping an unavailable image.
    """
    output_path, asset_dir = Path(output_path), Path(asset_dir)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    fmt = format.lower().lstrip('.')
    if fmt not in {'html', 'docx', 'pdf'}:
        raise ValueError('不支持的导出格式：' + format)
    if not questions:
        raise ValueError('请先选择需要导出的题目')
    report = {'editable_body_question_ids': [], 'image_body_question_ids': []}
    if fmt in {'docx', 'pdf'}:
        from .print_content import prepare_print_questions
        questions, report = prepare_print_questions(questions, asset_dir, settings)
        from .figure_layout import arrange_figure_rows
        questions = arrange_figure_rows(questions, teacher)
    if fmt == 'html':
        from .course_html import export_course_html
        export_course_html(questions, teacher, output_path, asset_dir, title)
    else:
        {'docx': _export_docx, 'pdf': _export_pdf}[fmt](questions, teacher, output_path, asset_dir, title)
    return report
