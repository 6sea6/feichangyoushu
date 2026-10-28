"""Offline A4 paper export through a locally installed Edge or Chrome.

Chromium prints semantic HTML and native MathML directly. There is no network,
formula screenshotting, browser download, or alternate PDF layout engine.
"""
from __future__ import annotations

import base64
import html
import os
from pathlib import Path
import shutil
import tempfile

from .exports import Node, TreeParser, _image_bytes, _label, _metadata, _question_pages


PAPER_CSS = r'''
@page { size:A4; margin:16.5mm 17.5mm 15.5mm; }
* { box-sizing:border-box; }
html { font-family:"Times New Roman","SimSun",serif; font-size:10.5pt; line-height:1.2; }
body { margin:0; color:#000; width:175mm; }
h1 { font-family:"SimSun",serif; text-align:center; font-size:16pt; font-weight:bold; margin:0 0 5mm; }
.student { margin:0 0 5mm; }
.question { margin:0 0 3mm; break-inside:auto; }
.question.short-question { break-inside:avoid; }
.figure-batch { break-inside:auto; }
.question.flow-short { break-inside:auto; }
.question-heading { font-weight:normal; margin:0 0 2mm; break-after:avoid; }
.question-body > :first-child { break-before:avoid; }
p { margin:0 0 2mm; orphans:2; widows:2; text-wrap:pretty; line-break:strict; }
.question-body p:has(+ .options),.question-body p:has(+ .print-figures),.question-body p:has(+ .question-tail) { break-after:avoid; }
.flow-short .question-body p { break-after:auto; orphans:1; widows:1; }
.flow-short table { break-inside:auto; }
math { font-family:"Cambria Math",math; font-size:10.5pt; }
math[display="block"] { margin:2mm 0; }
mi[data-math-role="variable"],mi[data-math-role="identifier"] { font-style:italic; }
i,[data-math-role="identifier"],[data-math-role="variable"] { font-family:"Times New Roman",serif; font-style:italic; }
[data-math-role="number"],[data-math-role="unit"],[data-math-role="abbreviation"] { font-family:"Times New Roman","SimSun",serif; font-style:normal; }
math mi[data-math-role="identifier"],math mi[data-math-role="variable"] { font-family:"Times New Roman",serif; font-style:italic; }
math mn,math [data-math-role="number"],math [data-math-role="unit"],math [data-math-role="abbreviation"] { font-family:"Times New Roman",serif; font-style:normal; }
sup,sub { font-size:70%; line-height:0; position:relative; }
.blank { display:inline-block; min-width:16mm; height:1em; border-bottom:.4pt solid #000; }
table { border-collapse:collapse; max-width:100%; margin:2mm 0; break-inside:avoid; }
td,th { border:.5pt solid #555; padding:1.5mm 2mm; text-align:center; font-weight:normal; }
.options { display:grid; grid-template-columns:repeat(var(--columns,1),minmax(0,1fr)); gap:2mm 3mm; margin:2mm 0 3mm; break-inside:avoid; }
.options > * { min-width:0; margin:0; }
.options .math-item { display:flex; gap:1mm; align-items:baseline; }
.item-label,.option-label { white-space:nowrap; margin-right:1mm; }
.item-body { min-width:0; }
.subitems { display:grid; gap:2mm 3mm; margin:2mm 0; }
.subitems.cols1 { grid-template-columns:1fr; }
.subitems.cols2 { grid-template-columns:repeat(2,minmax(0,1fr)); }
.subitems.cols3 { grid-template-columns:repeat(3,minmax(0,1fr)); }
.subitems.cols4 { grid-template-columns:repeat(4,minmax(0,1fr)); }
.subitems > .math-item { break-inside:avoid; display:flex; align-items:baseline; }
.subitems.calculation-items > .math-item { display:block; min-width:0; }
.calculation-prompt { margin:0; }
.calculation-space { height:var(--calculation-height); }
.teacher .calculation-space { display:none; }
.subquestion-label { font-style:normal; white-space:nowrap; }
.figure-group { display:block; width:max-content; max-width:100%; text-align:center; margin:2mm auto 3mm; break-inside:avoid; }
img { width:38mm; max-width:100%; height:auto; }
.figure-group img { display:block; width:40mm; height:auto; max-width:100%; max-height:235mm; object-fit:contain; }
.figure-caption { text-align:center; margin-top:1mm; }
.print-figures { display:flex; flex-wrap:wrap; justify-content:center; align-items:stretch; gap:3mm 4mm; break-inside:avoid; }
.print-figures:has(> .figure-group:only-child) { justify-content:flex-end; }
.question:not(.flow-short) .print-figures { justify-content:flex-end; }
.print-figures > .figure-group { flex:none; margin:2mm 0 3mm; display:flex; flex-direction:column; align-items:center; }
.print-figures > .figure-group > .figure-caption { margin-top:auto; padding-top:1mm; }
.graphic-options { align-items:stretch; }
.graphic-options > .figure-group { width:100%; margin:0; display:flex; flex-direction:column; align-items:center; }
.graphic-options img { margin:0 auto; }
.graphic-options .figure-caption { margin-top:auto; padding-top:1mm; }
.shared-figure-row > .figure-group { width:auto; }
.print-figures > .figure-group > img { margin-top:auto; margin-bottom:auto; }
.print-figures > .figure-group > .figure-caption { margin-top:0; }
.print-layout-right { display:flex; align-items:flex-start; gap:3mm; }
.print-layout-right > .figure-group { flex:none; margin:0 0 2mm; }
.print-layout-right > .print-text { flex:1; min-width:0; }
.print-layout-side { display:flex; align-items:flex-start; gap:3mm; }
.print-layout-side > .print-text { flex:1; min-width:0; }
.print-layout-side > .figure-group { flex:none; margin:0 0 2mm; }
.print-layout-right > .side-figure-panel,.print-layout-side > .side-figure-panel { flex:none; }
.question img.source-panel { width:100%; height:auto; max-height:220mm; object-fit:contain; }
.question-tail { break-inside:avoid; }
.answer-space { width:100%; }
.metadata { font-size:9pt; margin:2mm 0; }
.answer-heading { margin:2mm 0; break-after:avoid; }
.fraction { display:inline-flex; vertical-align:middle; flex-direction:column; text-align:center; line-height:1.05; }
.fraction > :first-child { border-bottom:.6pt solid #000; padding:0 2pt 1pt; }
.fraction > :last-child { padding:1pt 2pt 0; }
'''

