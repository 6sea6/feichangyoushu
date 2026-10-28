"""Separate print bodies from immutable imported questions.

Only an exact, checked asset hash can select a replacement. Unchecked images
remain images and are reported to the caller; no model or OCR runs on export.
"""
import copy
import hashlib
import html
import json
import re
from functools import lru_cache
from pathlib import Path

from .question_types import question_type

CATALOG_PATH = Path(__file__).with_name('print_bodies.json')


def serialize_print_node(node):
    """Serialize the shared paper tree without losing MathML attributes."""
    from .exports import Node, TreeParser
    if isinstance(node, str):
        return html.escape(node)
    body = ''.join(serialize_print_node(child) for child in node.children)
    if node.tag == 'root':
        return body
    attrs = ''.join(' ' + key + '="' + html.escape(str(value or ''), quote=True) + '"'
                    for key, value in node.attrs.items())
    return '<' + node.tag + attrs + '>' + body + ('' if node.tag in TreeParser.VOID else '</' + node.tag + '>')


def _classes(node):
    from .exports import Node
    return set(node.attrs.get('class', '').split()) if isinstance(node, Node) else set()


def _walk(node):
    from .exports import Node
    if isinstance(node, Node):
        yield node
        for child in node.children:
            yield from _walk(child)


def _inline_option_parts(node):
    """Split only linear wrappers; fractions, powers and other math stay intact."""
    from .exports import Node
    if isinstance(node, str):
        result, start = [], 0
        for match in re.finditer(r'(?<![A-Za-z0-9])(?:[（(]\s*([ABCD])\s*[）)]|([ABCD])[.．、])', node):
            result.append(node[start:match.start()]); result.append(('label', match[1] or match[2], match[0])); start = match.end()
        result.append(node[start:]); return result
    if node.tag not in {'root', 'p', 'span', 'math', 'mrow'}:
        return [node]
    source, parts, index = node.children, [], 0
    while index < len(source):
        if node.tag in {'math', 'mrow'} and index + 2 < len(source):
            trio = source[index:index+3]
            if all(isinstance(part, Node) for part in trio) and trio[0].tag == 'mo' and trio[0].text() in {'(', '（'} and trio[1].tag in {'mi', 'mtext'} and trio[1].text() in 'ABCD' and len(trio[1].text()) == 1 and trio[2].tag == 'mo' and trio[2].text() in {')', '）'}:
                parts.append(('label', trio[1].text(), ''.join(part.text() for part in trio))); index += 3; continue
        parts.extend(_inline_option_parts(source[index])); index += 1
    result, children = [], []
    def flush():
        if children:
            result.extend(children if node.tag == 'root' else [Node(node.tag, dict(node.attrs), list(children))])
            children.clear()
    for part in parts:
        if isinstance(part, tuple):
            flush(); result.append(part)
        else:
            children.append(part)
    flush()
    return result


def _group_inline_options(node):
    """Recognize a complete consecutive A-D run without rebuilding formula text."""
    from .exports import Node
    if isinstance(node, str) or _classes(node) & {'options', 'subitems'}:
        return
    for child in node.children:
        _group_inline_options(child)
    result, index = [], 0
    while index < len(node.children):
        current = node.children[index]
        if not isinstance(current, Node) or current.tag != 'p':
            result.append(current); index += 1; continue
        cursor, parts, matched = index, [], False
        while cursor < len(node.children):
            paragraph = node.children[cursor]
            if isinstance(paragraph, str) and not paragraph.strip():
                cursor += 1; continue
            if not isinstance(paragraph, Node) or paragraph.tag != 'p':
                break
            section = _inline_option_parts(Node('root', children=paragraph.children))
            if not any(isinstance(part, tuple) for part in section):
                break
            parts.extend(section)
            meaningful = [part for part in parts if not (isinstance(part, str) and not part.strip())]
            labels = [part[1] for part in meaningful if isinstance(part, tuple)]
            if not meaningful or not isinstance(meaningful[0], tuple) or labels != list('ABCD')[:len(labels)]:
                break
            cursor += 1
            if labels == list('ABCD'):
                cells, contents = [], []
                for part in meaningful:
                    if isinstance(part, tuple):
                        contents = [Node('span', {'class':'option-label', 'data-math-role':'abbreviation'}, [part[2]])]
                        cells.append(Node('div', {'class':'option'}, contents))
                    else:
                        contents.append(part)
                result.append(Node('div', {'class':'options auto-options'}, cells)); index = cursor; matched = True; break
        if not matched:
            result.append(current); index += 1
    node.children = result


