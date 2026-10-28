"""One course-package contract shared by the offline maker and local application.

Build/validate deliberately do not import storage, main, or a skill installation.
"""
from __future__ import annotations
if __name__ == '__main__':
    from .course_cli_compat import main as rust_course_main
    raise SystemExit(rust_course_main())
import argparse
import base64
import copy
import hashlib
import html
import io
import json
import math
import re
import tempfile
import zipfile
from pathlib import Path

from PIL import Image
from .exports import Node, TreeParser
from .originals import validate_pdf

FORMAT = 'math-bank-course'
VERSION = 2
IDENTIFIER = re.compile(r'[A-Za-z0-9_.-]+\Z')
ASSET = re.compile(r'assets/([0-9a-f]{64})\.(webp|png|svg)\Z')
ORIGINAL = re.compile(r'originals/([0-9a-f]{64})\.pdf\Z')
BODY_TAGS = set('div p span br hr ul ol li table thead tbody tr td th b strong i em sub sup math mi mn mo mrow mfrac msup msub msqrt mroot msubsup munderover munder mover mtable mtr mtd annotation semantics mtext mfenced menclose mspace mpadded mphantom mmultiscripts mstyle none mprescripts'.split())
BODY_ATTRS = set('class colspan rowspan display mathvariant encoding data-math-role notation columnalign rowalign lspace rspace stretchy fence separator accent accentunder linethickness open close separators mathsize scriptlevel displaystyle columnspacing rowspacing width height depth xmlns'.split())


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':')).encode('utf-8')


def sha(value):
    return hashlib.sha256(value).hexdigest()


def identifier(value):
    if not isinstance(value, str) or not IDENTIFIER.fullmatch(value):
        raise ValueError('ID仅允许字母、数字、点、下划线与连字符：' + str(value))
    return value


def body_html(source):
    tree = TreeParser(source).root
    def emit(node):
        if isinstance(node, str): return html.escape(node)
        if node.tag == 'root': return ''.join(emit(c) for c in node.children)
        if node.tag not in BODY_TAGS: raise ValueError('正文含不支持的元素：' + node.tag)
        attrs = []
        for key, value in node.attrs.items():
            if key == 'style':
                # Author styles cannot run code or load another resource.
                if re.search(r'url|expression|@|[<>\\]', value or '', re.I): raise ValueError('正文样式包含外部或执行内容')
                continue
            if key not in BODY_ATTRS: raise ValueError('正文属性不支持：' + key)
            attrs.append(' ' + key + '="' + html.escape(str(value), quote=True) + '"')
        return '<' + node.tag + ''.join(attrs) + '>' + ''.join(emit(c) for c in node.children) + ('' if node.tag in {'br', 'hr'} else '</' + node.tag + '>')
    return emit(tree)


def asset_kind(raw):
    # Raster metadata may itself contain an SVG icon (for example C2PA).
    # Identify the container before inspecting embedded text.
    if raw.startswith((b'\x89PNG\r\n\x1a\n', b'\xff\xd8', b'GIF87a', b'GIF89a')) or (raw[:4] == b'RIFF' and raw[8:12] == b'WEBP'):
        with Image.open(io.BytesIO(raw)) as picture:
            picture.verify()
            return {'PNG': 'png', 'JPEG': 'jpg', 'WEBP': 'webp', 'GIF': 'gif'}[picture.format]
    if re.match(rb'\s*(?:<\?xml[^>]*>\s*)?(?:<!--.*?-->\s*)*<svg\b', raw, re.S | re.I):
        low = raw.lower()
        if re.search(rb'<\s*(script|foreignobject|iframe|object|embed)\b|\bon[a-z]+\s*=|<!entity|<!doctype', low) or re.search(rb'(?:href|src)\s*=\s*["\']\s*(?!#)[^"\']+', low) or re.search(rb'url\(\s*["\']?(?!#)', low):
            raise ValueError('SVG包含执行内容或外部引用')
        return 'svg'
    with Image.open(io.BytesIO(raw)) as picture:
        picture.verify()
        return {'PNG': 'png', 'JPEG': 'jpg', 'WEBP': 'webp', 'GIF': 'gif'}[picture.format]