# Physical spacing is shared with Word; do not stack per-image and row margins.
from .figure_layout import FIGURE_VERTICAL_GAP_MM, FIGURE_BODY_GAP_MM, CAPTION_GAP_MM, FIGURE_TEXT_GAP_MM, FIGURE_GAP_MM
PAPER_CSS += f'''
.figure-group,.print-figures > .figure-group {{ margin:{FIGURE_BODY_GAP_MM}mm 0 {FIGURE_VERTICAL_GAP_MM}mm; }}
:is(p,.options,table):has(+ :is(.print-figures,.figure-group)),
:is(p,.options,table):has(+ .question-tail > :is(.print-figures,.figure-group):first-child) {{ margin-bottom:0; }}
.print-layout-right,.print-layout-side {{ gap:{FIGURE_TEXT_GAP_MM}mm; }}
.print-figures.question-figure-panel {{ display:block; margin:{FIGURE_BODY_GAP_MM}mm 0 {FIGURE_VERTICAL_GAP_MM}mm; }}
.print-layout-side > .question-figure-panel {{ margin:0; }}
.print-figure-line {{ display:flex; justify-content:center; align-items:stretch; gap:{FIGURE_GAP_MM}mm; break-inside:avoid; }}
.question:not(.flow-short) .print-figure-line {{ justify-content:flex-end; }}
.print-figure-line + .print-figure-line {{ margin-top:{FIGURE_VERTICAL_GAP_MM}mm; }}
.print-figure-line > .figure-group {{ flex:none; margin:0; display:flex; flex-direction:column; align-items:center; }}
.print-figure-line > .figure-group > img {{ margin-top:auto; margin-bottom:auto; }}
.print-figure-line .figure-caption {{ margin-top:0; padding-top:{CAPTION_GAP_MM}mm; }}
.question-figure-caption {{ margin:{CAPTION_GAP_MM}mm 0 0; font-size:9pt; }}
'''