def normalize_print_html(markup, score=None):
    """Shared PDF/Word export-only HTML: semantic options, blanks and figures.

    Figure widths are physical millimetres, never inferred from image pixels.
    This function does not fetch assets or change the saved source body.
    """
    from .exports import Node, TreeParser, _group_options
    root = TreeParser(markup).root

    def clean(node, in_math=False):
        if isinstance(node, str):
            if not in_math and re.search(r'[_＿]{3,}', node):
                parts, start = [], 0
                for match in re.finditer(r'[_＿]{3,}', node):
                    parts.extend([node[start:match.start()], Node('span', {'class':'blank', 'data-blank-width-mm':f'{max(16,len(match[0])*1.85):g}'})])
                    start = match.end()
                return parts + [node[start:]]
            return [node]
        if _classes(node) & {'slide-head', 'slide-title', 'lesson-label', 'page-number', 'continuation-label'}:
            return []
        if not in_math and ('blank' in _classes(node) or node.attrs.get('data-math-role') == 'blank'):
            # One semantic answer site, never underscore glyphs plus a border.
            count = len(re.sub(r'\s', '', node.text()))
            node.attrs.setdefault('data-blank-width-mm', f'{max(16,count*1.85):g}')
            node.children = []
            return [node]
        in_math = in_math or node.tag == 'math'
        node.children = [part for child in node.children for part in clean(child, in_math)]
        if node.tag == 'mtext' and node.text() and not node.text().strip():
            # Ideographic spaces are explicit filling positions inside fractions.
            width = sum(1 if char == '\u3000' else .25 for char in node.text())
            return [Node('mspace', {'width': f'{width:g}em'})]
        if in_math and ('blank' in _classes(node) or node.attrs.get('data-math-role') == 'blank'):
            return [Node('mspace', {'width': node.attrs.get('width', '2em')})]
        if node.tag == 'mi' and node.attrs.get('data-math-role') in {'variable', 'identifier'}:
            node.attrs['mathvariant'] = 'italic'
        if node.tag == 'mo':
            node.children = [part.translate(str.maketrans('＋－＝', '+−=')) if isinstance(part, str) else part for part in node.children]
        if _classes(node) & {'qtext', 'source-page', 'editable-transcription'}:
            return node.children
        return [node]

    root.children = [part for child in root.children for part in clean(child)]
    from .page_references import normalize_page_references
    normalize_page_references(root)
    from .calculation_layout import normalize_numbered_exercises
    normalize_numbered_exercises(root)
    if score is not None:
        # Remove only an explicit whole-question old score, including split spans.
        for paragraph in list(node for node in _walk(root) if node.tag == 'p')[:1]:
            marker = r'(?:本题满分|本小题(?:满分)?)\s*\d+(?:\.\d+)?\s*分'
            match = re.match(r'^\s*(?:[（(]\s*' + marker + r'\s*[）)]|' + marker + r'[，,:：]?)\s*', paragraph.text())
            if match:
                remaining = match.end()
                def cut(node):
                    nonlocal remaining
                    for pos, child in enumerate(node.children):
                        if isinstance(child, str):
                            size = min(remaining, len(child)); node.children[pos] = child[size:]; remaining -= size
                        else:
                            cut(child)
                cut(paragraph)
    _group_inline_options(root)
    _group_options(root)

    # Old classroom HTML separates the option label row from the figures.
    # Bind each label to its figure before either paper exporter lays it out.
    labels = next((node for node in _walk(root) if 'graphic-label-row' in _classes(node)), None)
    figures = [node for node in _walk(root) if 'option-figure' in _classes(node)]
    if labels is not None and figures:
        cells = [node for node in labels.children if isinstance(node, Node)]
        if len(cells) == len(figures):
            for cell, figure in zip(cells, figures):
                caption = next((node for node in figure.children if 'figure-caption' in _classes(node)), None)
                label = next((node for node in _walk(cell) if _classes(node) & {'item-label', 'option-label'}), cell)
                if caption is not None and caption.text().strip().rstrip('.．、') == label.text().strip().rstrip('.．、'):
                    figure.children.remove(caption)
                figure.children.append(Node('div', {'class': 'figure-caption option-description'}, cell.children))
            for parent in _walk(root):
                parent.children = [child for child in parent.children if child not in figures]
            labels.attrs['class'] = 'options graphic-options'
            labels.children = figures
    # Figure options supplied by a print_layout are already grouped.
    loose = [node for node in root.children if 'option-figure' in _classes(node)]
    if loose:
        start = root.children.index(loose[0])
        root.children = [node for node in root.children if node not in loose]
        root.children.insert(start, Node('div', {'class': 'options graphic-options'}, loose))
    for node in _walk(root):
        if 'figure-group' in _classes(node):
            node.attrs.setdefault('data-print-role', 'option' if 'option-figure' in _classes(node) else 'diagram')
    return serialize_print_node(root)