def final_asset(raw):
    kind = asset_kind(raw)
    if kind == 'svg': return raw, kind
    with Image.open(io.BytesIO(raw)) as picture:
        if getattr(picture, 'n_frames', 1) != 1:
            raise ValueError('题图须为静态图片，不能无损丢弃动画帧')
        rgba = picture.convert('RGBA')
        profile = picture.info.get('icc_profile', b'')
        candidates = [(raw, kind)] if kind in {'png', 'webp'} else []
        for fmt, suffix, options in [('PNG', 'png', {'optimize': True, 'compress_level': 9}),
                                     ('WEBP', 'webp', {'lossless': True, 'exact': True, 'method': 6})]:
            target = io.BytesIO()
            rgba.save(target, fmt, icc_profile=profile, **options)
            result = target.getvalue()
            with Image.open(io.BytesIO(result)) as encoded:
                if encoded.size != rgba.size or encoded.convert('RGBA').tobytes() != rgba.tobytes() or encoded.info.get('icc_profile', b'') != profile:
                    raise ValueError('无损素材编码像素或ICC校验失败')
            candidates.append((result, suffix))
        return min(candidates, key=lambda candidate: len(candidate[0]))


def _walk_tree(chapters):
    for chapter in chapters:
        for lesson in chapter.get('lessons', []):
            for section in lesson.get('sections', []):
                yield chapter, lesson, section


def build_package(manifest_path, assets_path, output, revision=1, require_figure_complexity=False, require_panel_grid=False):
    from .math_structure import normalize_math_groups
    manifest_path, output = Path(manifest_path).resolve(), Path(output).resolve()
    source = json.loads(manifest_path.read_text(encoding='utf-8-sig'))
    records = json.loads(Path(assets_path).read_text(encoding='utf-8-sig')) if assets_path else []
    approvals = {entry['id']: entry for entry in records}
    assets_base = Path(assets_path).resolve().parent if assets_path else manifest_path.parent
    document = {'format': FORMAT, 'version': VERSION, 'course': {'id': identifier(source['id']), 'title': str(source['title']), 'revision': int(revision)},
                'chapters': [], 'questions': [], 'assets': [], 'originals': []}
    for key in ('catalog', 'classroom'):
        if key in source: document['course'][key] = copy.deepcopy(source[key])
    binaries, receipts, seen, encoded_assets = {}, {}, set(), {}
    for original in source.get('originals', []):
        raw = (manifest_path.parent / original['src']).read_bytes()
        validate_pdf(raw)
        name = 'originals/' + sha(raw) + '.pdf'
        binaries[name] = raw
        document['originals'].append({'id': identifier(original['id']), 'title': str(original['title']),
                                      'file': name, 'lesson_ids': list(original['lesson_ids'])})
    for chapter in source['chapters']:
        ch = {'id': identifier(chapter['id']), 'title': chapter['title'], 'lessons': []}; document['chapters'].append(ch)
        for lesson in chapter['lessons']:
            le = {'id': identifier(lesson['id']), 'title': lesson['title'], 'sections': []}; ch['lessons'].append(le)
            for section in lesson['sections']:
                se = {'id': identifier(section['id']), 'title': section['title'], 'question_ids': []}; le['sections'].append(se)
                for question in section['questions']:
                    qid = identifier(question['id'])
                    if qid in seen: raise ValueError('重复题目ID：' + qid)
                    seen.add(qid); se['question_ids'].append(qid)
                    q = {'id': qid, 'title': str(question.get('label') or question.get('title') or question.get('number') or qid),
                         'number': str(question.get('number', '')), 'pages': []}
                    for key in ('knowledge', 'methods', 'difficulty', 'answer_reviewed', 'question_type'):
                        if key in question: q[key] = question[key]
                    if question.get('answer_html'): q['answer_html'] = normalize_math_groups(body_html(question['answer_html']))
                    for page in question['pages']:
                        part = {'id': identifier(page['id']), 'html': normalize_math_groups(body_html(page['html'])), 'layout': page.get('layout', 'text'),
                                'compact': bool(page.get('compact', False)), 'compact_reason': page.get('compact_reason', ''), 'figures': []}
                        for figure in page.get('figures', []):
                            fid = identifier(figure['id']); aid = identifier(figure.get('asset_id', fid))
                            record = approvals.get(aid)
                            if not record or record.get('userApproval') != 'approved' or record.get('approvedRevision', record.get('mergedRevision')) != record.get('candidateRevision', 1):
                                raise ValueError('当前素材版本未经批准：' + aid)
                            candidate = (assets_base / record['candidate']).resolve()
                            selected = (manifest_path.parent / figure['src']).resolve()
                            raw = candidate.read_bytes()
                            if raw != selected.read_bytes(): raise ValueError('题图不是当前已批准候选：' + aid)
                            digest = sha(raw)
                            if digest not in encoded_assets: encoded_assets[digest] = final_asset(raw)
                            packed, kind = encoded_assets[digest]; filename = 'assets/' + sha(packed) + '.' + kind
                            binaries[filename] = packed
                            receipts[aid] = {'id': aid, 'file': filename, 'approved_revision': record.get('candidateRevision', 1)}
                            item = {'id': fid, 'asset_id': aid, 'src': '/' + filename, 'alt': str(figure.get('alt', '')), 'label': str(figure.get('label', ''))}
                            if 'placement' in figure: item['placement'] = {key: float(figure['placement'][key]) for key in ('x', 'y', 'width')}
                            if 'layout_revision' in figure: item['layout_revision'] = str(figure['layout_revision'])
                            part['figures'].append(item)
                        q['pages'].append(part)
                    if 'print_layout' in question:
                        if not isinstance(question['print_layout'],dict):raise ValueError('打印布局字段无效')
                        q['print_layout'] = copy.deepcopy(question['print_layout'])
                        if 'html' in q['print_layout']:q['print_layout']['html'] = body_html(q['print_layout']['html'])
                    if require_figure_complexity or require_panel_grid:
                        validate_print_layout(q.get('print_layout',{}),q['pages'],require_complexity=require_figure_complexity,require_panel_grid=require_panel_grid)
                    document['questions'].append(q)
    document['assets'] = list(receipts.values())
    validate_document(document, binaries)
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        archive.writestr('manifest.json', canonical(document))
        for name, raw in binaries.items(): archive.writestr(name, raw)
    return {'file': str(output), 'course': document['course'], 'questions': len(document['questions']), 'assets': len(document['assets']), 'originals': len(document['originals']), 'sha256': sha(output.read_bytes())}


