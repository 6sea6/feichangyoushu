"""Shared paper content and offline native-MathML PDF regression cases."""
import copy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from backend.exports import TreeParser, export_questions
from backend.print_content import normalize_print_html, prepare_print_questions
from backend.course_package import compatibility_pages
from backend.paper_export import browser_launch_options, build_paper_html


class PaperContentTests(unittest.TestCase):
    def test_bare_images_deduplicate_across_pages_but_keep_same_page_and_repeat(self):
        first = '<p>首段。</p><img src="a.png"><img src="a.png">'
        second = '<p>首段。</p><img src="a.png"><img src="a.png" data-print-repeat="true">'
        out, _ = prepare_print_questions([{'pages':[{'html':first},{'html':second}]}], Path('.'))
        self.assertEqual(out[0]['stem_html'].count('<img '), 3)

    def test_inline_options_split_wrappers_but_preserve_math_trees(self):
        formula = '<msup><mfrac linethickness="2"><mi>x</mi><mi>y</mi></mfrac><mn>2</mn></msup>'
        markup = '<p>判断正确选项。</p>' + ''.join('<p><math><mrow>' + ''.join('<mo>(</mo><mi>'+label+'</mi><mo>)</mo>'+formula for label in pair) + '</mrow></math></p>' for pair in ('AB','CD'))
        normalized = normalize_print_html(markup)
        root = TreeParser(normalized).root
        group = root.children[1]
        self.assertEqual(group.attrs['class'], 'options auto-options')
        self.assertEqual(len(group.children), 4)
        self.assertEqual(normalized.count(formula), 4)
        self.assertEqual([cell.children[0].text() for cell in group.children], ['(A)','(B)','(C)','(D)'])
        self.assertEqual(normalize_print_html(normalized), normalized)
        plain = normalize_print_html('<p>A．甲 B．乙</p><p>C．丙 D．丁</p>')
        self.assertIn('options auto-options', plain)
        incomplete = '<p>A．甲 B．乙</p>'
        self.assertEqual(normalize_print_html(incomplete), incomplete)

    def test_old_score_removal_is_limited_to_first_explicit_question_marker(self):
        source = '<p>（本小题<span>6</span>分）条件完整。</p><p>（本小题4分）这是题中示例。</p>'
        result = normalize_print_html(source, score=8)
        self.assertNotIn('6</span>分', result)
        self.assertIn('（本小题4分）这是题中示例', result)
        self.assertEqual(normalize_print_html(source), source)

    def test_structural_leads_math_blanks_scores_and_source_immutability(self):
        lead = '<p>（本题满分<span>8</span>分）已知<math><msup><mi>x</mi><mn>2</mn></msup></math>＝4。</p>'
        q = {'score': 3, 'pages': [{'id':'a','html':lead+'<p>（1）求值。</p>'},
             {'id':'b','html':lead+'<p>（2）<math><mfrac><mtext>　　　</mtext><mn>2</mn></mfrac></math></p>'},
             {'id':'c','html':lead.replace('msup','msub')+'<p>（3）证明。</p>'}], 'answer_space':0}
        original = copy.deepcopy(q)
        out, _ = prepare_print_questions([q], Path('.'))
        source = out[0]['stem_html']
        self.assertEqual(len(out[0]['pages']), 1)
        self.assertNotIn('本题满分', source)
        self.assertEqual(source.count('<msup>'), 1)
        self.assertIn('<msub>', source)
        self.assertIn('<mspace width="3em">', source)
        self.assertEqual(out[0]['answer_space'], 0)
        self.assertEqual(q, original)

    def test_legacy_graphic_labels_bind_to_corresponding_figures(self):
        labels = '<div class="qtext"><p>选择图形。</p><div class="options graphic-label-row">'+''.join('<div><span class="item-label">'+label+'.</span>说明'+label+'</div>' for label in 'ABCD')+'</div></div>'
        pictures = ''.join('<div class="figure-group option-figure"><img src="/assets/'+label+'.png"><div class="figure-caption">'+label+'</div></div>' for label in 'ABCD')
        normalized = normalize_print_html(labels+pictures)
        root = TreeParser(normalized).root
        options = root.children[1]
        self.assertEqual(options.attrs['class'], 'options graphic-options')
        for label, figure in zip('ABCD', options.children):
            self.assertEqual(figure.children[0].attrs['src'], '/assets/'+label+'.png')
            self.assertEqual(figure.children[1].text(), label+'.说明'+label)
        self.assertEqual(normalize_print_html(normalized), normalized)

    def test_print_plan_physical_sizes_repeat_and_local_edits(self):
        layout = [{'id':'p1','html':'<p>课堂原文</p>','layout':'bottom','figures':[{'id':'f1','src':'/assets/a.png','label':'图1'}]}]
        q = {'course_layout':layout,'pages':compatibility_pages(layout),
             'print_layout':{'html':'<p>纸张正文</p>','layout':'bottom','figures':[
                 {'id':'f1','width_mm':65,'role':'grid','repeat':False},
                 {'id':'f1','width_mm':65,'role':'grid','repeat':True}]}}
        out, _ = prepare_print_questions([q], Path('.'))
        self.assertIn('纸张正文', out[0]['stem_html'])
        self.assertEqual(out[0]['stem_html'].count('<img '), 2)
        self.assertIn('data-print-width-mm="65"', out[0]['stem_html'])
        q['pages'] = [{'id':'edit','html':'<p>本地修改</p>'}]
        out, _ = prepare_print_questions([q], Path('.'))
        self.assertEqual(out[0]['stem_html'], '<p>本地修改</p>')

    def test_paper_embeds_assets_and_removes_active_html(self):
        markup = build_paper_html([{'stem_html':'<script>alert(1)</script><p onclick="bad()">正文<math><mspace width="3em"></mspace></math></p>'}], False, Path('.'), '试卷')
        self.assertNotIn('<script>', markup)
        self.assertNotIn('onclick=', markup)
        self.assertIn('mspace width="3em"', markup)
        self.assertIn('margin:16.5mm 17.5mm 15.5mm', markup)

    def test_missing_browser_reports_an_actionable_error(self):
        with patch('backend.paper_export.Path.is_file', return_value=False), patch('backend.paper_export.shutil.which', return_value=None):
            with self.assertRaisesRegex(ValueError, 'Edge.*Chrome'):
                browser_launch_options()

    def test_browser_measures_four_two_one_columns_without_font_scaling(self):
        from playwright.sync_api import sync_playwright
        from backend.paper_export import LAYOUT_SCRIPT
        from tests.test_export_options import FORMULA, LONG_TEXT, options
        questions = [{'stem_html':options(content)} for content in ('<math><mi>x</mi></math>', FORMULA, LONG_TEXT)]
        prepared, _ = prepare_print_questions(questions, Path('.'))
        markup = build_paper_html(prepared, False, Path('.'), '测宽')
        with sync_playwright() as runtime:
            browser = runtime.chromium.launch(headless=True, **browser_launch_options())
            try:
                page = browser.new_page()
                page.set_content(markup)
                page.evaluate('document.fonts.ready')
                self.assertEqual(page.evaluate(LAYOUT_SCRIPT), [4, 2, 1])
                self.assertEqual(page.locator('.options').evaluate_all('(nodes) => nodes.map(node => getComputedStyle(node).fontSize)'), ['14px'] * 3)
            finally:
                browser.close()


if __name__ == '__main__':
    unittest.main()
