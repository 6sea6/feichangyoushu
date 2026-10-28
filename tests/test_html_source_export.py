"""Original classroom pages and user edits have separate export semantics."""
import copy
import hashlib
import json
import os
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from backend.exports import _html_source_pages, export_questions


class OriginalHtmlExportTests(unittest.TestCase):
    def test_package_classroom_profile_changes_shared_anchor_without_changing_body(self):
        from bs4 import BeautifulSoup
        from backend.catalog_structure import FIGURE_DEFAULTS
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            (root/'diagram.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"/>',encoding='utf-8')
            q={'id':'generic','classroom_layout':{**FIGURE_DEFAULTS,'figure_height':360,'figure_top':320,'figure_text_gap':24},
               'course_layout':[{'id':'p','html':'<p>正文。</p>','layout':'bottom','figures':[{'id':'f','src':'/assets/diagram.svg'}]}]}
            baseline=copy.deepcopy(q);target=root/'out.html'
            export_questions([q],'html',False,target,root)
            source=target.read_text(encoding='utf-8');packed=json.loads(re.search(r'id="packed-page-p">(.*?)</script>',source,re.S)[1])
            figure=BeautifulSoup(packed,'html.parser').select_one('.figure-group')
            self.assertEqual(figure['style'],'left:760.00px;top:320.00px;width:560.00px')
            self.assertEqual(figure['data-auto-top'],'320');self.assertEqual(figure['data-text-gap'],'24')
            self.assertEqual(q,baseline)

    def test_editable_legacy_shell_is_flattened_and_diagram_gets_runtime_tools(self):
        from bs4 import BeautifulSoup
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            (root/'diagram.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"/>',encoding='utf-8')
            for identity in ('first','renamed'):
                q={'id':identity,'pages':[{'id':'p','html':'<div class="slide-head">旧标题</div><div class="qtext"><p>完整正文。</p></div><div class="figure-group"><img src="/assets/diagram.svg"></div>'}]}
                baseline=copy.deepcopy(q);target=root/'out.html'
                export_questions([q],'html',False,target,root)
                source=BeautifulSoup(target.read_text(encoding='utf-8'),'html.parser')
                records=[json.loads(n.string) for n in source.select('#packed-pages > script')]
                question=next(BeautifulSoup(r,'html.parser') for r in records if '完整正文。' in r)
                self.assertEqual(len(question.select('.qtext')),1)
                self.assertEqual(len(question.select('.slide-head')),1)
                self.assertIsNone(question.select_one('.qtext .figure-group'))
                self.assertEqual(len(question.select('.figure-group .fig-tools button')),3)
                self.assertEqual(question.select_one('.figure-group')['data-auto-position'],'lower-right')
                self.assertEqual(q,baseline)

    def test_single_diagram_uses_shared_400px_anchor_and_keeps_manual_placement(self):
        from bs4 import BeautifulSoup
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            (root/'diagram.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"/>',encoding='utf-8')
            for identity in ('first', 'renamed'):
                for placement in (None, {'x':300,'y':250,'width':450}):
                    f={'id':identity,'src':'/assets/diagram.svg'}
                    if placement:f['placement']=placement
                    q={'id':identity,'course_layout':[{'id':'p','html':'<p>作图。</p>','layout':'bottom','figures':[f]}]}
                    baseline=copy.deepcopy(q)
                    target=root/'out.html';export_questions([q],'html',False,target,root)
                    source=target.read_text(encoding='utf-8')
                    packed=json.loads(re.search(r'id="packed-page-p">(.*?)</script>',source,re.S)[1])
                    figure=BeautifulSoup(packed,'html.parser').select_one('.figure-group')
                    if placement:
                        self.assertNotIn('data-auto-position',figure.attrs)
                        self.assertEqual(figure['style'],'left:300.00px;top:250.00px;width:450.00px')
                    else:
                        self.assertEqual(figure['data-auto-position'],'lower-right')
                        self.assertEqual(figure['style'],'left:730.00px;top:350.00px;width:620.00px')
                        self.assertEqual(figure.img['width'],'300')
                        self.assertEqual(figure.img['height'],'200')
                    self.assertEqual(q,baseline)

    def test_independent_diagrams_have_separate_classroom_slots(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            (root/'diagram.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><path d="M0 0L300 200"/></svg>',encoding='utf-8')
            q={'id':1,'course_layout':[{'id':'p','html':'<p>分别作图。</p>','layout':'text','figures':[
                {'id':'f'+str(i),'src':'/assets/diagram.svg'} for i in range(3)]}]}
            target=root/'out.html';export_questions([q],'html',False,target,root)
            source=target.read_text(encoding='utf-8')
            packed=json.loads(re.search(r'id="packed-page-p">(.*?)</script>',source,re.S)[1])
            positions=[tuple(map(float,m)) for m in re.findall(r'style="left:([\d.]+)px;top:[\d.]+px;width:([\d.]+)px',packed)]
            self.assertEqual(len(positions),3)
            for (left,width),(next_left,_) in zip(positions,positions[1:]):self.assertLess(left+width,next_left)

    def setUp(self):
        self.source = '<div class="qtext"><p>原稿正文</p></div>'
        self.question = {'id': 10, 'source_key': 'fixture:q10', 'source_sha256': 'source-file',
                         'pages': [{'id': 'q10-p1', 'html': '<p>自动转录候选</p>'}],
                         'source_pages': [{'id': 'q10-p1', 'html': self.source}],
                         'stem_html': '<p>自动转录候选</p>', 'transcription_status': 'structured_candidate',
                         'transcription': {'method': 'svg-data-text-coordinate-v4'}, 'knowledge': ['不输出的知识点'],
                         'methods': ['不输出的方法'], 'difficulty': 3, 'lesson': '不输出的来源章节'}
        self.layouts = {'source_sha256': 'source-file', 'pages': {'fixture:q10::q10-p1': {
            'sha256': hashlib.sha256(self.source.encode()).hexdigest(), 'classes': [], 'styles': []}}}

    def test_original_current_and_verified_selection(self):
        with patch('backend.exports._source_layouts', return_value=self.layouts):
            self.assertIsNotNone(_html_source_pages(self.question))
            original = dict(self.question, pages=self.question['source_pages'], transcription_status='original_text')
            self.assertIsNotNone(_html_source_pages(original))
            for fields in ({'body_edited': True}, {'reviewed': True}, {'transcription_status': 'reviewed'},
                           {'pages': [{'id': 'fixture:q10', 'html': '<p>人工编辑</p>'}]},
                           {'source_sha256': 'another-course'},
                           {'source_pages': [{'id': 'q10-p1', 'html': '<p>另一版本原稿</p>'}]}):
                self.assertIsNone(_html_source_pages(dict(self.question, **fields)))

    def test_teacher_answer_is_separate_and_metadata_is_omitted(self):
        q = dict(self.question, answer_html='<p>已核验答案</p>', answer_reviewed=True, score=10)
        baseline = copy.deepcopy(q)
        with tempfile.TemporaryDirectory() as temporary, patch('backend.exports._source_layouts', return_value=self.layouts):
            target = Path(temporary) / 'teacher.html'
            export_questions([q], 'html', True, target, Path(temporary))
            html = target.read_text(encoding='utf-8')
            data = json.loads(re.search(r'id="course-data">(.*?)</script>', html, re.S)[1])
            ids = [key for key, page in data['pages'].items() if page['kind'] == 'question']
            self.assertEqual(len(ids), 2)
            pages = [json.loads(re.search(r'id="packed-page-' + re.escape(key) + r'">(.*?)</script>', html, re.S)[1]) for key in ids]
            self.assertIn('原稿正文', pages[0])
            self.assertNotIn('已核验答案', pages[0])
            self.assertIn('已核验答案', pages[1])
            self.assertIn('参考答案', pages[1])
            self.assertIn('第 1 题', pages[0])
            # The reference header retains the short lesson label; unrelated
            # knowledge and methods remain outside the teaching page.
            self.assertIn('不输出的来源章节',pages[0])
            self.assertTrue(all('不输出的知识点' not in page and '不输出的方法' not in page for page in pages))
            self.assertEqual(data['pages'][ids[0]]['next'], ids[1])
        self.assertEqual(q, baseline)

    def test_only_actual_body_or_pages_edits_set_body_marker(self):
        # Also safe when this test module is run by itself.
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        with patch.dict(os.environ, {'MATH_BANK_DATA_DIR': temporary.name}):
            from backend.main import normalized_question
        unchanged = normalized_question({'knowledge': ['新标签'], 'notes': '笔记'}, self.question)
        self.assertFalse(unchanged.get('body_edited', False))
        edited = normalized_question({'stem_html': '<p>人工正文修订</p>'}, self.question)
        self.assertTrue(edited['body_edited'])
        self.assertEqual(edited['pages'][0]['id'], self.question['source_key'])
        changed_pages = normalized_question({'pages': [{'id': 'q10-p1', 'html': '<p>人工同ID页修订</p>'}]}, self.question)
        self.assertTrue(changed_pages['body_edited'])
        self.assertTrue(normalized_question({'notes': '后续笔记'}, edited)['body_edited'])


if __name__ == '__main__':
    unittest.main()