def validate_document(document, binaries):
    if set(document) != {'format', 'version', 'course', 'chapters', 'questions', 'assets', 'originals'} or document['format'] != FORMAT or document['version'] != VERSION:
        raise ValueError('数据包格式或版本不支持')
    course = document['course']; identifier(course['id'])
    if set(course)-{'id', 'title', 'revision', 'catalog', 'classroom'} or not {'id','title','revision'} <= set(course) or type(course['revision']) is not int or course['revision'] < 1 or not course['title']:
        raise ValueError('课程名称或版本无效')
    ids, refs = set(), []
    directory_ids = {'chapter':set(),'lesson':set(),'section':set()}
    for ch in document['chapters']:
        identifier(ch['id'])
        if set(ch) != {'id','title','lessons'} or ch['id'] in directory_ids['chapter']:raise ValueError('章目录字段或ID重复')
        directory_ids['chapter'].add(ch['id'])
        for le in ch['lessons']:
            identifier(le['id'])
            if set(le) != {'id','title','sections'} or le['id'] in directory_ids['lesson']:raise ValueError('课时目录字段或ID重复')
            directory_ids['lesson'].add(le['id'])
            for se in le['sections']:
                identifier(se['id']); refs.extend(se['question_ids'])
                if set(se) != {'id','title','question_ids'} or se['id'] in directory_ids['section']:raise ValueError('栏目目录字段或ID重复')
                directory_ids['section'].add(se['id'])
    from .catalog_structure import validate_catalog, validate_classroom
    if 'catalog' in course: validate_catalog(course['catalog'], directory_ids['section'])
    if 'classroom' in course: validate_classroom(course['classroom'])
    original_ids, original_files = set(), set()
    for original in document['originals']:
        identifier(original['id'])
        if set(original) != {'id', 'title', 'file', 'lesson_ids'} or original['id'] in original_ids or not isinstance(original['title'], str) or not original['title'] or not isinstance(original['file'], str) or not ORIGINAL.fullmatch(original['file']):
            raise ValueError('原PDF记录字段或ID无效')
        lessons = original['lesson_ids']
        if not isinstance(lessons, list) or not lessons or any(not isinstance(value, str) for value in lessons) or len(lessons) != len(set(lessons)) or not set(lessons) <= directory_ids['lesson']:
            raise ValueError('原PDF关联课时无效')
        name = original['file']; raw = binaries.get(name)
        if raw is None or sha(raw) != ORIGINAL.fullmatch(name)[1]: raise ValueError('原PDF缺失或SHA256校验失败')
        validate_pdf(raw)
        original_ids.add(original['id']); original_files.add(name)
    questions = document['questions']
    if not questions or len(set(refs)) != len(refs) or set(refs) != {q['id'] for q in questions}: raise ValueError('目录题目不完整或重复')
    used, receipts = set(), {}
    for asset in document['assets']:
        identifier(asset['id'])
        if set(asset) != {'id','file','approved_revision'} or asset['id'] in receipts or type(asset.get('approved_revision')) is not int or asset['approved_revision'] < 1 or not ASSET.fullmatch(asset['file']): raise ValueError('素材批准版本无效')
        receipts[asset['id']] = asset['file']
    page_ids, figure_ids = set(),set()
    for q in questions:
        identifier(q['id'])
        if set(q) - {'id','title','number','pages','knowledge','methods','difficulty','answer_html','answer_reviewed','print_layout','question_type'}:raise ValueError('题目包含非发布字段')
        if 'question_type' in q:
            from .question_types import QUESTION_TYPES
            if q['question_type'] not in QUESTION_TYPES:raise ValueError('题型无效')
        if type(q.get('difficulty',3)) is not int or q.get('difficulty',3) not in range(1,6):raise ValueError('题目难度须为1至5')
        if any(not isinstance(q.get(key,[]),list) or any(not isinstance(value,str) for value in q.get(key,[])) for key in ('knowledge','methods')):raise ValueError('知识点和方法须为文字数组')
        if type(q.get('answer_reviewed',False)) is not bool:raise ValueError('答案审核字段须为布尔值')
        if q['id'] in ids: raise ValueError('重复题目ID')
        ids.add(q['id'])
        if not q.get('pages'): raise ValueError('题目缺少正文页')
        if q.get('answer_html'): body_html(q['answer_html'])
        for page in q['pages']:
            identifier(page['id']); body_html(page['html'])
            if set(page)-{'id','html','layout','compact','compact_reason','figures'} or page['id'] in page_ids:raise ValueError('正文页字段或ID重复')
            page_ids.add(page['id'])
            layout = page.get('layout', 'text'); figures = page.get('figures', [])
            if layout not in {'text', 'right', 'bottom', 'options'}: raise ValueError('页面布局不支持')
            if page.get('compact') and not page.get('compact_reason'): raise ValueError('紧凑页须说明原因')
            if (layout in {'right', 'bottom'} and len(figures) > 1) or (layout == 'options' and len(figures) > 4): raise ValueError('题图布局数量不支持')
            for figure in figures:
                identifier(figure['id']); identifier(figure['asset_id'])
                if set(figure)-{'id','asset_id','src','alt','label','placement','layout_revision'} or figure['id'] in figure_ids:raise ValueError('图形实例字段或ID重复')
                figure_ids.add(figure['id'])
                name = figure['src'].lstrip('/')
                if not ASSET.fullmatch(name) or receipts.get(figure['asset_id']) != name or name not in binaries: raise ValueError('题目缺少已批准素材：' + name)
                used.add(name)
                if 'placement' in figure:
                    p = figure['placement']
                    if set(p) != {'x', 'y', 'width'} or not all(isinstance(n, (float, int)) and math.isfinite(n) for n in p.values()) or not (0 <= p['x'] <= 1500 and 90 <= p['y'] <= 760 and 100 <= p['width'] <= 1450): raise ValueError('题图定位超出舞台')
        if 'print_layout' in q:validate_print_layout(q['print_layout'],q['pages'])
    if used | original_files != set(binaries) or set(receipts.values()) != used: raise ValueError('素材清单含未引用文件或缺少素材')
    for name, raw in binaries.items():
        if name in original_files: continue
        match = ASSET.fullmatch(name)
        if not match or sha(raw) != match[1] or asset_kind(raw) != match[2]: raise ValueError('素材哈希或格式校验失败：' + name)
    # The distribution protocol carries finished content, never maker paths.
    def has_maker_path(value):
        if isinstance(value, dict): return any(has_maker_path(item) for item in value.values())
        if isinstance(value, list): return any(has_maker_path(item) for item in value)
        # Check decoded values: JSON escaping is not a Windows path, and the
        # final letter of http:// must not be mistaken for a drive letter.
        return isinstance(value, str) and bool(re.search(r'(?<![A-Za-z0-9+.-])[A-Za-z]:[\\/]|\\\\[^\\/\s]+[\\/][^\\/\s]+', value))
    if has_maker_path(document): raise ValueError('数据包不得携带本机绝对路径')
    return document