def _join_print_pages(pages):
    """Join continuation trees; deduplicate only exact structural leading text."""
    from .exports import Node, TreeParser
    result, leads, figures, bare_images, contexts = [], set(), set(), set(), set()
    for index, page in enumerate(pages):
        root = TreeParser(page['html']).root
        def shared_context(node):
            if isinstance(node, str):return [node]
            if 'continuation-context' in _classes(node):
                token=serialize_print_node(node)
                if token in contexts:return []
                contexts.add(token)
            old=node.children
            node.children=[part for child in old for part in shared_context(child)]
            # A paragraph containing only a removed context must not leave an
            # extra print line. Empty answer sites remain real child nodes.
            if old!=node.children and node.tag in {'p','div'} and all(isinstance(c,str) and not c.strip() for c in node.children):
                return []
            return [node]
        root.children=[part for child in root.children for part in shared_context(child)]
        page_bare = set()
        def deduplicate_bare(node, in_figure=False):
            in_figure = in_figure or 'figure-group' in _classes(node)
            children = []
            for child in node.children:
                if isinstance(child, Node) and child.tag == 'img' and not in_figure:
                    key = child.attrs.get('src', '')
                    page_bare.add(key)
                    if key in bare_images and child.attrs.get('data-print-repeat') != 'true':
                        continue
                if isinstance(child, Node):
                    deduplicate_bare(child, in_figure)
                children.append(child)
            node.children = children
        deduplicate_bare(root)
        bare_images.update(page_bare)
        prefix=[]
        for child in root.children:
            if isinstance(child,str) and not child.strip():continue
            if not isinstance(child,Node) or child.tag!='p':break
            prefix.append(child)
        repeated_prefix=bool(index)
        for position, first in enumerate(prefix):
            # The final prose block may be a repeated exercise/subquestion,
            # rather than shared context. Keep it, and never consume a
            # numbered task while stripping the common context above it.
            task = re.match(r'^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩])', first.text())
            if task or (len(prefix)>1 and position==len(prefix)-1):
                repeated_prefix=False
            if index:
                first.children = [re.sub(r'^在(?:上一页的条件下|本题给定的条件下)[，：:]?', '', part).replace('在上一页所作的图形中', '在图中').replace('上一页图', '图') if isinstance(part, str) else part for part in first.children]
            token=re.sub(r'\s+','',serialize_print_node(first))
            if repeated_prefix and (not first.text().strip() or token in leads):
                root.children.remove(first)
            else:repeated_prefix=False
        leads.update(re.sub(r'\s+','',serialize_print_node(p)) for p in prefix)
        for parent in _walk(root):
            children = []
            for child in parent.children:
                if 'figure-group' in _classes(child):
                    image = next((node for node in _walk(child) if node.tag == 'img'), None)
                    caption = next((node for node in _walk(child) if 'figure-caption' in _classes(node)), None)
                    key = (image.attrs.get('src') if image else '', caption.text() if caption else '')
                    if key in figures and child.attrs.get('data-print-repeat') != 'true':
                        continue
                    figures.add(key)
                children.append(child)
            parent.children = children
        result.extend(root.children)
    # Whole-question diagrams follow all subquestions. Explicit short-question
    # right layouts and graphic options keep their specified local positions.
    diagrams = []
    def relocate(node, fixed=False):
        fixed = fixed or bool(_classes(node) & {'options', 'print-layout-right'})
        children = []
        for child in node.children:
            if 'figure-group' in _classes(child) and not fixed:
                diagrams.append(child)
            else:
                if isinstance(child, Node):
                    relocate(child, fixed)
                children.append(child)
        node.children = children
    merged = Node('root', children=result)
    relocate(merged)
    result = merged.children + ([Node('div', {'class': 'print-figures'}, diagrams)] if diagrams else [])
    return [{'id': pages[0].get('id', 'print'), 'html': serialize_print_node(Node('root', children=result))}] if pages else []