def _paper_html(node, asset_dir):
    """Sanitize the paper tree, retaining MathML geometry and physical sizes."""
    if isinstance(node, str):
        return html.escape(node)
    if node.tag in {'script', 'style', 'iframe', 'object', 'embed', 'input', 'button', 'link', 'meta', 'annotation', 'annotation-xml'}:
        return ''
    allowed = {'class', 'alt', 'title', 'colspan', 'rowspan', 'display', 'mathvariant',
               'width', 'height', 'depth', 'open', 'close', 'separators', 'lspace', 'rspace',
               'stretchy', 'symmetric', 'fence', 'separator', 'accent', 'accentunder',
               'linethickness', 'rowspacing', 'columnspacing', 'columnalign', 'rowalign',
               'notation', 'displaystyle', 'scriptlevel', 'mathsize', 'data-math-role',
               'data-print-role', 'data-print-width-mm', 'data-print-repeat', 'data-figure-id','data-print-side','data-print-columns','data-print-panel-rows','data-print-panel-columns'}
    attrs = {key: str(value) for key, value in node.attrs.items() if key in allowed and value is not None}
    if 'blank' in node.attrs.get('class', '').split():
        width = float(node.attrs.get('data-blank-width-mm', 16))
        attrs['style'] = 'width:' + str(max(16,min(175,width))) + 'mm'
    if 'calculation-space' in node.attrs.get('class', '').split():
        from .answer_space import LINE_MM
        lines = max(0,min(30,int(node.attrs.get('data-answer-lines',0))))
        attrs['style'] = '--calculation-height:' + str(lines*LINE_MM) + 'mm'
    if node.tag == 'img':
        raw, mime = _image_bytes(node.attrs.get('src', ''), asset_dir)
        attrs['src'] = 'data:' + mime + ';base64,' + base64.b64encode(raw).decode('ascii')
        # Classroom pixel dimensions cannot determine dimensions on paper.
        attrs.pop('width', None); attrs.pop('height', None)
    if node.tag == 'math':
        attrs['xmlns'] = 'http://www.w3.org/1998/Math/MathML'
    if node.tag == 'mi' and node.attrs.get('data-math-role') in {'identifier','variable'}:
        # Use the actual TNR italic face, rather than a mathematical Unicode
        # italic alphabet that silently falls back to another math font.
        attrs['mathvariant'] = 'normal'
    content = ''.join(_paper_html(child, asset_dir) for child in node.children)
    if node.tag == 'root':
        return content
    attr = ''.join(' ' + key + '="' + html.escape(value, quote=True) + '"' for key, value in attrs.items())
    return '<' + node.tag + attr + '>' + content + ('' if node.tag in TreeParser.VOID else '</' + node.tag + '>')