def validate_print_layout(plan, pages,require_complexity=False,require_panel_grid=False):
    """Optional print hints; legacy explicit print bodies remain readable."""
    if not isinstance(plan,dict) or set(plan)-{'html','layout','figures','figure_flow'}:
        raise ValueError('打印布局字段无效')
    if 'html' in plan:
        if not isinstance(plan['html'],str):raise ValueError('打印正文须为HTML文字')
        body_html(plan['html'])
    if not isinstance(plan.get('layout','auto'),str) or plan.get('layout','auto') not in {'auto','text','right','bottom','options'}:
        raise ValueError('打印布局字段无效')
    if not isinstance(plan.get('figure_flow','auto'),str) or plan.get('figure_flow','auto') not in {'auto','row','question-right','options-right'}:
        raise ValueError('打印图文排列方式无效')
    local={figure['id'] for page in pages for figure in page.get('figures',[])}
    specs=plan.get('figures',[{'id':fid} for fid in local])
    if not isinstance(specs,list):raise ValueError('打印题图须为数组')
    if plan.get('figure_flow') in {'question-right','options-right'} and not specs:
        raise ValueError('左右图文排列须包含题图')
    seen=set()
    for spec in specs:
        if not isinstance(spec,dict) or not {'id'}<=set(spec) or set(spec)-{'id','width_mm','role','repeat','complexity','panel_grid'} or not isinstance(spec['id'],str) or spec['id'] not in local:
            raise ValueError('打印题图引用或尺寸无效')
        if not isinstance(spec.get('role','diagram'),str) or spec.get('role','diagram') not in {'diagram','grid','flowchart','composite','option'} or type(spec.get('repeat',False)) is not bool:
            raise ValueError('打印题图用途或重复标记无效')
        if 'width_mm' in spec and (type(spec['width_mm']) not in (int,float) or not math.isfinite(spec['width_mm']) or spec['width_mm']<=0):
            raise ValueError('打印题图引用或尺寸无效')
        if 'complexity' in spec and spec['complexity'] not in ('simple','standard','complex'):
            raise ValueError('题图复杂程度须为simple/standard/complex')
        if require_panel_grid and spec.get('role')=='composite' and 'panel_grid' not in spec:
            raise ValueError('新制作复合图缺少panel_grid行列标记：'+spec['id'])
        if 'panel_grid' in spec:
            grid=spec['panel_grid']
            if (spec.get('role') not in {'composite','flowchart'} or not isinstance(grid,dict) or set(grid)!={'rows','columns'}
                or any(type(grid[key]) is not int or not 1<=grid[key]<=16 for key in ('rows','columns'))):
                raise ValueError('复合图panel_grid须包含1至16的整数rows和columns，且用途为composite或flowchart')
            if spec.get('role')=='flowchart' and grid!={'rows':1,'columns':1}:
                raise ValueError('连续流程整体panel_grid只能为1行1列，不能计数流程节点')
        if spec['id'] in seen and not spec.get('repeat',False):raise ValueError('重复打印题图须明确repeat')
        seen.add(spec['id'])
    if require_complexity:
        missing=(local-{spec['id'] for spec in specs})|{spec['id'] for spec in specs if 'complexity' not in spec}
        if missing:raise ValueError('新制作题图缺少复杂程度标注：'+', '.join(sorted(missing)))