def _planned_pages(question,asset_dir):
    """Resolve print_layout figure instances against the retained classroom data."""
    from .exports import Node, TreeParser
    plan, layouts = question.get('print_layout') or {}, question.get('course_layout') or []
    if not layouts or question.get('body_edited'):
        return None
    from .course_package import compatibility_pages, validate_print_layout
    if question.get('pages') != compatibility_pages(layouts):
        return None
    validate_print_layout(plan,layouts)
    from .figure_layout import figure_size_from_source
    kind=question_type(question)
    lookup = {figure['id']: figure for page in layouts for figure in page.get('figures', [])}
    option_ids={figure['id'] for page in layouts if page.get('layout')=='options' for figure in page.get('figures',[])}
    pictures,options = [],[]
    seen = set()
    specs=plan.get('figures',[{'id':fid} for fid in lookup])
    for spec in specs:
        source = lookup[spec['id']]
        key = (source['src'], source.get('label', ''))
        if key in seen and not spec.get('repeat'):
            continue
        seen.add(key)
        option=plan.get('layout')=='options' or spec.get('role')=='option' or spec['id'] in option_ids
        role='option' if option else spec.get('role','diagram')
        width,_=figure_size_from_source(source['src'],asset_dir,kind,role,spec.get('complexity'),spec.get('width_mm'),spec.get('panel_grid'))
        attrs = {'class': 'figure-group print-figure' + (' option-figure' if option else ''),
                 'data-print-width-mm': f'{width:g}', 'data-print-role': role,
                 'data-print-repeat': str(spec.get('repeat', False)).lower(), 'data-figure-id': spec['id']}
        if 'complexity' in spec:attrs['data-print-complexity']=spec['complexity']
        if 'panel_grid' in spec:
            attrs.update({'data-print-panel-rows':str(spec['panel_grid']['rows']),'data-print-panel-columns':str(spec['panel_grid']['columns'])})
        children = [Node('img', {'src': source['src'], 'alt': source.get('alt', '')})]
        if source.get('label'):
            children.append(Node('div', {'class': 'figure-caption'}, [source['label']]))
        (options if option else pictures).append(serialize_print_node(Node('div', attrs, children)))
    if 'html' in plan:body=plan['html']
    else:
        body=''.join(page['html'] for page in _join_print_pages([{'id':p['id'],'html':p['html']} for p in layouts]))
    body=normalize_print_html(body,question.get('score'))
    if options:body+='<div class="options graphic-options">'+''.join(options)+'</div>'
    markup = body + ''.join(pictures)
    right=plan.get('layout','auto')=='right' or (plan.get('layout','auto')=='auto' and kind not in {'选择题','填空题'} and len(pictures)==1 and not options)
    if right and pictures:
        from .figure_layout import MIN_TEXT_WIDTH_MM, FIGURE_TEXT_GAP_MM
        if len(pictures)==1:
            group=next(n for n in _walk(TreeParser(pictures[0]).root) if 'figure-group' in _classes(n))
            if float(group.attrs['data-print-width-mm'])>175-MIN_TEXT_WIDTH_MM-FIGURE_TEXT_GAP_MM:right=False
    if right and pictures:
        markup = '<div class="print-layout-right"><div class="print-text">' + body + '</div>' + ''.join(pictures) + '</div>'
    return [{'id': layouts[0]['id'], 'html': markup}]


