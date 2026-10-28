"""Panel geometry is shared by paper/Word, metadata and legacy edited bodies."""
import copy,hashlib,tempfile,unittest
from pathlib import Path
from PIL import Image
from backend.figure_layout import resolve_print_size
from backend.exports import export_questions,TreeParser
from backend.print_content import prepare_print_questions
from backend.importer import sanitize
from backend.question_content import validate_question_content,content_from_pages

class CompositePrintTests(unittest.TestCase):
 def setUp(self):
    self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup);self.root=Path(self.temp.name)
    Image.new('RGB',(100,300),'#d4e6f2').save(self.root/'vertical.png')
 def test_reference_is_the_long_side_of_one_panel(self):
    for rows,cols in ((1,2),(2,1),(2,2),(2,3),(3,1)):
      for kind,ref in (('选择题',34),('解答题',40)):
        with self.subTest(rows=rows,cols=cols,kind=kind):
          self.assertEqual(resolve_print_size((100*cols,100*rows),kind,'composite',panel_grid={'rows':rows,'columns':cols}),(ref*cols,ref*rows))
    self.assertEqual(resolve_print_size((200,100),'解答题','composite',panel_grid={'rows':1,'columns':1}),(40,20))
    w,h=resolve_print_size((1600,100),'解答题','composite',panel_grid={'rows':1,'columns':16});self.assertEqual(w,175);self.assertAlmostEqual(w/h,16)
 def legacy(self):
    markup='<p>Observe the panels.</p><div class="figure-group"><img src="vertical.png" data-print-role="composite" data-print-complexity="standard" data-print-panel-rows="3" data-print-panel-columns="1"></div>'
    return {'id':'unrelated','question_type':'解答题','pages':[{'id':'page','html':markup}],'stem_html':markup,'body_edited':True}
 def test_legacy_metadata_survives_editing_and_identity_changes(self):
    q=self.legacy();before=copy.deepcopy(q);validate_question_content(q)
    body=prepare_print_questions([q],self.root)[0][0]['stem_html'];self.assertIn('data-print-width-mm="40"',body)
    q.update(id='new-id',source_question_id='different');self.assertEqual(body,prepare_print_questions([q],self.root)[0][0]['stem_html']);self.assertEqual(before['pages'],q['pages'])
    # Imported HTML retains metadata independently of managed course_layout.
    cleaned=sanitize('<div data-print-role="composite" data-print-panel-rows="2" data-print-panel-columns="3" data-print-complexity="standard">x</div>')
    self.assertIn('data-print-panel-columns="3"',cleaned)
    invalid=copy.deepcopy(q);invalid['pages'][0]['html']=invalid['pages'][0]['html'].replace('rows="3"','rows="0"')
    with self.assertRaisesRegex(ValueError,'panel_grid'):validate_question_content(invalid)
 def test_options_use_whole_option_size_despite_panel_hints(self):
    self.assertEqual(resolve_print_size((100,300),'选择题','option',panel_grid={'rows':3,'columns':1}),(11.333333,34))
 def test_new_maker_requires_panels_without_rejecting_legacy(self):
    from backend.course_package import validate_print_layout
    plan={'figures':[{'id':'f','role':'composite','complexity':'standard'}]};pages=[{'figures':[{'id':'f'}]}]
    validate_print_layout(plan,pages)
    with self.assertRaisesRegex(ValueError,'缺少panel_grid'):validate_print_layout(plan,pages,require_panel_grid=True)
    plan['figures'][0]['panel_grid']={'rows':2,'columns':3};validate_print_layout(plan,pages,require_panel_grid=True)
    plan['figures'][0].update(role='flowchart',panel_grid={'rows':1,'columns':1});validate_print_layout(plan,pages,require_panel_grid=True)
    plan['figures'][0]['panel_grid']['rows']=2
    with self.assertRaisesRegex(ValueError,'流程节点'):validate_print_layout(plan,pages)
 def test_actual_word_and_pdf_preserve_tall_panel_stack(self):
    import pymupdf
    from docx import Document
    q=self.legacy();digest=hashlib.sha256((self.root/'vertical.png').read_bytes()).hexdigest()
    for fmt in ('docx','pdf'):
      path=self.root/('panels.'+fmt);export_questions([q],fmt,False,path,self.root)
      if fmt=='docx':
        e=Document(path)._element.xpath('.//wp:extent')[0];size=(int(e.get('cx'))/36000,int(e.get('cy'))/36000)
      else:
        with pymupdf.open(path) as d:
          b=next(i['bbox'] for p in d for i in p.get_image_info());size=((b[2]-b[0])*25.4/72,(b[3]-b[1])*25.4/72)
      self.assertAlmostEqual(size[0],40,delta=.3);self.assertAlmostEqual(size[1],120,delta=.3)
    self.assertEqual(digest,hashlib.sha256((self.root/'vertical.png').read_bytes()).hexdigest())
if __name__=='__main__':unittest.main()