def read_package(source):
    with zipfile.ZipFile(io.BytesIO(source) if isinstance(source, bytes) else source) as archive:
        names = archive.namelist()
        if len(names) != len(set(names)) or 'manifest.json' not in names or any(name != 'manifest.json' and not ASSET.fullmatch(name) and not ORIGINAL.fullmatch(name) for name in names): raise ValueError('数据包包含不允许的文件或路径')
        if sum(entry.file_size for entry in archive.infolist()) > 2 * 1024 ** 3: raise ValueError('数据包解压后超过2GB')
        document = json.loads(archive.read('manifest.json'))
        binaries = {name: archive.read(name) for name in names if name != 'manifest.json'}
    validate_document(document, binaries)
    return document, binaries


def compatibility_pages(pages):
    """Editable print/application body, without the classroom absolute layout."""
    result = []
    for page in pages:
        content = '<div class="qtext">' + page['html'] + '</div>'
        for figure in page.get('figures', []):
            cls = 'figure-group option-figure' if page.get('layout') == 'options' else 'figure-group'
            content += '<div class="' + cls + '"><img src="' + html.escape(figure['src'], quote=True) + '" alt="' + html.escape(figure.get('alt', ''), quote=True) + '">'
            if figure.get('label'): content += '<div class="figure-caption">' + html.escape(figure['label']) + '</div>'
            content += '</div>'
        result.append({'id': page['id'], 'html': content})
    return result


