"""Feature-based regressions: same-question rows, columns and real output."""
import copy
import hashlib
import tempfile
import unittest
from pathlib import Path

from PIL import Image
from backend.exports import TreeParser, export_questions
from backend.print_content import prepare_print_questions
from backend.answer_space import answer_space_measurement
from backend.course_package import validate_print_layout


class MultiFigureTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        for name,height in [('a',80),('b',40),('c',90),('d',60)]:
            Image.new('RGB',(100,height),'#eee').save(self.root/(name+'.png'))

    def question(self,count=2,width=32,kind='选择题',prose=20,flow='auto'):
        figures=''.join(f'<div class="figure-group" data-print-width-mm="{width}"><img src="{name}.png"><div class="figure-caption">图{i+1}</div></div>'
                        for i,name in enumerate('abcd'[:count]))
        return {'id':'arbitrary','source_question_id':'independent-source','question_type':kind,
                'print_layout':{'figure_flow':flow},'stem_html':'<p>'+'给定条件。'*prose+'</p>'+figures}

    def prepare(self,q,settings=None):return prepare_print_questions([q],self.root,settings)[0][0]

    def test_geometry_not_identity_controls_two_to_four_diagrams(self):
        hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in self.root.iterdir()}
        for count,prose in ((2,20),(2,80),(3,60),(4,60)):
            with self.subTest(count=count):
                q=self.question(count,prose=prose);original=copy.deepcopy(q);first=self.prepare(q)
                q['id']='another';q['source_question_id']='unrelated';second=self.prepare(q)
                self.assertEqual(first['stem_html'],second['stem_html'])
                self.assertIn('print-layout-side',first['stem_html'])
                self.assertEqual(first['stem_html'].count('第1题'),1)
                self.assertEqual(first['stem_html'].count('<img'),count)
                if count==2:
                    self.assertEqual(first['stem_html'].count('class="print-figure-line"'),1 if prose==20 else 2)
                self.assertEqual({k:v for k,v in q.items() if k not in ('id','source_question_id')},
                                 {k:v for k,v in original.items() if k not in ('id','source_question_id')})
        self.assertEqual(hashes,{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in self.root.iterdir()})

    def test_row_hint_wide_images_and_unknown_text_fall_back_without_squeezing(self):
        for q in [self.question(2,flow='row'),self.question(2,width=55),
                  dict(self.question(),stem_html='<table><tr><td>条件</td></tr></table>'+self.question()['stem_html'])]:
            result=self.prepare(q)
            self.assertNotIn('print-layout-side',result['stem_html'])
            self.assertEqual(result['stem_html'].count('<img'),2)
        q=self.question(4,width=55,flow='row');result=self.prepare(q)
        tree=TreeParser(result['stem_html']).root
        self.assertEqual(result['stem_html'].count('class="print-figure-line"'),2)

    def test_options_only_and_wide_formula_are_measured_at_the_real_column(self):
        q=self.question(flow='options-right')
        options='<div class="options">'+''.join('<div>'+label+'.较长选项条件说明。</div>' for label in 'ABCD')+'</div>'
        q['stem_html']=q['stem_html'].replace('</p>','</p>'+options,1)
        self.assertIn('data-print-side="options"',self.prepare(q)['stem_html'])
        q=self.question()
        q['stem_html']=q['stem_html'].replace('</p>','<math><mfrac><mrow>'+''.join('<mi>x</mi>' for _ in range(80))+'</mrow><mn>2</mn></mfrac></math></p>',1)
        self.assertNotIn('print-layout-side',self.prepare(q)['stem_html'])

    def test_solution_budget_uses_final_rows_manual_value_wins(self):
        q=self.question(4,kind='解答题',prose=60)
        result=self.prepare(q)
        self.assertEqual(result['answer_space'],answer_space_measurement(result['pages'],self.root)['lines'])
        # Full-width solution row now follows the body; its height is divided
        # by the four actual pictures before deducting the budget.
        self.assertEqual(result['answer_space'],2)
        self.assertNotIn('第1题',result['stem_html'])
        q['answer_space']=2
        self.assertEqual(self.prepare(q,{'space_mode':'manual'})['answer_space'],2)

    def test_solution_preserves_full_width_for_any_long_prose_line(self):
        for kind in ('解答题','综合题'):
            q=self.question(1,kind=kind,prose=1)
            figures=q['stem_html'].split('</p>',1)[1]
            body='<p>如图，已知三角形。</p><p>（1）'+'请根据条件说明理由。'*12+'</p>'
            q['stem_html']=body+figures
            source=copy.deepcopy(q)
            out=self.prepare(q)
            self.assertNotIn('print-layout-right',out['stem_html'])
            self.assertNotIn('print-layout-side',out['stem_html'])
            self.assertLess(out['stem_html'].index('说明理由'),out['stem_html'].index('<img'))
            self.assertEqual(q,source)
            q.update(id='renamed',source_question_id='new-origin')
            self.assertEqual(self.prepare(q)['stem_html'],out['stem_html'])

    def test_solution_uses_unused_top_right_only_for_short_natural_lines(self):
        for count,width,beside in ((1,40,True),(2,22,True),(2,32,False)):
            q=self.question(count,width,kind='解答题',prose=1)
            q['stem_html']=q['stem_html'].replace('<p>给定条件。</p>',
                '<p>如图，已知三角形。</p><p>（1）求边长。</p><p>（2）说明理由。</p>')
            q['score']=10
            out=self.prepare(q)
            self.assertEqual('print-layout-right' in out['stem_html'],beside)
            self.assertEqual(out['stem_html'].count('<img'),count)
            self.assertEqual(out['stem_html'].count('class="print-figure-line"'),1)
        q['answer_space']=2
        self.assertEqual(self.prepare(q,{'space_mode':'manual'})['answer_space'],2)

    def test_solution_wide_math_unknown_table_and_bottom_hint_keep_body_full_width(self):
        for extra,flow in (('<math><mfrac><mrow>'+'<mi>x</mi>'*80+
                             '</mrow><mn>2</mn></mfrac></math>','auto'),
                           ('<table><tr><td>条件</td></tr></table>','auto'),('', 'row')):
            q=self.question(1,kind='解答题',prose=1,flow=flow)
            q['stem_html']=extra+q['stem_html']
            out=self.prepare(q)
            self.assertNotIn('print-layout-right',out['stem_html'])
            self.assertNotIn('print-layout-side',out['stem_html'])
            self.assertEqual(out['stem_html'].count('<img'),1)

    def test_natural_width_measurement_keeps_explicit_breaks_and_blank_width(self):
        from backend.answer_space import natural_text_widths_mm
        lines=natural_text_widths_mm(TreeParser('<p>条件<br>条件</p><p>第二段。</p>').root)
        self.assertEqual(len(lines),3)
        self.assertAlmostEqual(lines[0],lines[1])
        narrow=natural_text_widths_mm(TreeParser('<p>值<span class="blank" data-blank-width-mm="16"></span></p>').root)
        wide=natural_text_widths_mm(TreeParser('<p>值<span class="blank" data-blank-width-mm="60"></span></p>').root)
        self.assertAlmostEqual(wide[0]-narrow[0],44)

    def test_solutions_minimize_rows_instead_of_splitting_a_side_column(self):
        for kind in ('解答题','综合题'):
            for count in (2,3,4):
                for prose in (20,80):
                    with self.subTest(kind=kind,count=count,prose=prose):
                        q=self.question(count,kind=kind,prose=prose)
                        result=self.prepare(q)
                        self.assertEqual(result['stem_html'].count('class="print-figure-line"'),1)
                        self.assertEqual(result['stem_html'].count('<img'),count)
                        if count>2:self.assertNotIn('print-layout-side',result['stem_html'])
                        self.assertNotIn('第1题',result['stem_html'])
                        q['id']='different';q['source_question_id']='another-origin'
                        self.assertEqual(self.prepare(q)['stem_html'],result['stem_html'])

    def test_actual_pdf_solution_three_diagrams_share_one_right_aligned_row(self):
        import pymupdf
        q=self.question(3,kind='解答题',prose=60)
        q['stem_html']=q['stem_html'].replace('给定条件。','BEFORETEXT ',1)
        path=self.root/'solution.pdf';export_questions([q],'pdf',False,path,self.root)
        with pymupdf.open(path) as doc:
            images=doc[0].get_image_info();self.assertEqual(len(images),3)
            boxes=[image['bbox'] for image in images]
            centers=[(b[1]+b[3])/2 for b in boxes]
            self.assertLess(max(centers)-min(centers),1)
            self.assertTrue(all(boxes[i][2]<boxes[i+1][0] for i in range(2)))
            self.assertAlmostEqual(boxes[-1][2],doc[0].rect.width-17.5*72/25.4,delta=1)
            self.assertGreater(boxes[0][1],doc[0].search_for('BEFORETEXT')[0].y1)

    def test_right_hint_accepts_multiple_references_but_not_an_empty_group(self):
        pages=[{'figures':[{'id':'a'},{'id':'b'}]}]
        validate_print_layout({'figure_flow':'question-right'},pages)
        validate_print_layout({'figure_flow':'options-right','figures':[{'id':'a'},{'id':'b'}]},pages)
        with self.assertRaises(ValueError):validate_print_layout({'figure_flow':'question-right','figures':[]},pages)

    def test_body_to_row_gap_does_not_stack_paragraph_and_figure_spacing(self):
        import pymupdf
        from docx import Document
        from docx.oxml.ns import qn
        from docx.text.paragraph import Paragraph
        for count in (2,3,4):
            q=self.question(count,kind='解答题',flow='row')
            q['stem_html']='<p>ENDMARK</p>'+q['stem_html'].split('</p>',1)[1]
            pdf=self.root/f'gap-{count}.pdf';word=pdf.with_suffix('.docx')
            export_questions([q],'pdf',False,pdf,self.root)
            export_questions([q],'docx',False,word,self.root)
            with pymupdf.open(pdf) as doc:
                boxes=[i['bbox'] for i in doc[0].get_image_info()]
                gap=(min(b[1] for b in boxes)-doc[0].search_for('ENDMARK')[0].y1)*25.4/72
                self.assertGreater(gap,0);self.assertLess(gap,2)
            doc=Document(word)
            row=next(t for t in doc.tables if t._tbl.xpath('.//w:drawing'))
            previous=Paragraph(row._tbl.getprevious(),doc)
            self.assertEqual(previous.text.strip(),'1. ENDMARK')
            self.assertEqual(previous.paragraph_format.space_after.pt,0)
            # The tallest image needs no vertical centering padding.
            top=min(c.paragraphs[0].paragraph_format.space_before.mm for c in row.rows[0].cells)
            self.assertAlmostEqual(top,1,delta=.03)

    def test_single_diagram_also_preserves_ninety_mm_of_prose(self):
        from backend.figure_layout import arrange_figure_rows
        for width,beside in ((82,True),(85,False)):
            q=self.question(1,width=width)
            # Use a low figure so the ordinary 55mm height cap does not reduce
            # its true width before testing the 90mm prose boundary.
            q['stem_html']=q['stem_html'].replace('a.png','b.png')
            result=arrange_figure_rows([self.prepare(q)])[0]
            self.assertEqual('print-layout-side' in result['stem_html'],beside)

    def test_actual_pdf_two_images_are_beside_text_and_no_duplicate_attribution(self):
        import pymupdf
        q=self.question();q['stem_html']=q['stem_html'].replace('给定条件。','LEFTTEXT ',1)
        path=self.root/'render.pdf';export_questions([q],'pdf',False,path,self.root)
        with pymupdf.open(path) as doc:
            images=doc[0].get_image_info();self.assertEqual(len(images),2)
            boxes=[i['bbox'] for i in images]
            self.assertLess(boxes[0][2],boxes[1][0])
            self.assertAlmostEqual((boxes[0][1]+boxes[0][3])/2,(boxes[1][1]+boxes[1][3])/2,delta=1)
            text=doc[0].search_for('LEFTTEXT')[0]
            self.assertLess(text.x1,boxes[0][0]);self.assertLess(abs(text.y0-boxes[0][1]),20)
            self.assertEqual(sum(p.get_text().count('第1题') for p in doc),1)

    def test_actual_pdf_long_text_uses_a_vertical_panel_without_duplicate_numbers(self):
        import pymupdf
        q=self.question(prose=80);q['stem_html']=q['stem_html'].replace('给定条件。','LEFTTEXT ',1)
        path=self.root/'long.pdf';export_questions([q],'pdf',False,path,self.root)
        with pymupdf.open(path) as doc:
            images=doc[0].get_image_info();self.assertEqual(len(images),2)
            a,b=[image['bbox'] for image in images]
            self.assertAlmostEqual(a[0],b[0],delta=1);self.assertLess(a[3],b[1])
            self.assertLess(doc[0].search_for('LEFTTEXT')[0].x1,a[0])
            self.assertEqual(sum(p.get_text().count('第1题') for p in doc),1)


if __name__=='__main__':unittest.main()
