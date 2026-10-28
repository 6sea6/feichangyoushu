"""Offline classroom export using the reviewed, original classroom template.

The template is a static extraction; provenance lives beside it. Runtime never
loads skill files, original courseware, external services, or local source PDFs.
"""
from __future__ import annotations

import base64
import hashlib
import html
import io
import json
import re
import uuid
from pathlib import Path

from PIL import Image

TEMPLATE = Path(__file__).with_name('course_template')


def _json(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c')


def export_course_html(questions, teacher, output_path, asset_dir, title):
    from .exports import TreeParser, _safe_html, _question_pages, _html_source_pages, _image_bytes, _group_options
    from .catalog_structure import navigation_path, navigation_source, FIGURE_DEFAULTS
    from .course_catalog import plan_columns, label as question_label
    from .runtime_revision import LOADED_SOURCE_REVISION

    output_path, asset_dir = Path(output_path), Path(asset_dir)
    pages, markup, assets, encoded, instances = {}, {}, {}, {}, {}
    used = set()

    def unique(value):
        value = re.sub(r'[^a-zA-Z0-9_.-]', '-', str(value))
        result, index = value or 'page', 1
        while result in used:
            index += 1
            result = value + '-' + str(index)
        used.add(result)
        return result

    def esc(value):
        return html.escape(str(value), quote=True)

    def image(src, canonical=None):
        raw, mime = _image_bytes(src, asset_dir)
        key = 'a' + hashlib.sha256(raw).hexdigest()[:24]
        if key not in assets:
            assets[key] = {'mime': mime, 'canonical': canonical or key}
            encoded[key] = base64.b64encode(raw).decode('ascii')
        return key, raw, mime

    def pack_images(content):
        # Sanitized image tags contain only embedded, validated local bytes.
        def replace(match):
            tag = match.group(0)
            src = re.search(r'\bsrc="([^"]+)"', tag)
            if not src:
                return tag
            key, _, _ = image(html.unescape(src[1]))
            return tag[:src.start()] + 'data-pack-asset="' + key + '"' + tag[src.end():]
        return re.sub(r'<img\b[^>]*>', replace, content)

    def add(pid, kind, parent, content, counter=''):
        pages[pid] = {'kind': kind, 'parent': parent, 'counter': counter, 'prev': None, 'next': None}
        markup[pid] = content

    def chain(ids):
        for i, pid in enumerate(ids):
            pages[pid].update(prev=ids[i-1] if i else None, next=ids[i+1] if i+1 < len(ids) else None)

    def back(parent):
        return '<button class="jump back-link" data-jump="' + esc(parent) + '">返回上级</button>' if parent else ''

    # Ordered catalog tree follows only the selected questions' original paths.
    paths = [navigation_path(q) for q in questions]
    common_root = paths[0][0] if paths and paths[0] and all(p and (p[0]['id'],p[0]['kind']) == (paths[0][0]['id'],paths[0][0]['kind']) for p in paths) else None
    root = {'id': 'root', 'title': common_root['title'] if common_root else title, 'children': {}, 'questions': []}
    question_labels = {}; local_counts = {}
    for q, path in zip(questions, paths):
        node = root
        if common_root: path = path[1:]
        for entry in path:
            cid = str(entry.get('id', ''))
            if not cid:
                continue
            node = node['children'].setdefault(cid, {'id': cid, 'title': entry.get('title') or cid, 'kind': entry.get('kind'), 'context':node['title'], 'children': {}, 'questions': []})
        scope = (id(node), navigation_source(q)['id'])
        local_counts[scope] = local_counts.get(scope, 0) + 1
        question_labels[id(q)] = question_label(q, local_counts[scope])
        node['questions'].append(q)
    question_order = []

    def figure(f, index, count, layout, classroom=None, role=None):
        settings = {**FIGURE_DEFAULTS, **(classroom or {})}
        # The former shared 400px target follows the user's new 360px default;
        # read old package metadata without rewriting stored question bodies.
        if settings['figure_height'] == 400:
            settings['figure_height'] = FIGURE_DEFAULTS['figure_height']
        fid = unique(f.get('id') or 'figure')
        asset_id = f.get('asset_id') or fid
        key, raw, mime = image(f['src'], fid)
        instances[fid] = key
        try:
            if mime == 'image/svg+xml':
                svg = raw[:2048].decode('utf-8', 'replace')
                vb = re.search(r'viewBox=["\']([^"\']+)', svg)
                w, h = (list(map(float, vb[1].split()))[2:] if vb else [500, 350])
            else:
                with Image.open(io.BytesIO(raw)) as im:
                    w, h = im.size
        except Exception:
            w, h = 500, 350
        caption = 60 if f.get('label') else 0
        if layout == 'right':
            width = min(490, (460-caption)*w/h); x = 965+(535-width)/2; y = 300
        elif layout == 'options':
            width = min(300, (1428-(count-1)*35)/count)
            x = 86+index*(width+35)+(1428-(count*width+(count-1)*35))/2; y = 285
        elif count > 1:
            # Independent diagrams on a semantic text page share equal slots;
            # formerly every diagram used the same centre and covered its peers.
            columns=min(4,count);slot=(1428-(columns-1)*35)/columns
            width=min(slot,max(100,settings['figure_height']*w/h+20 if count<=4 else (260-caption)*w/h))
            x=86+(index%columns)*(slot+35)+(slot-width)/2
            y=(settings['figure_top'] if count<=4 else 420)+(index//columns)*300
        else:
            # One diagram (including a composite asset) starts at a shared
            # lower-right anchor. The runtime moves it down only on collision.
            width = min(settings['figure_max_width'], settings['figure_height']*w/h+20)
            x = min(settings['figure_right']-width, settings['figure_center_x']-width/2); y = settings['figure_top']
        placement = f.get('placement') or {}
        automatic = layout not in ('right', 'options') and count <= 4 and not placement
        x, y, width = [float(placement.get(k, v)) for k, v in [('x', x), ('y', y), ('width', width)]]
        if not (0 <= x <= 1500 and 90 <= y <= 760 and 100 <= width <= 1450):
            raise ValueError('题图位置超出课堂画布：' + fid)
        cls = 'figure-group option-figure' if layout == 'options' else 'figure-group'
        revision = f.get('layout_revision') or ('lower-right-'+hashlib.sha256(_json(dict(settings,fit_policy='controls-v3',role=role,count=count,index=index)).encode()).hexdigest()[:12] if automatic else '')
        rev = ' data-layout-revision="' + esc(revision) + '"' if revision else ''
        auto = (f' data-auto-position="lower-right" data-auto-top="{settings["figure_top"]}" data-text-gap="{settings["figure_text_gap"]}"'
                + f' data-auto-width="{width:.2f}" data-auto-left="{x:.2f}" data-auto-center="{settings["figure_center_x"] if count==1 else x+width/2}" data-auto-right="{settings["figure_right"] if count==1 else 86+(index%columns)*(slot+35)+slot}"'
                + f' data-auto-min-scale="{.85 if role=="composite" or count>1 else 1}"') if automatic else ''
        return (f'<div class="{cls}" data-figure-id="{fid}" data-asset-id="{esc(asset_id)}" data-original="1"{rev}{auto} style="left:{x:.2f}px;top:{y:.2f}px;width:{width:.2f}px">'
                + f'<img alt="{esc(f.get("alt", "题图"))}" width="{round(w)}" height="{round(h)}" data-pack-asset="{key}">'
                + (f'<div class="figure-caption">{esc(f["label"])}</div>' if f.get('label') else '')
                + '<div class="fig-tools"><button data-act="copy">复制</button><button data-act="reset">复位</button><button data-act="delete">删除</button></div></div>')

    number = 0

    def render_question(q, parent):
        nonlocal number
        number += 1
        label = question_labels[id(q)]
        if label.isdecimal():
            label = f'第 {label} 题'
        layouts = None if q.get('body_edited') else q.get('course_layout')
        originals = None if layouts else _html_source_pages(q)
        parts = layouts or (originals if originals else _question_pages(q))
        ids = []
        for pi, part in enumerate(parts):
            if layouts:
                pid = unique(part.get('id') or f'{q.get("id",number)}-p{pi+1}')
                layout = part.get('layout', 'text')
                content = _safe_html(TreeParser(part.get('html', '')).root, asset_dir)
                content = '<div class="qtext">' + pack_images(content) + '</div>'
                figs = part.get('figures') or []
                roles={spec['id']:spec.get('role') for spec in (q.get('print_layout') or {}).get('figures',[])}
                content += ''.join(figure(f, fi, len(figs), layout, q.get('classroom_layout'),roles.get(f['id'])) for fi, f in enumerate(figs))
                cls = 'question ' + layout + (' compact' if part.get('compact') else '')
            elif originals:
                raw_id, tree, classes = part
                pid = unique(raw_id)
                content = pack_images(_safe_html(tree, asset_dir, allow_layout=True))
                cls = 'question ' + ' '.join(str(c).replace('layout-', '') for c in (classes or []) if c != 'source-layout')
                # Source styles supply geometry; attach original runtime tools.
                from bs4 import BeautifulSoup
                soup = BeautifulSoup(content, 'html.parser')
                for fi, g in enumerate(soup.select('.figure-group')):
                    fid = unique(f'{q.get("id",number)}-{pid}-fig{fi+1}')
                    im = g.find('img')
                    if not im:
                        continue
                    g['data-figure-id'], g['data-original'] = fid, '1'
                    instances[fid] = im.get('data-pack-asset')
                    if not g.select_one('.fig-tools'):
                        g.append(BeautifulSoup('<div class="fig-tools"><button data-act="copy">复制</button><button data-act="reset">复位</button><button data-act="delete">删除</button></div>', 'html.parser'))
                content = str(soup)
            else:
                raw_id, source = part
                pid, cls = unique(raw_id), 'question text'
                # Editable legacy bodies can still contain the old shell. Do
                # not nest its absolute text blocks or unbound figure tools.
                from bs4 import BeautifulSoup
                soup = BeautifulSoup(_safe_html(_group_options(TreeParser(source).root), asset_dir), 'html.parser')
                for old in soup.select('.slide-head,.source-note,.back-link,.fig-tools'): old.decompose()
                for old in soup.select('.qtext'): old.unwrap()
                extracted = []
                for group in soup.select('.figure-group'):
                    if group.select_one('.source-panel') or group.find_parent(class_='source-panel'):
                        group.unwrap();continue
                    images = group.select('img[src]')
                    caption = group.select_one('.figure-caption,figcaption')
                    for im in images:
                        extracted.append({'id':f'{q.get("id",number)}-{pid}-fig{len(extracted)+1}',
                                          'src':im['src'], 'alt':im.get('alt','题图'),
                                          'label':caption.get_text(' ',strip=True) if caption else ''})
                    if images:group.decompose()
                    else:group.unwrap()
                content = '<div class="qtext">' + pack_images(str(soup)) + '</div>'
                content += ''.join(figure(f,fi,len(extracted),'text',q.get('classroom_layout')) for fi,f in enumerate(extracted))
            continuation = f' · 本题 {pi+1}/{len(parts)}' if len(parts)>1 else ''
            lesson = next((n['title'] for n in navigation_path(q) if n['kind']=='lesson'), '')
            heading = f'<div class="slide-head"><div class="slide-title">{esc(label + continuation)}</div>'
            if lesson:heading += f'<div class="lesson-label">{esc(lesson)}</div>'
            heading += '</div>'
            if originals:
                # Source body geometry is inherited; use the shared heading and
                # the reference's short lesson label, without source filenames.
                from bs4 import BeautifulSoup
                soup = BeautifulSoup(content, 'html.parser')
                for node in soup.select('.slide-head,.source-note,.back-link'):
                    node.decompose()
                content = str(soup)
            group = q.get('source_group') or 'lesson-practice'
            body = f'<section class="slide {esc(cls)}" id="{pid}" data-group-id="{esc(group)}">' + heading + content + back(parent) + '</section>'
            add(pid, 'question', parent, body, f'{number} / {len(questions)}' + (f' · 本题 {pi+1}/{len(parts)}' if len(parts)>1 else ''))
            ids.append(pid); question_order.append(pid)
        if teacher and q.get('answer_reviewed') is True and q.get('answer_html'):
            pid = unique(str(q.get('id', number))+'-answer')
            answer = pack_images(_safe_html(TreeParser(q['answer_html']).root, asset_dir))
            add(pid, 'question', parent, f'<section class="slide question" id="{pid}"><div class="slide-head"><div class="slide-title">{esc(label)} · 参考答案</div></div><div class="qtext">{answer}</div>{back(parent)}</section>', f'{number} / {len(questions)} · 参考答案')
            question_order.append(pid)
        return ids[0]

    def directory_head(node, columns):
        eyebrow = f'<div class="eyebrow">{esc(node.get("context", ""))}</div>' if columns and node.get('context') else ''
        subtitle = '<div class="subtitle">点击题号进入题目</div>' if columns else ''
        return f'<div class="dir-head">{eyebrow}<h1>{esc(node["title"])}</h1>{subtitle}</div>'

    def catalog(node, parent=None, tabs=None, first_id=None, split_sources=True):
        if node.get('kind') == 'lesson' and split_sources:
            def collect(n):
                return n['questions']+[q for child in n['children'].values() for q in collect(child)]
            sources = {navigation_source(q)['id']:navigation_source(q) for q in collect(node)}
            targets = {sid:unique(node['id']+'-source-'+sid) for sid in sources}
            def filtered(n, sid):
                result = {**n, 'questions':[q for q in n['questions'] if navigation_source(q)['id']==sid], 'children':{}}
                for key, child in n['children'].items():
                    branch=filtered(child,sid)
                    if branch['questions'] or branch['children']:result['children'][key]=branch
                return result
            for sid in sources:
                bar='<div class="source-tabs" aria-label="资料来源">资料来源：'+''.join(
                    f'<button class="jump'+(' active-source' if other==sid else '')+f'" data-jump="{esc(targets[other])}">{esc(source["title"])}</button>' for other,source in sources.items())+'</div>'
                catalog(filtered(node,sid), parent, bar if len(sources)>1 else None, targets[sid], False)
            if targets:return next(iter(targets.values()))
        children = list(node['children'].values())
        # Original lesson directories use section columns and compact question
        # buttons. Upper course/chapter navigation retains the original cards.
        terminal = node.get('kind') in ('lesson','topic','section') or not children or all(child.get('kind') == 'section' for child in children)
        if terminal:
            batches, column_height = plan_columns(node, bool(tabs), question_labels)
            ids = [unique(node['id']+'-catalog-'+str(i+1)) for i in range(len(batches))]
            if first_id:ids[0]=first_id
            for page_index, pid in enumerate(ids):
                batch = batches[page_index]
                content = f'<section class="slide directory" id="{pid}">'+directory_head(node,True)+(tabs or '')+f'<div class="column-grid" style="--column-count:{max(1,len(batch))};--catalog-column-height:{column_height:.2f}px">'
                for column in batch:
                    content += '<section class="column"><h2>'+esc(column['title'])+'</h2>'
                    for block in column['blocks']:
                        if block['title']:content += '<h3 class="catalog-subheading">'+esc(block['title'])+'</h3>'
                        content += '<div class="links">'
                        for q in block['questions']:
                            target = render_question(q, pid)
                            content += f'<button class="jump" data-jump="{target}">{esc(question_labels[id(q)])}</button>'
                        content += '</div>'
                    content += '</section>'
                content += '</div>'+back(parent)
                if len(ids)>1:
                    content += '<div class="page-links">'+(f'<button class="jump" data-jump="{ids[page_index-1]}">上一页</button>' if page_index else '')+(f'<button class="jump" data-jump="{ids[page_index+1]}">下一页</button>' if page_index+1<len(ids) else '')+'</div>'
                add(pid, 'lesson', parent, content+'</section>')
            chain(ids)
            return ids[0]
        items = list(node['children'].values()) + node['questions']
        ids = [unique(node['id']+'-catalog-'+str(i+1)) for i in range(max(1,(len(items)+14)//15))]
        if first_id:ids[0]=first_id
        cards = []
        for index, child in enumerate(items):
            target = catalog(child, ids[index//15]) if 'children' in child else render_question(child, ids[index//15])
            label = child.get('title') if 'children' in child else question_labels[id(child)]
            cards.append((target, label))
        for page_index, pid in enumerate(ids):
            content = f'<section class="slide directory card-directory" id="{pid}">'+directory_head(node,False)+'<div class="card-grid">'
            if tabs:content=content.replace('<div class="card-grid">',tabs+'<div class="card-grid">')
            for ordinal, (target, label) in enumerate(cards[page_index*15:(page_index+1)*15], page_index*15+1):
                content += f'<button class="card" data-jump="{target}"><div class="card-no">{ordinal:02}</div><div class="card-title">{esc(label)}</div></button>'
            content += '</div>' + back(parent)
            if len(ids)>1:
                content += '<div class="page-links">' + (f'<button class="jump" data-jump="{ids[page_index-1]}">上一页</button>' if page_index else '') + (f'<button class="jump" data-jump="{ids[page_index+1]}">下一页</button>' if page_index+1<len(ids) else '') + '</div>'
            content += '</section>'
            add(pid, 'directory', parent, content)
        chain(ids)
        return ids[0]

    root_id = catalog(root)
    chain(question_order)
    # Each export starts with independent classroom notes. Saved HTML carries
    # this UUID and therefore restores its own notes when reopened.
    course_id = 'math-bank-' + uuid.uuid4().hex
    data = {'version': 1, 'id': course_id, 'title': title, 'root': root_id, 'pages': pages, 'filename': output_path.name, 'generator_revision':LOADED_SOURCE_REVISION, 'counts': {'questions':len(questions),'pages':len(question_order),'figures':len(instances)}}
    pack = {'version': 1, 'maxMountedPages':3, 'instances':instances, 'assets':assets}
    records = ''.join(f'<script type="application/json" id="packed-page-{esc(pid)}">{_json(content)}</script>' for pid, content in markup.items())
    asset_records = ''.join(f'<script type="application/octet-stream" id="packed-asset-{key}">{value}</script>' for key, value in encoded.items())
    document = ('<!DOCTYPE html><html data-courseware-version="1" data-device="classroom-touch" lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no"><title>'+esc(title)+'</title>'
        +(TEMPLATE/'style.html').read_text(encoding='utf-8')
        +f'<script type="application/json" id="course-data">{_json(data)}</script><script type="application/json" id="portable-state">{{"ink":{{}},"figures":{{}}}}</script><script type="application/json" id="pack-data">{_json(pack)}</script></head><body><div id="viewport"><main id="deck">'
        +markup[root_id].replace('class="slide ', 'class="slide active ',1)+(TEMPLATE/'shell.html').read_text(encoding='utf-8')+'</main></div>'+(TEMPLATE/'arrows.html').read_text(encoding='utf-8')
        +'<div id="packed-pages" hidden>'+records+'</div><script id="course-runtime">'+(TEMPLATE/'runtime.js').read_text(encoding='utf-8')+'</script><div id="packed-assets" hidden>'+asset_records+'</div></body></html>')
    output_path.parent.mkdir(parents=True,exist_ok=True)
    output_path.write_text(document,encoding='utf-8')
