import unittest
import tempfile,json
from bs4 import BeautifulSoup
from backend.math_structure import normalize_math_groups
from backend.exports import TreeParser
from backend.exports import _safe_html
from pathlib import Path


class MathStructureTests(unittest.TestCase):
    def test_grouped_square_and_fraction_keep_order_and_exponent(self):
        source='<math><mrow><mfrac><mn>1</mn><mn>2</mn></mfrac><mo>[</mo><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><msup><mo>)</mo><mn>2</mn></msup><mo>+</mo><mo>(</mo><mi>a</mi><mo>−</mo><mi>b</mi><msup><mo>)</mo><mn>2</mn></msup><mo>]</mo></mrow></math>'
        result=normalize_math_groups(source);soup=BeautifulSoup(result,'html.parser')
        self.assertEqual([n.find(recursive=False).name for n in soup.select('msup')],['mrow','mrow'])
        self.assertEqual(TreeParser(source).root.text(),TreeParser(result).root.text())
        self.assertEqual(len(soup.select('mfrac')),1)
        self.assertEqual(result,normalize_math_groups(result))

    def test_nested_fences_and_script_types(self):
        source='<math><mrow><mo>[</mo><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><msup><mo>)</mo><mn>2</mn></msup><msubsup><mo>]</mo><mi>i</mi><mn>3</mn></msubsup></mrow></math>'
        soup=BeautifulSoup(normalize_math_groups(source),'html.parser')
        self.assertEqual(soup.msubsup.find(recursive=False).name,'mrow')
        self.assertEqual(soup.msup.find(recursive=False).name,'mrow')

    def test_correct_powers_coordinates_unmatched_and_prose_are_unchanged(self):
        for source in ['<math><msup><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow><mn>2</mn></msup></math>',
                       '<math><mrow><mo>(</mo><mn>1</mn><mo>,</mo><mn>2</mn><mo>)</mo><mo>+</mo><msup><mi>x</mi><mn>2</mn></msup></mrow></math>',
                       '<math><mrow><mo>[</mo><mi>x</mi><msup><mo>)</mo><mn>2</mn></msup></mrow></math>',
                       '<p>普通文字 (a+b)<sup>2</sup>，小数1.2</p>']:
            self.assertEqual(normalize_math_groups(source),source)

    def test_export_preserves_explicit_math_fence_size_only(self):
        source='<p stretchy="false">题</p><math><mo stretchy="false">(</mo><mi>x</mi><mo stretchy="true">)</mo></math>'
        soup=BeautifulSoup(_safe_html(TreeParser(source).root,Path('.')),'html.parser')
        self.assertNotIn('stretchy',soup.p.attrs)
        self.assertEqual([n['stretchy'] for n in soup.select('mo')],['false','true'])

    def test_maker_repairs_pages_and_answers_without_changing_source(self):
        from backend.course_package import build_package,read_package,body_html
        broken='<math><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><msup><mo>)</mo><mn>2</mn></msup></mrow></math>'
        q=dict(id='q',title='计算',number='1',answer_html=broken,pages=[dict(id='p',layout='text',figures=[],html=broken)])
        source=dict(id='sample',title='测试',chapters=[dict(id='c',title='章',lessons=[dict(id='l',title='课',sections=[dict(id='s',title='栏目',questions=[q])])])])
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);file=root/'source.json';raw=json.dumps(source).encode();file.write_bytes(raw)
            build_package(file,None,root/'course.zip')
            document,_=read_package(root/'course.zip')
            for markup in [document['questions'][0]['pages'][0]['html'],document['questions'][0]['answer_html']]:
                self.assertEqual(BeautifulSoup(markup,'html.parser').msup.find(recursive=False).name,'mrow')
            self.assertEqual(file.read_bytes(),raw)
            self.assertEqual(body_html(broken),broken) # Reading existing packages does not rewrite them.
