import tempfile
import unittest
import zipfile
from pathlib import Path
from PIL import Image
from backend.exports import export_questions

class WordLayoutTests(unittest.TestCase):
    def test_overlined_number_is_a_stretching_word_bar(self):
        from backend.exports import TreeParser,_math_to_omml
        from docx.oxml.ns import qn
        node=TreeParser('<mover accent="true"><mrow><mi>a</mi><mi>b</mi><mi>c</mi></mrow><mo>¯</mo></mover>').root.children[0]
        converted=_math_to_omml(node)
        self.assertEqual(converted.tag,qn('m:bar'))
        self.assertEqual(converted.find('.//'+qn('m:pos')).get(qn('m:val')),'top')
        self.assertEqual(''.join(converted.itertext()),'abc')

    def test_solution_subquestions_precede_diagrams_and_one_answer_area(self):
        from docx import Document
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for name in ('a','b','inline','panel','option','table'):
                Image.new('RGB',(50,50),'white').save(root/(name+'.png'))
            q={'question_type':'解答题','pages':[
                {'html':'<p>题干</p><img src="a.png"><p>（1）第一问</p>'},
                {'html':'<img src="a.png"><p>（2）第二问</p><img src="b.png"><p>句内<img src="inline.png">图</p><img class="source-panel" src="panel.png"><div class="options"><div>A.<img src="option.png"></div></div><table><tr><td><img src="table.png"></td></tr></table>'}]}
            for teacher in (False,True):
                path=root/'sample.docx'
                export_questions([q],'docx',teacher,path,root,'test',{'answer_space':5})
                d=Document(path)
                paragraphs=d.paragraphs
                last_question=next(i for i,p in enumerate(paragraphs) if '第二问' in p.text)
                # Independent diagrams share a final row. Protected source,
                # inline, option and tabular pictures still occur exactly once.
                diagram_row=next(t for t in d.tables if len(t.columns)==2 and len(t._tbl.xpath('.//wp:inline'))==2)
                body=list(d._element.body)
                self.assertGreater(body.index(diagram_row._tbl),body.index(paragraphs[last_question]._p))
                self.assertEqual(sum(p.text==' ' for p in paragraphs),0 if teacher else 5)
                self.assertEqual(len(d._element.xpath('.//wp:anchor|.//wp:inline')),6)

    def test_editable_exam_layout(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            Image.new('RGB',(350,200),'white').save(root/'figure.png')
            qs=[{'id':'sample','stem_html':'<div class="slide-head">课件标题</div><p>点P<sub>1</sub>到AB的距离为3<span class="unit">cm</span>。求x？<span class="blank"></span></p><math><mfrac><mi>x</mi><mn>2</mn></mfrac><msqrt><mi>y</mi></msqrt><msup><mi>a</mi><mn>2</mn></msup></math><div class="options"><div>A. SAS</div><div>B. ASA</div><div>C. AAS</div><div>D. HL</div></div><img src="figure.png">'}]
            original=(root/'figure.png').read_bytes()
            export_questions(qs,'docx',False,root/'sample.docx',root,'样卷')
            with zipfile.ZipFile(root/'sample.docx') as z:
                s=z.read('word/document.xml').decode()
                for term in ['behindDoc="1"','<m:f>','<m:rad>','<m:sSup>','<w:tabs>','w:top="935"','w:left="992"','w:val="21"']:
                    self.assertIn(term,s)
                self.assertIn('w:line="288"',z.read('word/styles.xml').decode())
                self.assertNotIn('课件标题',s)
                self.assertNotIn('续页',s)
                self.assertNotIn('<w:tbl>',s)
                self.assertIn('PAGE',z.read('word/footer1.xml').decode())
                self.assertIn('w:val="right"',z.read('word/footer2.xml').decode())
            self.assertEqual(original,(root/'figure.png').read_bytes())

    def test_variable_and_unit_typography(self):
        from docx import Document
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)/'font.docx'
            export_questions([{'stem_html':'<p><i>m</i>+<i>s</i>，3<span class="unit">m</span>，P<sub>n</sub></p>'}], 'docx',False,path,Path(folder),'test')
            runs=[r for p in Document(path).paragraphs for r in p.runs]
            m=[r for r in runs if r.text=='m']
            self.assertTrue(m[0].italic)
            self.assertFalse(m[1].italic)
            self.assertTrue(next(r for r in runs if r.text=='s').italic)
            n=next(r for r in runs if r.text=='n')
            self.assertTrue(n.italic)
            self.assertTrue(n.font.subscript)

    def test_cross_page_duplicates_only(self):
        from docx import Document
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            Image.new('RGB',(50,50),'white').save(root/'figure.png')
            q={'pages':[{'html':'<p>Repeated lead</p><p>Subquestion</p><img src="figure.png">'}, {'html':'<p>Repeated lead</p><p>Subquestion</p><img src="figure.png">'}]}
            export_questions([q],'docx',False,root/'sample.docx',root,'test')
            d=Document(root/'sample.docx')
            self.assertEqual(sum(p.text.count('Repeated lead') for p in d.paragraphs),1)
            self.assertEqual(sum(p.text.count('Subquestion') for p in d.paragraphs),2)
            with zipfile.ZipFile(root/'sample.docx') as z:
                self.assertEqual(z.read('word/document.xml').decode().count('<wp:anchor '),1)
            self.assertTrue(next(p for p in d.paragraphs if p.text=='Subquestion').paragraph_format.keep_with_next)

    def test_short_choice_rows_share_public_export_rules(self):
        from docx import Document
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            Image.new('RGB',(350,200),'white').save(root/'figure.png')
            choice={'question_type':'选择题','stem_html':'<p>如图，求角A。</p><img src="figure.png">'}
            for teacher,kind,expected in [(False,'选择题',1),(True,'选择题',0),(False,'填空题',1)]:
                export_questions([choice,dict(choice,question_type=kind)],'docx',teacher,root/'test.docx',root,'test')
                doc=Document(root/'test.docx')
                rows=[row for row in doc._element.xpath('.//w:tr') if len(row.xpath('./w:tc'))==2 and len(row.xpath('.//wp:inline'))==2]
                self.assertEqual(len(rows),expected)
                self.assertEqual(sum(p.text==' ' for p in doc.paragraphs),0)
                self.assertEqual(len(doc._element.xpath('.//w:drawing')),2)
                if rows:
                    self.assertIn('第1题',''.join(rows[0].xpath('./w:tc')[0].itertext()))
                    self.assertIn('第2题',''.join(rows[0].xpath('./w:tc')[1].itertext()))
                    self.assertFalse(any(len(row.cells)==1 for table in doc.tables for row in table.rows))
                    from docx.oxml.ns import qn
                    self.assertEqual(rows[0].getparent().getnext().tag,qn('w:p'))
                paragraphs=doc.paragraphs+[p for table in doc.tables for row in table.rows for cell in row.cells for p in cell.paragraphs]
                prompts=[p for p in paragraphs if '求角' in p.text]
                self.assertTrue(prompts)
                self.assertTrue(all(not p.paragraph_format.keep_with_next for p in prompts))

if __name__=='__main__': unittest.main()