def build_paper_html(questions, teacher, asset_dir, title):
    """Build a self-contained document from prepare_print_questions output."""
    chunks = ['<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">',
              '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data:; style-src \'unsafe-inline\'">',
              '<title>' + html.escape(title) + '</title><style>' + PAPER_CSS + '</style></head><body'+(' class="teacher"' if teacher else '')+'>',
              '<h1>' + html.escape(title + (' 教师答案版' if teacher else '')) + '</h1>']
    if not teacher:
        chunks.append('<p class="student">姓名：________________　班级：________________　日期：________________</p>')
    for number, question in enumerate(questions, 1):
        if question.get('_figure_batch_start'): chunks.append('<div class="figure-batch">')
        body = ''.join(_paper_html(TreeParser(source).root, asset_dir) for _, source in _question_pages(question))
        from .question_types import question_type
        flow=' flow-short' if question_type(question) in {'选择题','填空题'} else ''
        chunks.extend(['<section class="question'+flow+'"><p class="question-heading">', html.escape(_label(question, number)), '</p><div class="question-body">', body, '</div>'])
        if teacher:
            if _metadata(question):
                chunks.append('<p class="metadata">' + html.escape(_metadata(question)) + '</p>')
            if question.get('answer_reviewed') is True and question.get('answer_html'):
                chunks.append('<p class="answer-heading">参考答案</p>' + _paper_html(TreeParser(question['answer_html']).root, asset_dir))
        else:
            lines = max(0, min(100, int(question.get('answer_space', 0))))
            if lines:
                from .answer_space import LINE_MM
                chunks.append('<div class="answer-space" style="height:' + str(lines * LINE_MM) + 'mm"></div>')
        chunks.append('</section>')
        if question.get('_figure_batch_end'): chunks.append('</div>')
    return ''.join(chunks) + '</body></html>'


def browser_launch_options():
    """Find an installed desktop browser; never download one during export."""
    roots = [os.environ.get('PROGRAMFILES(X86)', ''), os.environ.get('PROGRAMFILES', ''), os.environ.get('LOCALAPPDATA', '')]
    for channel, relative in [('msedge', 'Microsoft/Edge/Application/msedge.exe'), ('chrome', 'Google/Chrome/Application/chrome.exe')]:
        if any(root and (Path(root) / relative).is_file() for root in roots):
            return {'channel': channel}
    for name in ('microsoft-edge', 'microsoft-edge-stable', 'google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser'):
        executable = shutil.which(name)
        if executable:
            return {'executable_path': executable}
    raise ValueError('PDF导出需要本机安装 Microsoft Edge 或 Google Chrome；请安装后重试。')


LAYOUT_SCRIPT = r'''() => {
  for (const panel of document.querySelectorAll('.side-figure-panel')) {
    panel.style.width = Number(panel.dataset.printWidthMm) + 'mm';
  }
  for (const figure of document.querySelectorAll('.figure-group')) {
    const width = Number(figure.dataset.printWidthMm || 38);
    const image = figure.querySelector('img');
    if (image && image.classList.contains('source-panel')) {
      figure.style.width = '100%'; image.style.width = '100%';
    } else if (image && Number.isFinite(width) && width > 0) {
      image.style.width = width + 'mm';
      const rows=Number(figure.dataset.printPanelRows);
      image.style.maxHeight = (figure.dataset.printRole==='composite' && rows>=1 && rows<=16 ? Math.min(235,55*rows) : ['grid','composite','flowchart'].includes(figure.dataset.printRole) ? 100 : 55) + 'mm';
    }
  }
  for (const image of document.querySelectorAll('img[data-print-width-mm]')) {
    if (!image.closest('.figure-group') && !image.classList.contains('source-panel')) image.style.width=image.dataset.printWidthMm+'mm';
  }
  for (const options of document.querySelectorAll('.options')) {
    if (options.dataset.printColumns) {
      options.style.setProperty('--columns',options.dataset.printColumns);
      options.dataset.measuredColumns=options.dataset.printColumns;
      continue;
    }
    const available = options.getBoundingClientRect().width;
    let widest = 0;
    for (const child of options.children) {
      // Retain the options ancestor: its flex gap and math-item styles also
      // consume width. Measuring a detached child can undercount that gap.
      const probe = options.cloneNode(false);
      probe.style.cssText = 'position:absolute;visibility:hidden;width:max-content;max-width:none;display:block;';
      const item = child.cloneNode(true); item.style.width = 'max-content';
      probe.append(item);
      document.body.append(probe);
      widest = Math.max(widest, probe.getBoundingClientRect().width);
      probe.remove();
    }
    const gap = 3 * 96 / 25.4;
    const columns = [4,2,1].find(n => widest + .5 <= (available - (n-1)*gap)/n) || 1;
    options.style.setProperty('--columns', columns);
    options.dataset.measuredColumns = String(columns);
  }
  for (const question of document.querySelectorAll('.question')) {
    const body = question.querySelector('.question-body');
    const space = question.querySelector('.answer-space');
    // Keep a modest final content block together with the whole answer area.
    const last = body.lastElementChild;
    if (space && last && last.getBoundingClientRect().height + space.getBoundingClientRect().height < 150*96/25.4) {
      const tail = document.createElement('div'); tail.className = 'question-tail';
      body.append(tail); tail.append(last, space);
    }
    if (!question.classList.contains('flow-short') && question.getBoundingClientRect().height <= 150*96/25.4) question.classList.add('short-question');
  }
  return [...document.querySelectorAll('.options')].map(n => Number(n.dataset.measuredColumns));
}'''


