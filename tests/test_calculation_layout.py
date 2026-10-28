import copy
import tempfile
import unittest
import zipfile
from pathlib import Path
from lxml import etree

from backend.exports import Node, TreeParser, export_questions
from backend.print_content import normalize_print_html, prepare_print_questions
from backend.paper_export import build_paper_html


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

    def test_per_item_answer_space_columns_and_identity_independence(self):
        q={'id':7,'source_key':'original','question_type':'解答题','stem_html':exercise()}
        original=copy.deepcopy(q)
        for lines in (0,2,3):
            prepared,_=prepare_print_questions([q],Path('.'),{'space_mode':'auto','answer_space':lines})
            h=prepared[0]['stem_html']
            self.assertIn('cols2 calculation-items',h)
            self.assertEqual(h.count('class="calculation-space"'),4 if lines else 0)
            if lines:self.assertEqual(h.count(f'data-answer-lines="{lines}"'),4)
            self.assertEqual(prepared[0]['answer_space'],0)
            renamed={**q,'id':987654,'source_key':'unrelated','title':'另一来源'}
            other,_=prepare_print_questions([renamed],Path('.'),{'space_mode':'auto','answer_space':lines})
            self.assertEqual(h,other[0]['stem_html'])
        self.assertEqual(q,original)
        long=exercise(2,'<mi>x</mi><mo>+</mo>'*22+'<mn>1</mn>')
        out,_=prepare_print_questions([{**q,'stem_html':long}],Path('.'))
        self.assertIn('cols1 calculation-items',out[0]['stem_html'])

    def test_fill_in_calculations_do_not_get_working_area(self):
        # Real blank sites in each item, rather than an introduction-only blank.
        h=exercise(2,'<mi>x</mi>').replace('</math>;','</math><span class="blank">________</span>;')
        out,_=prepare_print_questions([{'stem_html':h}],Path('.'))
        self.assertNotIn('calculation-space',out[0]['stem_html'])
        self.assertEqual(out[0]['answer_space'],0)

    def test_blank_is_one_geometry_not_text_plus_border_in_both_formats(self):
        raw='<p>结果<span class="blank">___________</span>；另一结果____________。</p>'
        q={'stem_html':raw,'question_type':'填空题'}
        prepared,_=prepare_print_questions([q],Path('.'))
        h=prepared[0]['stem_html'];self.assertNotIn('_',h);self.assertEqual(h.count('class="blank"'),2)
        html=build_paper_html(prepared,False,Path('.'),'blank')
        self.assertIn('width:20.35mm',html)
        with tempfile.TemporaryDirectory() as directory:
            out=Path(directory)/'sample.docx';export_questions([q],'docx',False,out,Path('.'))
            with zipfile.ZipFile(out) as z:
                root=etree.fromstring(z.read('word/document.xml'))
                ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
                self.assertEqual(len(root.xpath('.//w:r[w:rPr/w:u[@w:val="single"]]',namespaces=ns)),2)
        self.assertEqual(q['stem_html'],raw)

    def test_word_has_real_cells_and_teacher_hides_working_area(self):
        q={'stem_html':exercise(),'question_type':'解答题'}
        with tempfile.TemporaryDirectory() as directory:
            out=Path(directory)/'sample.docx';export_questions([q],'docx',False,out,Path('.'))
            with zipfile.ZipFile(out) as z:
                xml=z.read('word/document.xml');root=etree.fromstring(xml)
                ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
                self.assertEqual(len(root.xpath('.//w:tbl[1]/w:tr',namespaces=ns)),2)
                self.assertEqual(len(root.xpath('.//w:tbl[1]/w:tr/w:tc',namespaces=ns)),4)
                self.assertNotIn(b'  ',b''.join(root.xpath('.//w:t/text()',namespaces=ns)[i].encode() for i in range(len(root.xpath('.//w:t/text()',namespaces=ns)))))
                self.assertEqual(len(root.xpath('.//w:tbl//w:spacing[@w:line="935"]',namespaces=ns)),4)
            teacher=Path(directory)/'teacher.docx';export_questions([q],'docx',True,teacher,Path('.'))
            with zipfile.ZipFile(teacher) as z:
                root=etree.fromstring(z.read('word/document.xml'))
                self.assertFalse(root.xpath('.//w:tbl//w:spacing[@w:line="935"]',namespaces=ns))


if __name__=='__main__':unittest.main()
