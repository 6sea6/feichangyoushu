import copy
import json
import re
import tempfile
import unittest
from pathlib import Path

from bs4 import BeautifulSoup
from backend.course_html import export_course_html
from backend.exports import TreeParser, _safe_html


class ClassroomBlankTests(unittest.TestCase):
    def test_single_border_preserves_length_explicit_layout_and_source(self):
        raw = ('<p>结果<span class="blank">__________</span>；'
               '<span data-math-role="blank">＿ ＿ ＿</span>；'
               '<span class="blank"></span>；'
               '<span class="blank" style="width:8em;margin-left:1em">____</span>；'
               '<span class="blank">提示文字</span></p>')
        tree = TreeParser(raw).root
        before = copy.deepcopy(tree)
        out = _safe_html(tree, Path('.'), allow_layout=True)
        blanks = BeautifulSoup(out, 'html.parser').select('.blank')
        self.assertEqual([n.text for n in blanks], ['', '', '', '', '提示文字'])
        self.assertEqual(blanks[0]['style'], 'width:5em')
        self.assertEqual(blanks[1]['style'], 'width:3.5em')
        self.assertNotIn('style', blanks[2].attrs)
        self.assertEqual(blanks[3]['style'], 'width:8em;margin-left:1em')
        self.assertEqual(tree, before)
        self.assertEqual(_safe_html(TreeParser(out).root, Path('.'), True), out)

    def test_ideographic_space_blanks_keep_their_original_width(self):
        source = '<p><span class="blank">\u3000\u3000\u3000\u3000</span><span class="blank">  </span></p>'
        blanks = BeautifulSoup(_safe_html(TreeParser(source).root, Path('.')), 'html.parser').select('.blank')
        self.assertEqual(blanks[0].text, '')
        self.assertEqual(blanks[0]['style'], 'width:4em')
        self.assertNotIn('style', blanks[1].attrs)

    def test_math_fraction_and_literal_underscores_are_not_answer_sites(self):
        raw = ('<p>文件 a_b；单线________；'
               '<math><mfrac><mi>x</mi><mn>2</mn></mfrac>'
               '<mtext class="blank">___</mtext><msub><mi>a</mi><mi>i</mi></msub></math></p>')
        self.assertEqual(_safe_html(TreeParser(raw).root, Path('.')),
                         raw.replace('<math>', '<math xmlns="http://www.w3.org/1998/Math/MathML">'))

    def test_styled_legacy_line_is_cleared_but_embedded_formula_is_preserved(self):
        source = '<p><span class="blank"><i>_____</i><b>_____</b></span><span class="blank"><math><mtext>___</mtext></math></span></p>'
        blanks = BeautifulSoup(_safe_html(TreeParser(source).root, Path('.')), 'html.parser').select('span.blank')
        self.assertEqual(blanks[0].text, '')
        self.assertEqual(blanks[0]['style'], 'width:5em')
        self.assertEqual(blanks[1].select_one('math mtext').text, '___')

    def test_layout_fallback_and_teacher_answer_share_rule_independent_of_identity(self):
        body = '<p>求值<span class="blank">__________</span>。</p>'
        for identity in ('sample', 'unrelated'):
            for mode in ('layout', 'fallback'):
                q = {'id':identity, 'number':'1', 'answer_reviewed':True, 'answer_html':body}
                if mode == 'layout':
                    q['course_layout'] = [{'id':identity+'-page', 'html':body, 'layout':'text'}]
                else:
                    q['pages'] = [{'id':identity+'-page', 'html':body}]
                before = copy.deepcopy(q)
                with tempfile.TemporaryDirectory() as directory:
                    path = Path(directory)/'sample.html'
                    export_course_html([q], True, path, Path(directory), '验收')
                    pages = [BeautifulSoup(json.loads(value), 'html.parser') for value in
                             re.findall(r'id="packed-page-[^"]+">(.*?)</script>', path.read_text(encoding='utf-8'), re.S)]
                blanks = [blank for page in pages for blank in page.select('.qtext .blank')]
                self.assertEqual(len(blanks), 2)
                self.assertTrue(all(not n.text and n['style'] == 'width:5em' for n in blanks))
                self.assertEqual(q, before)


if __name__ == '__main__':
    unittest.main()