def print_pages(pages):
    """Join classroom continuations for paper, without changing source pages.

    Only leading paragraphs that repeat existing markup (or merely refer back
    to the classroom page) are omitted. Subquestions and new conditions always
    remain; figures with the same asset and caption are printed once, last.
    """
    bodies, seen_paragraphs, figures, seen_figures = [], [], [], set()

    def signature(markup):
        return re.sub(r'\s+', '', markup).rstrip('，。；：:')

    for index, page in enumerate(pages):
        content = page['html']
        leading = re.match(r'\s*<p>(.*?)</p>', content, re.S)
        if leading:
            paragraph = leading[1]
            if index:
                # These are presentation navigation phrases, not conditions.
                paragraph = re.sub(r'^在(?:上一页的条件下|本题给定的条件下)[，：:]?', '', paragraph)
                paragraph = paragraph.replace('在上一页所作的图形中', '在图中').replace('上一页图', '图')
                token = signature(paragraph)
                repeated = not token or token in seen_paragraphs
                content = ('' if repeated else '<p>' + paragraph + '</p>') + content[leading.end():]
            seen_paragraphs.append(signature(paragraph))
        bodies.append(content)
        for figure in page.get('figures', []):
            key = (figure['src'], figure.get('label', ''))
            if key not in seen_figures:
                figures.append((page.get('layout'), figure))
                seen_figures.add(key)
    content = ''.join(bodies)
    option_figures = [figure for layout, figure in figures if layout == 'options']

    def picture(figure):
        result = '<div class="figure-group print-figure"><img src="' + html.escape(figure['src'], quote=True) + '" alt="' + html.escape(figure.get('alt', ''), quote=True) + '">'
        if figure.get('label'):
            result += '<div class="figure-caption">' + html.escape(figure['label']) + '</div>'
        return result + '</div>'

    if option_figures:
        content += '<div class="options graphic-options cols4">' + ''.join(picture(f) for f in option_figures) + '</div>'
    content += ''.join(picture(figure) for layout, figure in figures if layout != 'options')
    return [{'id': pages[0]['id'], 'html': content}]


