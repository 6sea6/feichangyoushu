"""Produce finite, fictional baseline samples through the existing public exporter."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
import zipfile
from pathlib import Path

from capture import ROOT, FIXED_TIME, write_json


def sample_questions(asset_name):
    fraction = '<math><mfrac><mrow><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mn>1</mn></mrow><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></mfrac></math>'
    radical = '<math><mroot><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><mn>3</mn></mroot><mo>+</mo><msqrt><mn>2</mn></msqrt></math>'
    scripts = '<math><msubsup><mi>a</mi><mi>n</mi><mn>2</mn></msubsup><mo>+</mo><msup><mi>x</mi><mrow><mo>−</mo><mn>2</mn></mrow></msup></math>'
    matrix = '<math><mfenced open="[" close="]"><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mi>x</mi></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mn>2</mn></mtd></mtr></mtable></mfenced></math>'
    bodies = [
        ('选择题', '<p>下列式子在 x = 2 时有意义的是.</p><div class="options cols2"><p class="option">A. ' + fraction + '</p><p class="option">B. ' + radical + '</p><p class="option">C. ' + scripts + '</p><p class="option">D. x = 0</p></div>', None),
        ('填空题', '<p>矩阵 ' + matrix + ' 中未知数 x 的取值为 <span class="blank">______</span>.</p>', None),
        ('解答题', '<p>计算下列各式.</p><div class="subitems cols2"><div class="math-item"><span class="item-label">(1)</span><span class="item-body">' + fraction + '</span></div><div class="math-item"><span class="item-label">(2)</span><span class="item-body">' + radical + '</span></div></div>', None),
        ('解答题', '<p>如图，在三角形 ABC 中，AB = AC，底角 B 为 45°，求顶角 A，并写出推导过程.</p>', 0),
        ('综合题', '<p>已知 ' + fraction + '，化简并讨论 x 的取值范围. 单位 <span class="unit">cm</span> 保持正体，变量 <i>x</i> 使用斜体.</p><p>原题例解：当 x = 2 时可先代入再约分，此例解属于题干.</p>', 2),
        ('综合题', '<p>阅读下列连续条件，并分别完成各小问.</p>' + ''.join('<p>(' + str(index) + ') 已知三角形的两边长分别为 x 与 x + 1，结合不等式与根式的性质，说明取值范围，并写出完整推理. ' + fraction + '.</p>' for index in range(1, 13)), None),
    ]
    questions = []
    for identity, (kind, body, space) in enumerate(bodies, 1):
        question = {
            'id': identity, 'source_key': f'baseline-export:{identity}', 'title': f'虚构{kind} {identity}',
            'number': str(identity + 10), 'question_type': kind, 'group': '迁移语义样本', 'chapter': '数学语义', 'lesson': '代表样本',
            'stem_html': body, 'plain_text': body, 'pages': [{'id': f'page{identity}', 'html': body}],
            'knowledge': ['根式'], 'methods': [], 'difficulty': 3, 'notes': '', 'revision': 1,
            'answer_html': '<p>仅已审核的虚构参考答案.</p>', 'answer_reviewed': identity % 2 == 1,
            'created_at': FIXED_TIME,
            'catalog_path': [{'id': 'baseline', 'title': '迁移语义样本', 'kind': 'course'},
                             {'id': 'math', 'title': '数学语义', 'kind': 'chapter'},
                             {'id': 'lesson', 'title': '代表样本', 'kind': 'lesson'},
                             {'id': kind, 'title': kind, 'kind': 'section'}],
            'catalog_source': {'id': 'source1', 'title': '虚构资料'},
        }
        if identity == 4:
            image = '<div class="figure-group"><img src="/assets/' + asset_name + '" alt="三角形 ABC"><div class="figure-caption">图1</div></div>'
            question['stem_html'] += image
            question['pages'][0]['html'] += image
        if space is not None:
            question['answer_space'] = space
            question['space_mode'] = 'manual'
        questions.append(question)
    return questions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists():
        parser.error('Output must be a new isolated directory')
    protected = [(ROOT / name).resolve() for name in ('data', 'backend', 'frontend', 'crates', '.venv', 'content')]
    if any(output == directory or output.is_relative_to(directory) for directory in protected):
        parser.error('Output must not be inside a protected data or source directory')
    output.mkdir(parents=True)
    os.environ['MATH_BANK_DATA_DIR'] = str(output / 'workspace')
    sys.path.insert(0, str(ROOT))
    from backend.exports import export_questions
    from backend.paper_export import browser_launch_options
    from backend.runtime_revision import LOADED_SOURCE_REVISION
    from playwright.sync_api import sync_playwright
    assets = output / 'assets'
    assets.mkdir()
    svg = b'<svg xmlns="http://www.w3.org/2000/svg" width="220" height="150"><path d="M20 125L110 20L200 125Z" fill="none" stroke="black" stroke-width="2"/><g font-family="serif" font-size="17"><text x="105" y="17">A</text><text x="5" y="144">B</text><text x="201" y="144">C</text></g></svg>'
    asset_name = hashlib.sha256(svg).hexdigest() + '.svg'
    (assets / asset_name).write_bytes(svg)
    questions = sample_questions(asset_name)
    before = json.dumps(questions, ensure_ascii=False, sort_keys=True).encode()
    write_json(output / 'semantic-input.json', questions)
    records = []
    for format_name in ('html', 'docx', 'pdf'):
        path = output / ('semantic-sample.' + format_name)
        started = time.perf_counter_ns()
        result = export_questions(questions, format_name, True, path, assets, '旧实现数学语义基线')
        elapsed_ms = (time.perf_counter_ns() - started) / 1_000_000
        records.append({'format': format_name, 'elapsed_ms': elapsed_ms, 'bytes': path.stat().st_size,
                        'sha256': hashlib.sha256(path.read_bytes()).hexdigest(), 'export_report': result})
    if json.dumps(questions, ensure_ascii=False, sort_keys=True).encode() != before:
        raise AssertionError('Exporter mutated source question content')
    if (assets / asset_name).read_bytes() != svg:
        raise AssertionError('Exporter mutated source SVG')
    options = browser_launch_options()
    with sync_playwright() as runtime:
        browser = runtime.chromium.launch(headless=True, **options)
        try:
            page = browser.new_page(viewport={'width': 1600, 'height': 1000})
            page.route('http://**/*', lambda route: route.abort())
            page.route('https://**/*', lambda route: route.abort())
            page.goto((output / 'semantic-sample.html').as_uri(), wait_until='load')
            page.evaluate('document.fonts.ready')
            page.screenshot(path=str(output / 'html-initial.png'), full_page=True)
            browser_version = browser.version
        finally:
            browser.close()
    poppler = shutil.which('pdftoppm')
    if poppler is None:
        raise RuntimeError('Poppler pdftoppm is required for PDF baseline visual review')
    completed = subprocess.run([poppler, '-r', '110', '-png', str(output / 'semantic-sample.pdf'), str(output / 'pdf-page')],
                               capture_output=True, text=True, check=True)
    with zipfile.ZipFile(output / 'semantic-sample.docx') as archive:
        xml = archive.read('word/document.xml').decode('utf-8')
    write_json(output / 'export-baseline.json', {
        'source_revision': LOADED_SOURCE_REVISION, 'records': records,
        'browser_launch_options': options, 'browser_version': browser_version,
        'source_question_sha256_before_and_after': hashlib.sha256(before).hexdigest(),
        'source_asset_sha256_before_and_after': hashlib.sha256(svg).hexdigest(),
        'docx_omml_count': xml.count('<m:oMath>'), 'pdf_render_tool': poppler,
        'pdf_render_stdout': completed.stdout, 'pdf_render_stderr': completed.stderr,
        'pdf_page_images': sorted(path.name for path in output.glob('pdf-page-*.png')),
        'limits': 'Single export timing per format is a baseline observation, not a performance median; no desktop startup or memory measurement.',
        'native_docx_visual_review': 'pending', 'html_interaction_review': 'initial screenshot only',
    })
    print(str(output))


if __name__ == '__main__':
    main()
