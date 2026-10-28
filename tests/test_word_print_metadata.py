import io
import tempfile
import unittest
import zipfile
from pathlib import Path
from PIL import Image
from docx import Document
from docx.shared import Mm
from docx.oxml.ns import qn
from backend.exports import export_questions
from backend.course_package import body_html


class WordPrintMetadataTests(unittest.TestCase):
    def setUp(self):
        folder=tempfile.TemporaryDirectory(prefix='word-print-metadata-')
        self.addCleanup(folder.cleanup);self.root=Path(folder.name)
        for pixels in (100,600):Image.new('RGB',(pixels,pixels),'#fafafa').save(self.root/f'{pixels}.png')

    def export(self,markup):
        path=self.root/'paper.docx'
        export_questions([{'question_type':'解答题','stem_html':markup}],'docx',False,path,self.root,'验收')
        return Document(path),path

    def figure(self,pixels,label,width=40):
        return f'<div class="figure-group" data-print-width-mm="{width}" data-print-role="diagram"><img src="{pixels}.png"><div class="figure-caption">{label}</div></div>'

    def test_paper_width_and_order_ignore_pixel_dimensions_and_preserve_media(self):
        doc,path=self.export('<p>比较两幅图。</p>'+self.figure(100,'图1')+self.figure(600,'图2'))
        anchors=doc._element.xpath('.//wp:anchor|.//wp:inline')
        self.assertEqual(len(anchors),2)
        for anchor in anchors:self.assertAlmostEqual(int(anchor.find(qn('wp:extent')).get('cx'))/int(Mm(1)),40,places=3)
        from docx.enum.table import WD_TABLE_ALIGNMENT
        row=doc.tables[0]
        self.assertEqual(row.alignment,WD_TABLE_ALIGNMENT.RIGHT)
        self.assertEqual(len(row.rows),1);self.assertEqual(len(row.columns),2)
        self.assertIn('图1',row.cell(0,0).text);self.assertIn('图2',row.cell(0,1).text)
        self.assertAlmostEqual(sum(c.width.mm for c in row.columns),84,places=1)
        with zipfile.ZipFile(path) as archive:
            media=[Image.open(io.BytesIO(archive.read(name))).convert('RGBA') for name in archive.namelist() if name.startswith('word/media/')]
            self.assertEqual(sorted(image.size for image in media),[(100,100),(600,600)])
            for image in media:self.assertEqual(image.tobytes(),Image.open(self.root/f'{image.width}.png').convert('RGBA').tobytes())

    def test_wide_graphic_options_use_two_columns_without_shrinking(self):
        markup='<p>选择图形。</p><div class="options graphic-options">'+''.join(self.figure(600,label,55) for label in 'ABCD')+'</div>'
        doc,_=self.export(markup)
        self.assertEqual(len(doc.tables),1);self.assertEqual(len(doc.tables[0].columns),2)
        self.assertEqual(len(doc.tables[0].rows),2)
        for inline in doc._element.xpath('.//wp:inline'):
            self.assertAlmostEqual(int(inline.find(qn('wp:extent')).get('cx'))/int(Mm(1)),55,places=3)
            paragraph=inline.getparent().getparent().getparent()
            spacing=paragraph.find(qn('w:pPr')).find(qn('w:spacing'))
            self.assertEqual(spacing.get(qn('w:lineRule')),'auto')
        self.assertEqual([cell.text.strip() for row in doc.tables[0].rows for cell in row.cells],list('ABCD'))

    def test_right_layout_keeps_number_body_and_diagram_in_two_cells(self):
        doc,_=self.export('<div class="print-layout-right"><div class="print-text"><p>并排条件完整。</p></div>'+self.figure(600,'示意图')+'</div>')
        self.assertEqual(len(doc.tables),1)
        left,right=doc.tables[0].rows[0].cells
        self.assertIn('1.',left.text);self.assertIn('并排条件完整',left.text)
        self.assertTrue(right._tc.xpath('.//wp:inline'));self.assertIn('示意图',right.text)

    def test_explicit_multiple_side_figures_use_shared_wrapping_panel(self):
        doc,_=self.export('<div class="print-layout-right"><div class="print-text"><p>并排多图条件。</p></div>'
                          +self.figure(600,'图1',38)+self.figure(100,'图2',38)+'</div>')
        left,right=doc.tables[0].rows[0].cells
        self.assertIn('并排多图条件',left.text)
        self.assertEqual(len(right.tables),1)
        self.assertEqual(len(right.tables[0].columns),2)
        self.assertEqual(len(right._tc.xpath('.//wp:inline')),2)
        nested_text=''.join(right._tc.itertext())
        self.assertIn('图1',nested_text);self.assertIn('图2',nested_text)

    def test_solution_captions_keep_only_source_labels_and_no_empty_tail(self):
        for label,expected in [('', ''),('第25题',''),('第25题 · 图2','图2'),('图①','图①')]:
            with self.subTest(label=label):
                path=self.root/'caption.docx'
                export_questions([{'question_type':'解答题','answer_space':1,'print_layout':{'layout':'bottom'},'stem_html':'<p>证明。</p>'+self.figure(600,label)}],'docx',False,path,self.root,'验收')
                doc=Document(path)
                text=''.join(p.text for p in doc.paragraphs)
                self.assertNotIn('第25题',text);self.assertNotIn('第1题',text)
                if expected:self.assertIn(expected,text)
                anchors=[p for p in doc.paragraphs if p._p.xpath('.//wp:anchor')]
                self.assertEqual(len(anchors),1)
                if not expected:
                    # No empty caption paragraph between image and answer area.
                    following=anchors[0]._p.getnext()
                    self.assertEqual(''.join(following.itertext()).strip(),'')
                    from docx.text.paragraph import Paragraph
                    self.assertEqual(Paragraph(following,doc).text,' ')

    def test_automatic_solution_right_picture_has_no_empty_caption_paragraph(self):
        doc,_=self.export('<p>证明。</p>'+self.figure(600,''))
        right=doc.tables[0].cell(0,1)
        self.assertTrue(right.paragraphs[-1]._p.xpath('.//wp:inline'))
        self.assertNotIn('第1题',''.join(doc._element.itertext()))

    def test_four_solution_diagrams_share_one_right_aligned_row(self):
        doc,_=self.export('<p>证明。</p>'+''.join(self.figure(100,'图'+str(n),38) for n in range(1,5)))
        rows=[table for table in doc.tables if table._tbl.xpath('.//w:drawing')]
        self.assertEqual(len(rows),1)
        anchors=rows[0]._tbl.xpath('.//wp:inline')
        self.assertEqual(len(anchors),4)
        from docx.enum.table import WD_TABLE_ALIGNMENT
        self.assertEqual(rows[0].alignment,WD_TABLE_ALIGNMENT.RIGHT)
        self.assertEqual(len(rows[0].columns),4)
        self.assertAlmostEqual(sum(c.width.mm for c in rows[0].columns),164,places=1)
        self.assertTrue(all(abs(int(a.find(qn('wp:extent')).get('cx'))/36000-38)<.01 for a in anchors))

    def test_math_spaces_keep_fractional_and_physical_widths_editable(self):
        markup='<p><math><mi>A</mi><mspace width="0.25em"/><mi>B</mi><mspace width="12mm"/><mi>C</mi></math></p>'
        self.assertIn('width="12mm"',body_html(markup))
        doc,_=self.export(markup)
        self.assertTrue(doc._element.xpath('.//m:oMath'))
        spacing=[int(node.get(qn('w:val'))) for node in doc._element.xpath('.//m:r/w:rPr/w:spacing')]
        self.assertEqual(spacing,[0,628])

    def test_answer_space_follows_content_without_orphaning_blank_tail(self):
        doc,_=self.export('<p>整题正文。</p>')
        tail=doc.paragraphs[-3:]
        self.assertTrue(all(p.text==' ' for p in tail))
        self.assertTrue(doc.paragraphs[-4].paragraph_format.keep_with_next)
        self.assertTrue(tail[0].paragraph_format.keep_with_next);self.assertFalse(tail[-1].paragraph_format.keep_with_next)

    def test_right_table_answer_space_does_not_chain_previous_question(self):
        path=self.root/'two-questions.docx'
        export_questions([
            {'question_type':'解答题','stem_html':'<p>前一题。</p>'},
            {'question_type':'解答题','answer_space':1,'stem_html':'<div class="print-layout-right"><div class="print-text"><p>后一题。</p></div>'+self.figure(600,'示意图')+'</div>'}
        ],'docx',False,path,self.root,'验收')
        doc=Document(path)
        blanks=[p for p in doc.paragraphs if p.text==' ']
        self.assertEqual(len(blanks),4)
        self.assertFalse(blanks[2].paragraph_format.keep_with_next)
        self.assertTrue(all(cell.paragraphs[-1].paragraph_format.keep_with_next for cell in doc.tables[0].rows[-1].cells))

    def test_right_table_options_measure_the_text_cell_width(self):
        options='<div class="options">'+''.join('<div>'+label+'. ∠ABC＝∠DEF＝90°</div>' for label in 'ABCD')+'</div>'
        doc,_=self.export('<div class="print-layout-right"><div class="print-text"><p>选择条件。</p>'+options+'</div>'+self.figure(600,'示意图',70)+'</div>')
        left=doc.tables[0].cell(0,0)
        option_rows=[p for p in left.paragraphs if any(label+'.' in p.text for label in 'ABCD')]
        self.assertEqual(len(option_rows),2)
        self.assertTrue(all(len(p.paragraph_format.tab_stops)==1 for p in option_rows))
        self.assertTrue(all(p.paragraph_format.tab_stops[0].position<Mm(60) for p in option_rows))

    def test_consecutive_solution_tables_cannot_merge_into_one_pagination_unit(self):
        path=self.root/'consecutive-solutions.docx'
        questions=[{'question_type':'解答题','answer_space':0,
            'stem_html':'<div class="print-layout-right"><div class="print-text"><p>独立题目。</p></div>'+self.figure(600,'示意图')+'</div>'} for _ in range(3)]
        export_questions(questions,'docx',False,path,self.root,'验收')
        doc=Document(path)
        self.assertEqual(len(doc.tables),3)
        for table in doc.tables:
            following=table._tbl.getnext()
            self.assertEqual(following.tag,qn('w:p'))
            self.assertFalse(following.xpath('./w:pPr/w:keepNext[@w:val="1"]'))
        self.assertEqual(sum(p.text==' ' for p in doc.paragraphs),0)

    def test_chinese_sentence_punctuation_is_preserved(self):
        doc,_=self.export('<p>条件完整。若满足题意，请证明。</p>')
        self.assertIn('条件完整。若满足题意，请证明。',''.join(p.text for p in doc.paragraphs))


if __name__=='__main__':unittest.main()