def export_package_preview(source,output,formats=('html','docx','pdf'),teacher=False):
    """Preview a checked package through exactly the application's exporters."""
    from .question_content import content_from_pages
    from .exports import export_questions
    from .question_types import QUESTION_TYPES
    document,binaries=read_package(source)
    kinds={};paths={}
    for chapter in document['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                for qid in section['question_ids']:
                    kinds[qid]=section['title']
                    paths[qid]=[{'id':node['id'],'title':node['title'],'kind':kind} for node,kind in
                                [(document['course'],'course'),(chapter,'chapter'),(lesson,'lesson'),(section,'section')]]
    by_id={q['id']:q for q in document['questions']}
    questions=[dict(content_from_pages(q),id=q['id'],title=q['title'],number=q.get('number',''),
                    catalog_path=paths[q['id']],question_type=q.get('question_type',kinds[q['id']] if kinds[q['id']] in QUESTION_TYPES else '待判断'),
                    answer_html=q.get('answer_html',''),answer_reviewed=q.get('answer_reviewed',False)) for q in (by_id[qid] for qid in paths)]
    from .catalog_structure import package_navigation
    for chapter, lesson, section in _walk_tree(document['chapters']):
        logical, source = package_navigation(document['course'], chapter, lesson, section)
        for q in questions:
            if q['id'] in section['question_ids']:
                q.update(catalog_path=logical, catalog_source=source, classroom_layout=document['course'].get('classroom'))
    output=Path(output);output.mkdir(parents=True,exist_ok=True)
    reports={};name=re.sub(r'[<>:"/\\|?*\x00-\x1f]','_',document['course']['title']).strip(' .')[:80] or '课程预览'
    with tempfile.TemporaryDirectory(prefix='math-package-preview-') as folder:
        assets=Path(folder)
        for filename,raw in binaries.items():
            if filename.startswith('assets/'):(assets/Path(filename).name).write_bytes(raw)
        for fmt in formats:
            path=output/(name+'.'+fmt)
            reports[fmt]={'file':str(path),**export_questions(questions,fmt,teacher,path,assets,document['course']['title'])}
    return {'questions':len(questions),'exports':reports}


def main():
    parser = argparse.ArgumentParser(description=__doc__); commands = parser.add_subparsers(dest='command', required=True)
    build = commands.add_parser('build'); build.add_argument('--manifest', required=True); build.add_argument('--assets'); build.add_argument('--output', required=True); build.add_argument('--revision', type=int, default=1)
    build.add_argument('--require-figure-complexity',action='store_true')
    build.add_argument('--require-panel-grid',action='store_true')
    check = commands.add_parser('validate'); check.add_argument('package')
    preview=commands.add_parser('preview');preview.add_argument('package');preview.add_argument('--output',required=True)
    preview.add_argument('--formats',nargs='+',choices=('html','docx','pdf'),default=['html','docx','pdf']);preview.add_argument('--teacher',action='store_true')
    imp = commands.add_parser('import'); imp.add_argument('package'); imp.add_argument('--data-dir', required=True); imp.add_argument('--use-incoming', nargs='*', default=[])
    args = parser.parse_args()
    if args.command == 'build': result = build_package(args.manifest, args.assets, args.output, args.revision,args.require_figure_complexity,args.require_panel_grid)
    elif args.command == 'validate':
        doc, binaries = read_package(args.package); result = {'valid': True, 'course': doc['course'], 'questions': len(doc['questions']), 'assets': len(doc['assets']), 'originals': len(doc['originals'])}
    elif args.command=='preview':result=export_package_preview(args.package,args.output,args.formats,args.teacher)
    else:
        import os
        os.environ['MATH_BANK_DATA_DIR'] = str(Path(args.data_dir).resolve())
        from . import package_import
        preview = package_import.preview(Path(args.package).read_bytes())
        result = package_import.apply(preview['preview_id'], args.use_incoming)
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    try: main()
    except (ValueError, KeyError, OSError, zipfile.BadZipFile) as error:
        raise SystemExit(str(error))
