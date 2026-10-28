"""Paper exports join classroom pages without mutating imported material."""
import copy
import tempfile
import unittest
from pathlib import Path

import fitz
from PIL import Image, ImageDraw

from backend.course_package import compatibility_pages, print_pages
from backend.exports import export_questions, TreeParser, _math_image
from backend.print_content import prepare_print_questions


class PackagePrintTests(unittest.TestCase):
    def test_pdf_answer_space_keeps_default_three_explicit_zero_and_teacher_zero(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def gap(lines, teacher=False):
                q = {'stem_html': '<p>首题正文</p>'}
                if lines is not None:
                    q['answer_space'] = lines
                target = root / ('space-' + str(lines) + str(teacher) + '.pdf')
                export_questions([q, {'stem_html':'<p>次题正文</p>', 'answer_space':0}], 'pdf', teacher, target, root, settings={'answer_space':3})
                with fitz.open(target) as document:
                    self.assertEqual(len(document), 1)
                    return document[0].search_for('次题正文')[0].y0 - document[0].search_for('首题正文')[0].y0
            zero = gap(0)
            # Paragraph margins can collapse only when no answer area exists;
            # compare positive areas to measure the configured line count.
            self.assertGreater(gap(3) - zero, 16 * 72 / 25.4)
            # Chromium's PDF positions are quantized to CSS pixels (0.75 pt).
            self.assertAlmostEqual(gap(3) - gap(1), 11 * 72 / 25.4, delta=.75)
            self.assertAlmostEqual(gap(None), gap(3), places=2)
            self.assertAlmostEqual(gap(3, teacher=True), gap(0, teacher=True), places=2)

    def test_fullwidth_math_operators_render_as_supported_equivalents(self):
        def render(text):
            return _math_image(TreeParser('<math><mrow><mi>a</mi><mo>'+text+'</mo><mn>2</mn></mrow></math>').root.children[0])[0].getvalue()
        for source, supported in [('＋','+'),('－','−'),('＝','=')]:
            self.assertEqual(render(source), render(supported))

    def question(self, pages):
        return {'id': 1, 'course_layout': pages, 'pages': compatibility_pages(pages),
                'stem_html': ''.join(p['html'] for p in compatibility_pages(pages)), 'answer_space': 0}

    def test_repeated_leads_and_figures_but_distinct_conditions_survive(self):
        figure = {'id': 'f1', 'src': '/assets/diagram.png', 'label': ''}
        pages = [
            {'id': 'p1', 'html': '<p>已知 <i>x</i><sup>2</sup>＝4。</p><div>（1）求值。</div>', 'figures': [figure]},
            {'id': 'p2', 'html': '<p>已知 <i>x</i><sup>2</sup>＝4。</p><div>（2）证明。</div>', 'figures': [figure]},
            {'id': 'p3', 'html': '<p>已知 <i>x</i><sub>2</sub>＝4。</p><div>（3）新条件。</div>', 'figures': []},
            {'id': 'p4', 'html': '<p>在上一页的条件下：</p><div>（4）继续。</div>', 'figures': []},
            {'id': 'p5', 'html': '<p>在上一页所作的图形中，若 <i>AB</i>＝7，求面积。</p>', 'figures': []},
            {'id': 'p6', 'html': '<p>求面积。</p><div>（5）单独的小问。</div>', 'figures': []},
        ]
        q = self.question(pages); baseline = copy.deepcopy(q)
        printed, _ = prepare_print_questions([q], Path('.'))
        content = printed[0]['pages'][0]['html']
        self.assertEqual(content.count('<sup>2</sup>＝4'), 1)
        self.assertIn('<sub>2</sub>＝4', content)
        self.assertIn('若 <i>AB</i>＝7', content)
        self.assertEqual(content.count('<img '), 1)
        self.assertGreater(content.index('<img '), content.index('（4）继续'))
        self.assertNotIn('上一页', content)
        self.assertIn('<p>求面积。</p>', content)  # A substring is not a repeated lead.
        self.assertEqual(q, baseline)
        q['pages'] = [{'id': 'local', 'html': '<p>本地编辑正文</p>'}]
        printed, _ = prepare_print_questions([q], Path('.'))
        self.assertEqual(printed[0]['pages'], q['pages'])

    def test_pdf_has_first_question_on_title_page_and_four_image_columns(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); figures = []
            for index, label in enumerate('ABCD'):
                image = Image.new('RGB', (260, 240), 'white')
                ImageDraw.Draw(image).rectangle((10 + index * 12, 15, 235, 225), outline='black', width=4)
                image.save(root / (label + '.png'))
                figures.append({'id': label, 'src': '/assets/' + label + '.png', 'label': label})
            q = self.question([{'id': 'p1', 'html': '<p>选出符合条件的图形。</p>', 'layout': 'options', 'figures': figures}])
            export_questions([q], 'pdf', False, root / 'choices.pdf', root)
            with fitz.open(root / 'choices.pdf') as document:
                self.assertEqual(len(document), 1)
                self.assertIn('选出符合条件', document[0].get_text())
                rectangles = [rect for item in document[0].get_images() for rect in document[0].get_image_rects(item[0])]
                self.assertEqual(len(rectangles), 4)
                self.assertLess(max(r.y0 for r in rectangles) - min(r.y0 for r in rectangles), 1)
                self.assertTrue(all(r.width < 125 and r.height < 125 for r in rectangles))
            q = self.question([{'id': 'long', 'html': '<p>首题条件完整。</p>' + ''.join('<p>第%d小问：完整保留全部条件和问题。</p>' % i for i in range(50)), 'figures': []}])
            export_questions([q], 'pdf', False, root / 'long.pdf', root)
            with fitz.open(root / 'long.pdf') as document:
                self.assertGreater(len(document), 1)
                self.assertIn('首题条件完整', document[0].get_text())
                self.assertIn('第49小问', ''.join(page.get_text() for page in document))


if __name__ == '__main__':
    unittest.main()
