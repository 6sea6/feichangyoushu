"""Content parsing and managed-asset validation; no export layout engine."""
from __future__ import annotations
import base64, html, io, json, mimetypes, re
from dataclasses import dataclass, field
from functools import lru_cache
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlparse
from PIL import Image

CATALOG_PATH = Path(__file__).with_name('print_bodies.json')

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

def serialize_print_node(node):
    """Serialize the shared paper tree without losing MathML attributes."""
    if isinstance(node, str):
        return html.escape(node)
    body = ''.join(serialize_print_node(child) for child in node.children)
    if node.tag == 'root':
        return body
    attrs = ''.join(' ' + key + '="' + html.escape(str(value or ''), quote=True) + '"'
                    for key, value in node.attrs.items())
    return '<' + node.tag + attrs + '>' + body + ('' if node.tag in TreeParser.VOID else '</' + node.tag + '>')


def _classes(node):
    return set(node.attrs.get('class', '').split()) if isinstance(node, Node) else set()


def _walk(node):
    if isinstance(node, Node):
        yield node
        for child in node.children:
            yield from _walk(child)


@lru_cache(maxsize=1)
def catalog():
    return json.loads(CATALOG_PATH.read_text(encoding='utf-8'))['panels']

def panel_grid_from_attrs(attrs):
    try:
        rows=int(attrs.get('data-print-panel-rows',0));columns=int(attrs.get('data-print-panel-columns',0))
        return {'rows':rows,'columns':columns} if 1<=rows<=16 and 1<=columns<=16 else None
    except (TypeError,ValueError):return None
