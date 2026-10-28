import copy,tempfile,unittest
from pathlib import Path
from PIL import Image
from docx import Document
from docx.oxml.ns import qn
from backend.print_content import prepare_print_questions
from backend.figure_layout import arrange_figure_rows
from backend.exports import export_questions


class ShortFigureFlowTests(unittest.TestCase):
    def test_panel_attribution_stays_with_last_row_without_locking_question(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(200,100),'white').save(root/'f.png')
            for identity,role in [('first','diagram'),('renamed','composite')]:
                grid=' data-print-panel-rows="1" data-print-panel-columns="2"' if role=='composite' else ''
                q={'id':identity,'question_type':'选择题','stem_html':'<p>根据图示选择结论。</p>'
                   +'<div class="options"><div>A. 成立</div><div>B. 不成立</div></div>'
                   +f'<div class="figure-group" data-print-role="{role}"{grid}><img src="f.png"></div>'}
                target=root/(identity+'.docx');export_questions([q],'docx',False,target,root)
                doc=Document(target)
                captions=[p for p in doc._element.xpath('.//w:p') if ''.join(p.xpath('.//w:t/text()')).strip()=='第1题']
                self.assertEqual(len(captions),1)
                prior=captions[0].getprevious()
                self.assertTrue(prior.xpath('.//wp:inline'))
                pair_row=captions[0].getparent().getparent()
                self.assertTrue(pair_row.xpath('./w:trPr/w:cantSplit'))
                # Outer body/figure table remains splittable; the diagram row
                # alone is atomic, so long prompts can still cross pages.
                outer=doc.tables[0]
                self.assertFalse(outer.rows[0]._tr.xpath('./w:trPr/w:cantSplit'))

    def test_short_grid_default_fits_shared_rows_while_solution_grid_keeps_space(self):
        from backend.figure_layout import default_width
        self.assertEqual(default_width('填空题','grid'),38)
        self.assertEqual(default_width('解答题','grid'),55)
        qs=[self.question() for _ in range(4)]
        for n,role in enumerate(('grid','diagram','diagram','grid')):
            qs[n]['stem_html']=qs[n]['stem_html'].replace('data-print-width-mm="32"',f'data-print-role="{role}"')
        prepared,_=prepare_print_questions(qs,Path('.'))
        arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[-1]['_figure_batch_end'])
        self.assertEqual(arranged[-1]['stem_html'].count('<img '),4)

    def question(self,mode='auto'):
        return {'question_type':'选择题','print_layout':{'figure_flow':mode},
            'stem_html':'<p>如图，判断正确的结论。</p><div class="options">'+''.join('<div>'+c+'. 正确</div>' for c in 'ABCD')+'</div><div class="figure-group" data-print-width-mm="32"><img src="f.png"></div>'}

    def test_diagrams_across_one_text_only_question_share_row(self):
        qs=[self.question(),{'question_type':'选择题','stem_html':'<p>中间无图。</p>'},self.question()]
        original=copy.deepcopy(qs)
        prepared,_=prepare_print_questions(qs,Path('.'));arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[0]['_figure_batch_start'])
        self.assertTrue(arranged[2]['_figure_batch_end'])
        self.assertIn('第1题',arranged[2]['stem_html']);self.assertIn('第3题',arranged[2]['stem_html'])
        self.assertEqual(qs,original)

    def test_missing_and_null_print_plan_use_automatic_layout(self):
        q=self.question();q['print_layout']=None
        prepared,_=prepare_print_questions([q],Path('.'))
        self.assertIn('print-layout-side',arrange_figure_rows(prepared)[0]['stem_html'])

    def test_wide_unequal_three_figures_keep_physical_sizes_in_word(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(80,40),'white').save(root/'f.png')
            qs=[{'question_type':'填空题','stem_html':f'<p>条件。</p><div class="figure-group" data-print-width-mm="{w}"><img src="f.png"></div>'} for w in (78,48,32)]
            export_questions(qs,'docx',False,root/'row.docx',root)
            doc=Document(root/'row.docx')
            sizes=[int(x.get('cx'))/36000 for x in doc._element.xpath('.//wp:extent')]
            self.assertEqual([round(x) for x in sizes],[78,48,32])
            self.assertEqual(len(doc.tables[0].rows[0].cells),3)

    def test_single_question_and_options_side_by_side(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(80,60),'white').save(root/'f.png')
            for mode in ('question-right','options-right'):
                q=self.question(mode);prepared,_=prepare_print_questions([q],root)
                arranged=arrange_figure_rows(prepared)
                self.assertIn('print-layout-side',arranged[0]['stem_html'])
                export_questions([q],'docx',False,root/(mode+'.docx'),root)
                doc=Document(root/(mode+'.docx'));table=doc.tables[0]
                self.assertFalse(table.rows[0]._tr.xpath('./w:trPr/w:cantSplit'))
                self.assertTrue(table.cell(0,1)._tc.xpath('.//wp:inline'))
                self.assertIn('A.',table.cell(0,0).text)
                if mode=='question-right':self.assertIn('判断正确',table.cell(0,0).text)
                else:
                    self.assertNotIn('判断正确',table.cell(0,0).text)
                    self.assertTrue(any('判断正确' in p.text for p in doc.paragraphs))

    def test_four_figures_share_row_and_cross_choice_fill_boundary(self):
        qs=[self.question() for _ in range(4)]
        qs[2]['question_type']='填空题';qs[3]['question_type']='填空题'
        prepared,_=prepare_print_questions(qs,Path('.'));arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[3]['_figure_batch_end'])
        self.assertTrue(all('img' not in q['stem_html'] for q in arranged[:3]))
        for n in range(1,5):self.assertIn(f'第{n}题',arranged[3]['stem_html'])

    def test_sparse_pair_does_not_steal_from_following_four_consecutive_figures(self):
        qs=[{'question_type':'选择题','stem_html':'<p>无图。</p>'} for _ in range(8)]
        for number in (2,4,5,6,7,8):qs[number-1]=self.question()
        prepared,_=prepare_print_questions(qs,Path('.'));arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[3]['_figure_batch_end'])
        self.assertTrue(arranged[4]['_figure_batch_start'])
        self.assertTrue(arranged[7]['_figure_batch_end'])
        for n in range(5,9):self.assertIn(f'第{n}题',arranged[7]['stem_html'])

    def test_word_mixed_height_images_have_symmetric_spacing_and_four_columns(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for n,h in enumerate((100,30,80,60)):Image.new('RGB',(100,h),'white').save(root/f'{n}.png')
            qs=[{'question_type':'填空题','stem_html':f'<p>条件。</p><div class="figure-group" data-print-width-mm="32"><img src="{n}.png"></div>'} for n in range(4)]
            export_questions(qs,'docx',False,root/'row.docx',root)
            doc=Document(root/'row.docx');cells=doc.tables[0].rows[0].cells
            self.assertEqual(len(cells),4)
            for cell in cells:
                p=cell.paragraphs[0]
                self.assertEqual(p.paragraph_format.space_before,p.paragraph_format.space_after)
                self.assertEqual(round(int(p._p.xpath('.//wp:extent')[0].get('cx'))/36000),32)
            self.assertGreater(cells[1].paragraphs[0].paragraph_format.space_before,0)

    def test_pdf_four_mixed_height_images_share_vertical_center_and_caption_baseline(self):
        import pymupdf as f
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for n,h in enumerate((100,30,80,60)):Image.new('RGB',(100,h),'white').save(root/f'{n}.png')
            qs=[{'question_type':'填空题','stem_html':f'<p>条件。</p><div class="figure-group" data-print-width-mm="32"><img src="{n}.png"></div>'} for n in range(4)]
            export_questions(qs,'pdf',False,root/'row.pdf',root)
            with f.open(root/'row.pdf') as doc:
                self.assertEqual(len(doc),1)
                rectangles=[i['bbox'] for i in doc[0].get_image_info()]
                centers=[(r[1]+r[3])/2 for r in rectangles]
                self.assertEqual(len(centers),4)
                self.assertLess(max(centers)-min(centers),1)
                labels=[doc[0].search_for(f'第{n}题')[-1].y0 for n in range(1,5)]
                self.assertLess(max(labels)-min(labels),1)


if __name__=='__main__':unittest.main()
