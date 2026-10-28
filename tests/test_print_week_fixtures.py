"""Real reviewed week 5/6/7 prose and geometry; synthetic pixels keep tests portable."""
import copy,json,re,tempfile,unittest
from pathlib import Path
import pymupdf
from PIL import Image,ImageDraw
from docx import Document
from backend.exports import Node,TreeParser,export_questions
from backend.print_content import prepare_print_questions
from backend.question_content import content_from_pages


class PrintWeekFixturesTests(unittest.TestCase):
    def test_reviewed_weeks_use_one_body_and_auto_hints_through_both_exporters(self):
        fixture=json.loads((Path(__file__).parent/'fixtures/print_weeks.json').read_text(encoding='utf-8'))
        def plain(node):
            if isinstance(node,str):return node
            if set(node.attrs.get('class','').split()) & {'figure-group','figure-caption'}:return ''
            return ''.join(plain(c) for c in node.children)
        def compact(value):return re.sub(r'\s+','',value).translate(str.maketrans('＋－＝','+−='))
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            for name,size in fixture['image_sizes'].items():
                image=Image.new('RGB',size,'white');draw=ImageDraw.Draw(image)
                draw.line((0,0,size[0]-1,size[1]-1),fill='black',width=2)
                image.save(root/name,format='PNG')
            for week,sources in fixture['weeks'].items():
                with self.subTest(week=week):
                    before=copy.deepcopy(sources)
                    questions=[]
                    for q in sources:
                        self.assertNotIn('html',q['print_layout']);self.assertNotIn('layout',q['print_layout'])
                        self.assertTrue(all('width_mm' not in f for f in q['print_layout']['figures']))
                        questions.append(dict(content_from_pages(q),id=q['id'],question_type=q['question_type']))
                    prepared,_=prepare_print_questions(questions,root)
                    expected_images=0
                    for source,out in zip(sources,prepared):
                        expected=compact(''.join(plain(TreeParser(p['html']).root) for p in source['pages']))
                        tree=TreeParser(out['stem_html']).root
                        self.assertEqual(expected,compact(plain(tree)))
                        expected_images+=out['stem_html'].count('<img ')
                        if source['question_type'] in {'解答题','综合题'}:
                            self.assertNotRegex(out['stem_html'],r'class="figure-caption">第\d+题')
                    for fmt in ('docx','pdf'):export_questions(questions,fmt,False,root/(week+'.'+fmt),root)
                    word=Document(root/(week+'.docx'))
                    self.assertEqual(len(word._element.xpath('.//w:drawing')),expected_images)
                    if week=='5':self.assertTrue(any(len(t.rows[0].cells)==4 for t in word.tables))
                    with pymupdf.open(root/(week+'.pdf')) as pdf:
                        self.assertEqual(sum(len(p.get_image_info()) for p in pdf),expected_images)
                        text=''.join(p.get_text() for p in pdf)
                        for n in range(1,len(sources)+1):self.assertIn(f'第 {n} 题',text)
                    self.assertEqual(sources,before)
