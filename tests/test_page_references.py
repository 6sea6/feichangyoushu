import copy
import tempfile
import unittest
import zipfile
from pathlib import Path
from lxml import etree
from backend.content_tree import TreeParser, serialize_print_node, _walk
from backend.page_references import normalize_page_references

def normalize_print_html(markup):
    root=TreeParser(markup).root
    normalize_page_references(root)
    return serialize_print_node(root)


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



if __name__=='__main__':unittest.main()