@lru_cache(maxsize=1)
def catalog():
    return json.loads(CATALOG_PATH.read_text(encoding='utf-8'))['panels']


def _retain_edited_figure_hints(pages,question):
    """Keep image meaning after prose edits; never reuse a stale print body."""
    layouts=question.get('course_layout') or []
    if not layouts:return
    from .exports import TreeParser
    lookup={f['id']:f for p in layouts for f in p.get('figures',[])}
    specs={f['id']:f for f in (question.get('print_layout') or {}).get('figures',[])}
    by_src={}
    for fid,figure in lookup.items():by_src.setdefault(figure['src'],[]).append(fid)
    def walk(node):
        if isinstance(node,str):return
        if 'figure-group' in _classes(node) or node.tag=='img':
            image=next((n for n in _walk(node) if n.tag=='img'),None)
            if image is not None:
                ids=by_src.get(image.attrs.get('src',''),[])
                fid=node.attrs.get('data-figure-id') or (ids[0] if len(ids)==1 else None)
                if fid in lookup:
                    spec=specs.get(fid,{})
                    role=spec.get('role','option' if 'option-figure' in _classes(node) else 'diagram')
                    if 'role' in spec:node.attrs['data-print-role']=role
                    else:node.attrs.setdefault('data-print-role',role)
                    if 'width_mm' in spec:node.attrs.setdefault('data-print-width-mm',str(spec['width_mm']))
                    if 'complexity' in spec:node.attrs['data-print-complexity']=spec['complexity']
                    if 'panel_grid' in spec:
                        node.attrs.update({'data-print-panel-rows':str(spec['panel_grid']['rows']),'data-print-panel-columns':str(spec['panel_grid']['columns'])})
        for child in node.children:walk(child)
    for page in pages:
        tree=TreeParser(page['html']).root;walk(tree);page['html']=serialize_print_node(tree)


def _automatic_solution_layout(pages,question,asset_dir,number):
    from .figure_layout import layout_solution_text_priority
    layout_solution_text_priority(pages,question,asset_dir,number)


def _normalize_side_figure_panels(pages):
    """Give explicit multi-image side layouts one shared, wrapping panel."""
    from .exports import Node, TreeParser
    from .answer_space import side_panel_width_mm
    for page in pages:
        tree=TreeParser(page['html']).root
        for node in list(_walk(tree)):
            if not _classes(node) & {'print-layout-right','print-layout-side'}:continue
            figures=[child for child in node.children if 'figure-group' in _classes(child)]
            if len(figures)<2:continue
            width=side_panel_width_mm([float(f.attrs.get('data-print-width-mm',38)) for f in figures])
            panel=Node('div',{'class':'print-figures side-figure-panel','data-print-width-mm':str(width)},figures)
            first=node.children.index(figures[0])
            node.children=[c for c in node.children if c not in figures]
            node.children.insert(first,panel)
        page['html']=serialize_print_node(tree)


