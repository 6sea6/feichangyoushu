"""Generate a synthetic old-backend comparison through its public exporter."""
import argparse
import copy
import hashlib
import importlib.metadata
import json
import os
import sys
import tempfile
import time
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--formats', nargs='+', choices=('html', 'docx', 'pdf'), default=['html', 'docx', 'pdf'])
    args = parser.parse_args()
    project = Path(__file__).resolve().parents[3]
    output = args.output.resolve()
    if output.is_relative_to(project / 'data'):
        raise ValueError('请使用正式data以外的独立输出目录')
    output.mkdir(parents=True, exist_ok=True)
    sys.path.insert(0, str(project))
    with tempfile.TemporaryDirectory(prefix='math-bank-legacy-render-') as temporary:
        workspace = Path(temporary)
        os.environ['MATH_BANK_DATA_DIR'] = str(workspace / 'workspace')
        from backend.exports import export_questions
        from PIL import Image, ImageDraw

        assets = workspace / 'assets'
        assets.mkdir()
        image = Image.new('RGB', (480, 240), 'white')
        drawing = ImageDraw.Draw(image)
        drawing.polygon([(20, 210), (220, 30), (440, 210)], outline='black', width=3)
        drawing.line([(220, 30), (220, 210)], fill='black', width=2)
        image.save(assets / 'synthetic.png')
        original_image = (assets / 'synthetic.png').read_bytes()
        formulas = [
            '<math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><msqrt><mrow><mi>y</mi><mo>+</mo><mn>2</mn></mrow></msqrt></mfrac></math>',
            '<math><msubsup><mi>a</mi><mi>n</mi><mn>2</mn></msubsup><mo>+</mo><mroot><mi>b</mi><mn>3</mn></mroot></math>',
            '<math><mfenced open="[" close="]"><mtable><mtr><mtd><mi>a</mi></mtd><mtd><mn>1</mn></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mi>b</mi></mtd></mtr></mtable></mfenced></math>',
            '<math><mover><mrow><mi>A</mi><mi>B</mi></mrow><mo>¯</mo></mover><mo>=</mo><mn>3</mn><mtext> cm</mtext></math>',
        ]
        body = '<p>核对分式、根式、上下标、矩阵、变量和单位.</p>' + ''.join('<p>' + formula + '</p>' for formula in formulas)
        body += '<p>变量<i>x</i>，单位3<span data-math-role="unit">cm</span>，P<sub>1</sub>，m<sup>2</sup>.</p><img src="synthetic.png">'
        questions = [
            {'id': 'synthetic-complex', 'question_type': '解答题', 'stem_html': body, 'answer_space': 2, 'score': 8,
             'answer_html': '<p>未审核答案不得输出</p>', 'answer_reviewed': False},
            {'id': 'synthetic-long', 'question_type': '解答题', 'answer_space': 0,
             'stem_html': ''.join('<p>第' + str(index) + '个合成条件：' + formulas[0] + '，保留完整数学结构.</p>' for index in range(1, 33))},
        ]
        before = copy.deepcopy(questions)
        report = {'synthetic_only': True, 'formal_data_accessed': False, 'versions': {}, 'exports': {}}
        for package in ['python-docx', 'Pillow', 'latex2mathml', 'playwright', 'PyMuPDF', 'svglib']:
            report['versions'][package] = importlib.metadata.version(package)
        for format_name in args.formats:
            path = output / ('legacy-synthetic.' + format_name)
            started = time.perf_counter()
            result = export_questions(questions, format_name, False, path, assets, '数学导出旧版合成对照', {'space_mode': 'manual'})
            report['exports'][format_name] = {'seconds': time.perf_counter() - started, 'bytes': path.stat().st_size, 'sha256': hashlib.sha256(path.read_bytes()).hexdigest(), 'report': result}
        assert questions == before, 'Exporter changed synthetic input'
        assert (assets / 'synthetic.png').read_bytes() == original_image, 'Exporter changed synthetic image'
        report['source_unchanged'] = True
        report['asset_unchanged'] = True
        report['performance_note'] = '单次合成导出记录，不是中位数或性能验收'
        (output / 'legacy-synthetic.json').write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding='utf-8')
        print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
