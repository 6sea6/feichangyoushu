import copy
import tempfile
import unittest
import zipfile
from pathlib import Path
from lxml import etree
from backend.exports import TreeParser,export_questions
from backend.print_content import normalize_print_html,_walk


class PageReferenceTests(unittest.TestCase):
    def test_context_and_dotted_page_references_keep_spelling_and_are_idempotent(self):
        for body in ['教材<math><mrow><mi>P</mi><mn>1</mn><mn>1</mn><mn>7</mn></mrow></math>例题',
                     '教教材材<math><mi>P</mi><mn>117</mn></math>习题',
                     '参见 p. 117。','课本 P117—120。','P117页。',
                     '教材<i class="math-letter" data-math-role="identifier">P</i><span>117</span>。',
                     '见 pp. 117–120。']:
            raw='<p>'+body+'</p>';out=normalize_print_html(raw)
            self.assertEqual(TreeParser(raw).root.text(),TreeParser(out).root.text())
            marked=[n for n in _walk(TreeParser(out).root) if n.attrs.get('data-math-role')=='abbreviation']
            self.assertTrue(marked,raw)
            self.assertTrue(all(n.attrs.get('mathvariant')=='normal' for n in marked))
            self.assertEqual(out,normalize_print_html(out))

    def test_variables_points_indices_and_equations_are_not_page_references(self):
        for body in ['点<math><mi>P</mi><mo>(</mo><mn>1</mn><mo>,</mo><mn>7</mn><mo>)</mo></math>',
                     '<math><mi>P</mi><mn>117</mn><mo>+</mo><mi>x</mi></math>',
                     '教材中点<math><msub><mi>P</mi><mn>117</mn></msub></math>',
                     '<math><mfrac><mi>p</mi><mn>117</mn></mfrac></math>',
                     '教材中<math><mi>p</mi><mo>.</mo><mn>117</mn><mo>=</mo><mi>x</mi></math>',
                     '<p>教材</p><p><math><mi>P</mi><mn>117</mn></math></p>']:
            self.assertNotIn('data-math-role="abbreviation"',normalize_print_html(body),body)

    def test_saved_source_is_immutable_and_word_page_letter_is_upright(self):
        q={'id':12,'stem_html':'<p>教材<math><mi>P</mi><mn>117</mn></math>例题；点<math><mi>P</mi></math>。</p>'};before=copy.deepcopy(q)
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'sample.docx';export_questions([q],'docx',False,path,Path('.'))
            with zipfile.ZipFile(path) as z:root=etree.fromstring(z.read('word/document.xml'))
            ns={'m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
            letters=root.xpath('.//m:r[m:t="P"]',namespaces=ns)
            self.assertEqual(len(letters),2)
            self.assertTrue(letters[0].xpath('./m:rPr/m:sty[@m:val="p"]',namespaces=ns))
            self.assertFalse(letters[1].xpath('./m:rPr/m:sty[@m:val="p"]',namespaces=ns))
        self.assertEqual(q,before)


if __name__=='__main__':unittest.main()
