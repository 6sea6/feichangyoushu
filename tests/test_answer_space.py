"""Geometry regressions for the shared DOCX/PDF answer budget."""
import hashlib
import math
import tempfile
import unittest
from pathlib import Path

from PIL import Image

from backend.answer_space import answer_space_measurement, text_height_mm
from backend.exports import TreeParser
from backend.print_content import prepare_print_questions


class AnswerSpaceTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.assets = Path(self.temp.name)
        Image.new('RGB', (100, 100), 'white').save(self.assets / 'f.png')

    def figure(self, width=11, height=11, label=''):
        name = f'{width}-{height}.png'
        Image.new('RGB', (round(width * 100), round(height * 100)), 'white').save(self.assets / name)
        return (f'<div class="figure-group" data-print-width-mm="{width}"><img src="{name}">'
                + (f'<div class="figure-caption">{label}</div>' if label else '') + '</div>')

    def measure(self, body, target=3):
        return answer_space_measurement([{'html': body}], self.assets, target)

    def side(self, body, figures, reverse=False):
        text = '<div class="print-text">' + body + '</div>'
        return '<div class="print-layout-right">' + (figures + text if reverse else text + figures) + '</div>'

    def test_no_image_unknown_geometry_and_inline_content_preserve_budget(self):
        for body in ('<p>证明。</p>', '<img src="missing.png">',
                     '<p>条件<img src="f.png">继续。</p>',
                     '<img class="source-panel" src="f.png">',
                     '<div class="options"><img src="f.png"></div>'):
            with self.subTest(body=body):
                self.assertEqual(self.measure(body)['lines'], 3)
        body = self.side('<table><tr><td>复杂表格</td></tr></table>', self.figure(38, 55))
        self.assertEqual(self.measure(body)['lines'], 3)
        self.assertEqual(self.measure('<img data-print-width-mm="200" src="f.png">')['lines'], 3)

    def test_single_standalone_credits_only_complete_lines(self):
        for height, lines in ((5.5, 2), (11, 1), (16.5, 0), (33, 0)):
            with self.subTest(height=height):
                self.assertEqual(self.measure(self.figure(11, height))['lines'], lines)

    def test_custom_target_two_is_used_before_geometry_credit(self):
        self.assertEqual(self.measure('<p>无图证明。</p>',2)['lines'],2)
        long_body='<p>'+'条件与证明。'*70+'</p>'
        self.assertEqual(self.measure(self.side(long_body,self.figure(38,22)),2)['lines'],2)
        self.assertEqual(self.measure('<div class="print-figures">'+self.figure()*4+'</div>',2)['lines'],2)

    def test_side_image_credits_only_excess_and_works_on_either_side(self):
        for body in ('<p>短条件。</p>', '<p>' + '条件与证明。' * 70 + '</p>'):
            for height in (11, 20, 55):
                for reverse in (False, True):
                    with self.subTest(length=len(body), height=height, reverse=reverse):
                        result = self.measure(self.side(body, self.figure(38, height), reverse))
                        text_height = text_height_mm(TreeParser('<div>' + body + '</div>').root, 127)
                        credit = max(0, height - text_height)
                        self.assertAlmostEqual(result['credit_mm'], credit)
                        self.assertEqual(result['lines'], max(0, math.ceil(3 - credit / 5.5 - 1e-9)))

    def test_multiple_diagrams_use_row_maximum_divided_by_row_count(self):
        for count, lines in ((1, 1), (2, 2), (3, 3), (4, 3)):
            body = '<div class="print-figures">' + self.figure() * count + '</div>'
            result = self.measure(body)
            self.assertAlmostEqual(result['credit_mm'], 11 / count)
            self.assertEqual(result['lines'], lines)
        body = '<div class="print-figures">' + self.figure(38, 11) + self.figure(38, 22) + '</div>'
        self.assertEqual(self.measure(body)['credit_mm'], 11)

    def test_wrapping_counts_each_row_and_respects_four_mm_gap(self):
        body = '<div class="print-figures">' + self.figure(55, 11) * 4 + '</div>'
        result = self.measure(body)
        self.assertEqual([r['images'] for r in result['rows']], [3, 1])
        self.assertAlmostEqual(result['credit_mm'], 11 / 3 + 11)
        body = '<div class="print-figures">' + self.figure(56, 11) * 4 + '</div>'
        result = self.measure(body)
        self.assertEqual([r['images'] for r in result['rows']], [2, 2])
        self.assertEqual(result['credit_mm'], 11)

    def test_side_multiple_first_subtracts_text_then_divides(self):
        body = '<p>给定条件。</p>'
        result = self.measure(self.side(body, self.figure(38, 22) * 2))
        height = text_height_mm(TreeParser('<div>' + body + '</div>').root, 85)
        self.assertAlmostEqual(result['credit_mm'], max(0, 22 - height) / 2)

    def test_wrapping_paragraph_breaks_and_tall_formulas_change_text_height(self):
        prose = TreeParser('<p>' + '条件ABCDE。' * 20 + '</p>').root
        self.assertGreater(text_height_mm(prose, 40), text_height_mm(prose, 120))
        first = TreeParser('<p>条件。</p>').root
        split = TreeParser('<p>条<br>件。</p>').root
        fraction = TreeParser('<p><math><mfrac><mi>x</mi><mfrac><mi>y</mi><mi>z</mi></mfrac></mfrac></math></p>').root
        self.assertGreater(text_height_mm(split, 100), text_height_mm(first, 100))
        self.assertGreater(text_height_mm(fraction, 100), text_height_mm(first, 100))
        html_fraction = TreeParser('<p><span class="fraction"><span>x</span><span>y</span></span></p>').root
        self.assertGreater(text_height_mm(html_fraction, 100), text_height_mm(first, 100))

    def test_labels_do_not_credit_height_and_source_bytes_stay_unchanged(self):
        figure = self.figure(38, 11, '图1')
        before = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in self.assets.iterdir()}
        self.assertEqual(self.measure(figure), self.measure(figure.replace('图1', '标签' * 80)))
        self.assertEqual(before, {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in self.assets.iterdir()})

    def test_continuation_is_merged_once_and_manual_values_win(self):
        q = {'question_type': '解答题', 'pages': [
            {'html': '<p>条件。</p>' + self.figure(38, 11)},
            {'html': '<p>继续证明。</p>' + self.figure(38, 11)}]}
        prepared, _ = prepare_print_questions([q], self.assets)
        # Repeated figure is one image beside all combined prose, so it does not
        # erase the writing area or reserve a separate budget for each slide.
        self.assertEqual(len(prepared[0]['pages']), 1)
        self.assertEqual(prepared[0]['answer_space'], 3)
        q['answer_space'] = 5
        manual, _ = prepare_print_questions([q], self.assets, {'space_mode': 'manual'})
        self.assertEqual(manual[0]['answer_space'], 5)
        for kind in ('选择题', '填空题'):
            q['question_type'] = kind
            short, _ = prepare_print_questions([q], self.assets)
            self.assertEqual(short[0]['answer_space'], 0)


if __name__ == '__main__':
    unittest.main()
