import copy
import tempfile
import unittest
from pathlib import Path
from PIL import Image
from backend.print_content import prepare_print_questions
from backend.figure_layout import arrange_figure_rows
from backend.paper_export import build_paper_html, normalize_pdf_srgb


class FigureLayoutTests(unittest.TestCase):
    def test_explicit_composite_joins_without_squeezing_and_wraps_before_overflow(self):
        qs=[{'question_type':'选择题','stem_html':f'<p>条件。</p><div class="figure-group" data-print-role="{role}" data-print-width-mm="{width}"><img src="f.png"></div>'}
            for width,role in [(32,'diagram'),(70,'composite'),(32,'diagram'),(32,'diagram')]]
        prepared,_=prepare_print_questions(qs,Path('.'))
        arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[0]['_figure_batch_start'])
        self.assertTrue(arranged[1]['_figure_batch_end'])
        self.assertIn('data-print-width-mm="70"',arranged[1]['stem_html'])
        self.assertTrue(arranged[3]['_figure_batch_end'])
        self.assertEqual(sum(q['stem_html'].count('shared-figure-row') for q in arranged),2)

    def test_short_prompts_fill_page_even_when_their_figure_row_moves(self):
        import pymupdf as f
        from backend.exports import export_questions
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(60,50),'#fafafa').save(root/'f.png')
            qs=[{'question_type':'选择题','stem_html':'<p>前置条件。</p>'*25}]
            qs.extend({'question_type':'选择题','stem_html':f'<p>SECOND START {n}</p><div class="figure-group"><img src="f.png"></div>'} for n in range(4))
            export_questions(qs,'pdf',False,root/'flow.pdf',root)
            with f.open(root/'flow.pdf') as doc:
                self.assertGreater(len(doc),1)
                self.assertTrue(doc[0].search_for('SECOND START 0'))
                self.assertEqual(sum(len(p.get_image_info()) for p in doc),4)

    def test_solution_single_right_multiple_horizontal_in_actual_pdf(self):
        import pymupdf as f
        from backend.exports import export_questions
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for name,color in [('f','#fafafa'),('g','#f9f9f9')]:
                Image.new('RGB',(60,50),color).save(root/(name+'.png'))
            fig=lambda name:'<div class="figure-group"><img src="'+name+'.png"></div>'
            qs=[{'question_type':'解答题','stem_html':'<p>如图，判断。</p>'+markup}
                for markup in (fig('f'),fig('f')+fig('g'))]
            export_questions(qs,'pdf',False,root/'rows.pdf',root)
            with f.open(root/'rows.pdf') as doc:
                rectangles=[i['bbox'] for page in doc for i in page.get_image_info()]
                self.assertEqual(len(rectangles),3)
                self.assertAlmostEqual(rectangles[0][2],doc[0].rect.width-17.5*72/25.4,delta=2)
                self.assertLess(abs(rectangles[1][1]-rectangles[2][1]),1)
                self.assertLess(rectangles[1][2],rectangles[2][0])
                self.assertAlmostEqual(rectangles[2][2],doc[0].rect.width-17.5*72/25.4,delta=2)

    def test_pdf_shared_row_is_visually_horizontal(self):
        import pymupdf as f
        from backend.exports import export_questions
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(60,50),'#fafafa').save(root/'f.png')
            q={'question_type':'选择题','stem_html':'<p>如图，判断。</p><div class="figure-group"><img src="f.png"></div>'}
            export_questions([q]*3,'pdf',False,root/'rows.pdf',root)
            with f.open(root/'rows.pdf') as doc:
                self.assertEqual(len(doc),1)
                rectangles=[i['bbox'] for i in doc[0].get_image_info()]
                self.assertEqual(len(rectangles),3)
                self.assertLess(max(r[1] for r in rectangles)-min(r[1] for r in rectangles),1)
                self.assertTrue(all(rectangles[n][2]<rectangles[n+1][0] for n in range(2)))

    def test_solution_mixed_height_figures_align_centers_and_keep_source_labels(self):
        import pymupdf as f
        from backend.exports import export_questions
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for n,height in enumerate((100,30)):
                Image.new('RGB',(100,height),'white').save(root/f'{n}.png')
            markup='<p>证明。</p>'+''.join(f'<div class="figure-group"><img src="{n}.png"><div class="figure-caption">图{n+1}</div></div>' for n in range(2))
            export_questions([{'question_type':'解答题','stem_html':markup}],'pdf',False,root/'big-row.pdf',root)
            with f.open(root/'big-row.pdf') as doc:
                images=doc[0].get_image_info()
                centers=[(i['bbox'][1]+i['bbox'][3])/2 for i in images]
                self.assertEqual(len(centers),2);self.assertLess(max(centers)-min(centers),1)
                labels=[doc[0].search_for('图'+str(n))[-1] for n in (1,2)]
                self.assertLess(abs(labels[0].y0-labels[1].y0),1)

    def test_three_consecutive_diagrams_keep_numbers_and_original_inputs(self):
        qs=[{'question_type':'选择题','answer_space':3,'stem_html':f'<p>条件{i}。</p><div class="figure-group" data-print-width-mm="30"><img src="f.png"></div>'} for i in range(3)]
        original=copy.deepcopy(qs)
        prepared,_=prepare_print_questions(qs,Path('.'))
        arranged=arrange_figure_rows(prepared)
        self.assertTrue(arranged[0]['_figure_batch_start'])
        self.assertTrue(arranged[-1]['_figure_batch_end'])
        self.assertEqual(sum(q['stem_html'].count('shared-figure-row') for q in arranged),1)
        self.assertTrue(all('img' not in q['stem_html'] for q in arranged[:-1]))
        for n in range(1,4):self.assertIn(f'第{n}题',arranged[-1]['stem_html'])
        self.assertEqual(qs,original)
        self.assertFalse(any('_figure_batch' in q for q in arrange_figure_rows(prepared,True)))

    def test_source_panels_and_option_figures_do_not_join(self):
        for graphic in ['<img class="source-panel" src="f.png">',
                        '<div class="options"><div class="figure-group"><img src="f.png"></div></div>',
                        '<p>句内<img src="f.png">内容</p>']:
            q={'question_type':'选择题','stem_html':'<p>条件。</p>'+graphic}
            prepared,_=prepare_print_questions([q,q],Path('.'))
            self.assertFalse(any('_figure_batch' in item for item in arrange_figure_rows(prepared)))

    def test_pdf_srgb_compatibility_does_not_reencode_pixels_or_unknown_profiles(self):
        import pymupdf as f
        from PIL import ImageCms
        from backend.exports import export_questions
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);Image.new('RGB',(20,30),(254,253,254)).save(root/'f.png')
            path=root/'paper.pdf'
            export_questions([{'stem_html':'<p>Figure</p><img src="f.png">'}],'pdf',False,path,root)
            with f.open(path) as doc:
                info=doc[0].get_images()[0]
                self.assertEqual(doc.xref_get_key(info[0],'ColorSpace')[1],'/DeviceRGB')
                pix=f.Pixmap(doc,info[0]);self.assertEqual(pix.samples,Image.open(root/'f.png').tobytes())
                xref=doc.get_new_xref();doc.update_object(xref,'<< /N 3 >>')
                doc.update_stream(xref,ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes())
                doc.xref_set_key(info[0],'ColorSpace',f'[/ICCBased {xref} 0 R]');doc.saveIncr()
            self.assertEqual(normalize_pdf_srgb(path),0)


if __name__=='__main__':unittest.main()
