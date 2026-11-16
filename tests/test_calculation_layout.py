import copy
import tempfile
import unittest
import zipfile
from pathlib import Path
from lxml import etree

from backend.content_tree import Node, TreeParser, serialize_print_node
from backend.calculation_semantics import normalize_numbered_exercises

def normalize_print_html(markup):
    root=TreeParser(markup).root
    normalize_numbered_exercises(root)
    return serialize_print_node(root)


def split_item(number, formula):
    return f'<math><mrow><mo>(</mo></mrow></math>  <math><mrow><mn>{number}</mn><mo>)</mo>{formula}</mrow></math>;'


def exercise(count=4, formula='<msup><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup>'):
    return '<p>计算：</p>'+''.join('<p>'+''.join(split_item(i,formula) for i in range(start,min(start+2,count+1)))+'</p>' for start in range(1,count+1,2))


class CalculationLayoutTests(unittest.TestCase):
    def test_split_labels_and_formula_subtrees_are_preserved_for_two_to_four_items(self):
        fraction='<msup><mrow><mo>(</mo><mfrac><mn>1</mn><mn>2</mn></mfrac><mi>x</mi><mo>)</mo></mrow><mn>2</mn></msup>'
        for count in (2,3,4):
            original=exercise(count,fraction);normalized=normalize_print_html(original)
            self.assertIn('calculation-items',normalized)
            self.assertEqual(normalized.count('class="calculation-prompt"'),count)
            self.assertEqual(normalized.count('<mfrac>'),count)
            self.assertEqual(normalized.count(fraction),count)
            self.assertNotIn('<mo>(</mo></mrow></math>  ',normalized)
            self.assertEqual(normalized,normalize_print_html(normalized))

    def test_existing_semantic_math_attributes_are_not_lost(self):
        formula='<mstyle mathvariant="bold"><mi>x</mi></mstyle>'
        out=normalize_print_html(exercise(2,formula))
        self.assertEqual(out.count(formula),2)

    def test_proofs_references_and_numeric_factors_are_not_calculation_grids(self):
        for original in ['<p>求证：</p><p>（1）证明三角形全等；</p><p>（2）在（1）的条件下求面积。</p>',
                         '<p><math><mrow><mo>(</mo><mn>1</mn><mo>)</mo><mo>+</mo><mo>(</mo><mn>2</mn><mo>)</mo></mrow></math></p>',
                         '<p>计算：</p><p>(1)x；(3)y。</p>']:
            out=normalize_print_html(original)
            self.assertNotIn('calculation-items',out)
            self.assertEqual(TreeParser(original).root.text().replace('（','(').replace('）',')'),TreeParser(out).root.text().replace('（','(').replace('）',')'))






if __name__=='__main__':unittest.main()