def prepare_print_questions(questions, asset_dir, settings=None):
    from .exports import TreeParser, Node

    def classes(node):
        return set(node.attrs.get('class', '').split()) if isinstance(node, Node) else set()

    def serialize(node):
        if isinstance(node, str):
            return html.escape(node)
        body = ''.join(serialize(child) for child in node.children)
        if node.tag == 'root':
            return body
        attrs = ''.join(' ' + key + ('="' + html.escape(str(value), quote=True) + '"' if value is not None else '') for key, value in node.attrs.items())
        return '<' + node.tag + attrs + '>' + body + ('' if node.tag in TreeParser.VOID else '</' + node.tag + '>')

    settings = settings or {}
    prepared = [copy.deepcopy(question) for question in questions]
    converted, remaining = [], []
    for index, q in enumerate(prepared):
        replaced = False
        source_pages = q.get('pages') or [{'id': str(q.get('id', index)), 'html': q.get('stem_html', '')}]
        planned = _planned_pages(q,asset_dir)
        if planned:
            source_pages = planned
        elif q.get('course_layout'):
            from .course_package import compatibility_pages
            # A locally edited body wins over the retained classroom original.
            if source_pages == compatibility_pages(q['course_layout']):
                source_pages = []
                for source in q['course_layout']:
                    part = copy.deepcopy(source)
                    part['html'] = compatibility_pages([source])[0]['html']
                    source_pages.append(part)
        pages = []
        for page in source_pages:
            markup = page.get('html', '') if isinstance(page, dict) else str(page)
            tree = TreeParser(markup).root

            def replace(node):
                nonlocal replaced
                if isinstance(node, str):
                    return [node]
                match = re.fullmatch(r'/assets/([a-f0-9]{64})\.svg', node.attrs.get('src', '')) if node.tag == 'img' and 'source-panel' in classes(node) else None
                if match and match[1] in catalog():
                    path = Path(asset_dir) / (match[1] + '.svg')
                    if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != match[1]:
                        raise ValueError('打印正文对应的原素材校验失败：' + path.name)
                    replaced = True
                    return TreeParser(catalog()[match[1]]['html']).root.children
                children = []
                for child in node.children:
                    if 'unresolved-source-graphic' in classes(child):
                        while children and isinstance(children[-1], str) and not children[-1].strip():
                            children.pop()
                        if children and 'editable-transcription' in classes(children[-1]):
                            children.pop()
                    children.extend(replace(child))
                node.children = children
                return [node]

            replace(tree)
            body = normalize_print_html(serialize(tree), q.get('score'))
            pages.append(dict(page, html=body) if isinstance(page, dict) else {'html': body})
        if q.get('body_edited'):_retain_edited_figure_hints(pages,q)
        pages = _join_print_pages(pages)
        if pages and not q.get('body_edited'):
            from .transcription import strip_question_label
            number=q.get('number')
            if number is None:
                match=re.search(r'(?:^q|-q)(\d+)$',str(q.get('source_question_id','')))
                number=match[1] if match else None
            pages[0]['html']=strip_question_label(pages[0]['html'],number)
        if question_type(q) in ('选择题','填空题'):
            # A right-layout table would bind the whole short question to its
            # image. Keep the figure after the text and allow page boundaries.
            def release_right(node):
                if isinstance(node,str):return
                children=[]
                for child in node.children:
                    release_right(child)
                    if isinstance(child,Node) and 'print-layout-right' in classes(child):
                        children.extend(child.children)
                    else:children.append(child)
                node.children=children
            for page in pages:
                tree=TreeParser(page['html']).root
                release_right(tree)
                page['html']=serialize(tree)
        from .figure_layout import size_figures
        size_figures(pages, question_type(q), index+1,asset_dir)
        from .figure_layout import layout_question_figures
        layout_question_figures(pages,q,asset_dir,index+1)
        _automatic_solution_layout(pages,q,asset_dir,index+1)
        _normalize_side_figure_panels(pages)
        q['pages'] = pages
        q['stem_html'] = ''.join(p['html'] for p in pages)
        if replaced:
            converted.append(q.get('id', index + 1))
        def has_source_panel(node):
            return isinstance(node, Node) and ((node.tag == 'img' and 'source-panel' in classes(node)) or any(has_source_panel(child) for child in node.children))
        if any(has_source_panel(TreeParser(p['html']).root) for p in pages):
            remaining.append(q.get('id', index + 1))
        if question_type(q) in ('选择题', '填空题'):
            q['answer_space'] = 0
        elif settings.get('space_mode') == 'auto' or 'answer_space' not in q:
            # Default applies once to the whole question, including continuation
            # pages. Auto mode derives space from the final printable content;
            # manual/direct per-question values (including zero) still win.
            from .figure_layout import automatic_answer_lines
            automatic = settings.get('space_mode') == 'auto' or 'answer_space' not in settings
            target = settings.get('answer_space', 3)
            q['answer_space'] = automatic_answer_lines(pages,asset_dir,target) if automatic else target
        from .calculation_layout import configure_calculations
        if configure_calculations(pages, q.get('answer_space', 0)):
            # Working space belongs to independent calculations, once per cell.
            q['answer_space'] = 0
        q['stem_html'] = ''.join(p['html'] for p in pages)
    return prepared, {'editable_body_question_ids': converted, 'image_body_question_ids': remaining,
                      'space_mode': settings.get('space_mode', 'auto')}