def export_pdf(questions, teacher, output_path, asset_dir, title):
    try:
        from playwright.sync_api import sync_playwright, Error
    except ImportError as error:
        raise ValueError('PDF导出组件未安装：请安装程序所需的 playwright 依赖。') from error
    options = browser_launch_options()
    markup = build_paper_html(questions, teacher, asset_dir, title)
    with tempfile.TemporaryDirectory(prefix='math-paper-') as directory:
        source = Path(directory) / 'paper.html'
        source.write_text(markup, encoding='utf-8')
        try:
            with sync_playwright() as runtime:
                browser = runtime.chromium.launch(headless=True, **options)
                try:
                    page = browser.new_page(viewport={'width': 1000, 'height': 1200})
                    page.route('http://**/*', lambda route: route.abort())
                    page.route('https://**/*', lambda route: route.abort())
                    page.goto(source.as_uri(), wait_until='load')
                    page.evaluate('document.fonts.ready')
                    page.evaluate('() => Promise.all([...document.images].map(image => image.decode()))')
                    page.evaluate(LAYOUT_SCRIPT)
                    page.pdf(path=str(output_path), format='A4', prefer_css_page_size=True, print_background=True,
                             display_header_footer=True, header_template='<span></span>',
                             footer_template='<div style="width:100%;text-align:center;font-family:Times New Roman;font-size:9pt;color:#000"><span class="pageNumber"></span></div>')
                finally:
                    browser.close()
        except Error as error:
            raise ValueError('本机浏览器未能完成PDF导出：' + str(error).splitlines()[0]) from error
    normalize_pdf_srgb(output_path)


def normalize_pdf_srgb(path):
    """Use DeviceRGB for Skia's known standard sRGB profile (WPS compatible).

    Only generated PDF image dictionaries change. Source assets, encoded image
    streams, resolutions and all nonstandard ICC profiles remain intact.
    """
    import io
    import pymupdf
    from PIL import ImageCms
    changed=0
    with pymupdf.open(path) as document:
        checked={}
        for page in document:
            for info in page.get_images(full=True):
                xref=info[0]
                typ,space=document.xref_get_key(xref,'ColorSpace')
                import re
                match=re.fullmatch(r'\[\s*/ICCBased\s+(\d+)\s+0\s+R\s*\]',space)
                if not match: continue
                profile=int(match[1])
                if profile not in checked:
                    raw=document.xref_stream(profile)
                    name=ImageCms.getProfileName(ImageCms.ImageCmsProfile(io.BytesIO(raw))).strip()
                    checked[profile]=name=='Google/Skia/7C5FA2151397474A0486BBCC83733D59'
                if checked[profile]:
                    document.xref_set_key(xref,'ColorSpace','/DeviceRGB');changed+=1
        if changed: document.saveIncr()
    return changed
