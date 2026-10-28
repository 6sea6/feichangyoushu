"""Feature-based sizing: paper geometry, public metadata and real exports."""
import copy
import hashlib
import re
import tempfile
import unittest
from pathlib import Path
from PIL import Image

from backend.figure_layout import resolve_print_size
from backend.exports import export_questions, TreeParser
from backend.print_content import prepare_print_questions
from backend.course_package import validate_print_layout
from backend.question_content import content_from_pages


class FigureSizingTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.root=Path(self.temp.name)
        for name,size in [('square',(100,100)),('wide',(200,100)),('tall',(100,200)),('strip',(400,100))]:
            Image.new('RGB',size,'#d4e6f2').save(self.root/(name+'.png'))

    def question(self,kind='解答题',complexity='standard',role='diagram',name='wide',count=1,width=None):
        figs=[{'id':'f'+str(i),'src':name+'.png',
               'label':chr(65+i) if role=='option' else ('图'+str(i+1) if count>1 else '')} for i in range(count)]
        specs=[dict(id=f['id'],role=role,**({'complexity':complexity} if complexity else {}),
                    **({'width_mm':width} if width else {})) for f in figs]
        source={'pages':[{'id':'page','html':'<p>READABLETEXT。给定条件，请观察图形。</p>',
                           'layout':'options' if role=='option' else 'bottom','figures':figs}],
                'print_layout':{'figures':specs}}
        return dict(content_from_pages(source),id='arbitrary',question_type=kind,title='样例')

    def prepared(self,q):return prepare_print_questions([q],self.root)[0][0]

    def widths(self,q):
        root=TreeParser(q['stem_html']).root
        def visit(n):
            if isinstance(n,str):return []
            return ([float(n.attrs['data-print-width-mm'])] if n.tag=='img' else [])+sum((visit(c) for c in n.children),[])
        return visit(root)

    def test_narrow_level_bands_and_larger_solution_base(self):
        for kind,values in [('选择题',(30,34,38)),('填空题',(30,34,38)),('解答题',(36,40,44)),('综合题',(36,40,44))]:
            for level,value in zip(('simple','standard','complex'),values):
                self.assertEqual(resolve_print_size((100,100),kind,complexity=level),(value,value))

    def test_aspect_ratio_resolution_independence_and_composite_short_side(self):
        self.assertEqual(resolve_print_size((200,100),'选择题'),(34,17))
        self.assertEqual(resolve_print_size((100,200),'选择题'),(17,34))
        self.assertEqual(resolve_print_size((2000,1000),'选择题'),(34,17))
        self.assertEqual(resolve_print_size((200,100),'选择题','composite'),(68,34))
        self.assertEqual(resolve_print_size((100,200),'解答题','flowchart'),(40,80))
        w,h=resolve_print_size((1000,100),'选择题','composite');self.assertAlmostEqual(w,175);self.assertAlmostEqual(w/h,10)

    def test_manual_width_wins_and_height_cap_changes_actual_width(self):
        self.assertEqual(resolve_print_size((100,100),'选择题',complexity='simple',width_mm=43),(43,43))
        self.assertEqual(resolve_print_size((100,200),'解答题',width_mm=60),(27.5,55))
        self.assertEqual(resolve_print_size((100,100),'解答题','grid'),(44,44))

    def test_optional_metadata_validation_and_legacy_default(self):
        pages=[{'figures':[{'id':'f'}]}]
        for level in ('simple','standard','complex'):
            validate_print_layout({'figures':[{'id':'f','complexity':level}]},pages)
        for level in ('automatic',None,2):
            with self.assertRaises(ValueError):validate_print_layout({'figures':[{'id':'f','complexity':level}]},pages)
        self.assertEqual(self.widths(self.prepared(self.question(complexity=None,name='square'))),[40])
        with self.assertRaisesRegex(ValueError,'缺少复杂程度'):
            validate_print_layout({},pages,require_complexity=True)
        with self.assertRaisesRegex(ValueError,'缺少复杂程度'):
            validate_print_layout({'figures':[{'id':'f','complexity':'simple'},
                                            {'id':'f','repeat':True}]},pages,require_complexity=True)
        validate_print_layout({'figures':[{'id':'f','complexity':'standard'}]},pages,require_complexity=True)

    def test_planned_and_edited_body_keep_levels_without_stale_text(self):
        q=self.question('填空题','complex');original=copy.deepcopy(q)
        first=self.prepared(q);self.assertEqual(self.widths(first),[38])
        q['body_edited']=True;q['pages'][0]['html']=q['pages'][0]['html'].replace('READABLETEXT','CURRENTTEXT')
        second=self.prepared(q)
        self.assertIn('CURRENTTEXT',second['stem_html']);self.assertNotIn('READABLETEXT',second['stem_html'])
        self.assertEqual(self.widths(second),[38])
        q['id']='different';q['source_question_id']='unrelated'
        self.assertEqual(self.prepared(q)['stem_html'],second['stem_html'])
        self.assertEqual(original['pages'][0]['html'].count('READABLETEXT'),1)

    def test_four_short_figures_fit_but_wide_groups_wrap_without_squeezing(self):
        q=self.question('选择题','complex',name='square',count=4)
        result=self.prepared(q)
        self.assertEqual(self.widths(result),[38]*4)
        self.assertEqual(result['stem_html'].count('class="print-figure-line"'),1)
        q=self.question('解答题','complex',name='square',count=4)
        result=self.prepared(q)
        self.assertEqual(self.widths(result),[44]*4)
        self.assertEqual(result['stem_html'].count('class="print-figure-line"'),2)

    def test_actual_pdf_and_word_match_resolved_dimensions_and_leave_pixels_alone(self):
        import pymupdf
        from docx import Document
        hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in self.root.glob('*.png')}
        questions=[self.question('选择题','simple',name='tall'),self.question('填空题','complex'),
                   self.question('解答题','standard'),self.question('综合题','standard','composite')]
        expected=[(15,30),(38,19),(40,20),(80,40)]
        pdf=self.root/'paper.pdf';word=self.root/'paper.docx'
        export_questions(questions,'pdf',False,pdf,self.root);export_questions(questions,'docx',False,word,self.root)
        with pymupdf.open(pdf) as doc:
            sizes=[((i['bbox'][2]-i['bbox'][0])*25.4/72,(i['bbox'][3]-i['bbox'][1])*25.4/72) for p in doc for i in p.get_image_info()]
        extents=Document(word)._element.xpath('.//wp:extent')
        for actual in (sizes,[(int(e.get('cx'))/36000,int(e.get('cy'))/36000) for e in extents]):
            self.assertEqual(len(actual),4)
            # Short-question shared rows may change emission order; sizes do not.
            for got,wanted in zip(sorted(actual),sorted(expected)):
                self.assertAlmostEqual(got[0],wanted[0],delta=.3);self.assertAlmostEqual(got[1],wanted[1],delta=.3)
        self.assertEqual(hashes,{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in self.root.glob('*.png')})

    def test_graphic_options_reflow_instead_of_shrinking(self):
        import pymupdf
        from docx import Document
        q=self.question('选择题','complex','option',name='square',count=4,width=60)
        pdf=self.root/'options.pdf';word=self.root/'options.docx'
        export_questions([q],'pdf',False,pdf,self.root);export_questions([q],'docx',False,word,self.root)
        with pymupdf.open(pdf) as doc:
            images=[i for p in doc for i in p.get_image_info()]
            self.assertEqual(len(images),4)
            for i in images:self.assertAlmostEqual((i['bbox'][2]-i['bbox'][0])*25.4/72,55,delta=.3)
            # The existing ordinary-image height cap limits a square to 55mm.
            self.assertAlmostEqual(images[0]['bbox'][1],images[1]['bbox'][1],delta=1)
            self.assertGreater(images[2]['bbox'][1],images[0]['bbox'][1]+50)
        for extent in Document(word)._element.xpath('.//wp:extent'):
            self.assertAlmostEqual(int(extent.get('cx'))/36000,55,delta=.1)

    def test_classroom_html_ignores_print_complexity(self):
        q=self.question('解答题','simple')
        path=self.root/'classroom.html'
        export_questions([q],'html',False,path,self.root)
        first=path.read_text(encoding='utf-8')
        q['print_layout']['figures'][0]['complexity']='complex'
        export_questions([q],'html',False,path,self.root)
        normalize=lambda s:re.sub(r'math-bank-[a-f0-9]{32}','math-bank-EXPORT',s)
        self.assertEqual(normalize(first),normalize(path.read_text(encoding='utf-8')))

    def test_group_and_child_share_the_actual_size_and_image_only_hint_survives(self):
        for group_width,image_width,wanted in ((None,43,43),(40,55,40)):
            attrs=f' data-print-width-mm="{group_width}"' if group_width else ''
            q={'question_type':'解答题','stem_html':f'<p>条件。</p><div class="figure-group"{attrs}><img src="square.png" data-print-width-mm="{image_width}"></div>'}
            printed=self.prepared(q)
            self.assertEqual(self.widths(printed),[wanted])
            self.assertIn(f'data-print-width-mm="{wanted}"',printed['stem_html'])


if __name__=='__main__':unittest.main()
