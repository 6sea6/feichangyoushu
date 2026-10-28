import copy
import json
import re
import tempfile
import unittest
from pathlib import Path

from bs4 import BeautifulSoup
from backend.course_catalog import plan_columns
from backend.course_html import export_course_html


class CourseCatalogTests(unittest.TestCase):
    def questions(self, prefix='a', count=8):
        result=[]
        for i in range(count):
            path=[dict(id=prefix+'course',title='练习',kind='course'),dict(id=prefix+'chapter',title='章节',kind='chapter'),
                  dict(id=prefix+'lesson',title='课时',kind='lesson'),dict(id=prefix+'basic',title='基础题',kind='section'),
                  dict(id=prefix+'detail'+str(i//3),title='知识点'+str(i//3+1),kind='section')]
            result.append(dict(id=prefix+str(i),number=str(i+1),catalog_path=path,
                               course_layout=[dict(id=prefix+str(i)+'p',html='<p>正文</p>',figures=[],layout='text')]))
        return result

    def export(self, questions):
        with tempfile.TemporaryDirectory() as directory:
            path=Path(directory)/'test.html'
            export_course_html(questions,False,path,Path(directory),'验收')
            source=path.read_text(encoding='utf-8')
        return json.loads(re.search(r'id="course-data">(.*?)</script>',source,re.S)[1]), {
            key:BeautifulSoup(json.loads(value),'html.parser') for key,value in re.findall(r'id="packed-page-([^"]+)">(.*?)</script>',source,re.S)}

    def test_nested_sections_are_inline_and_question_parent_is_directory(self):
        questions=self.questions();before=copy.deepcopy(questions)
        data,pages=self.export(questions)
        from backend.runtime_revision import LOADED_SOURCE_REVISION
        self.assertEqual(data['generator_revision'],LOADED_SOURCE_REVISION)
        lessons=[(key,soup) for key,soup in pages.items() if data['pages'][key]['kind']=='lesson']
        self.assertTrue(lessons)
        links=[link for _,page in lessons for link in page.select('.column .links [data-jump]')]
        self.assertEqual([link.text for link in links],[str(i) for i in range(1,9)])
        for key,page in lessons:
            self.assertFalse(page.select('.card'))
            self.assertEqual(page.select_one('.eyebrow').text,'章节')
            self.assertEqual(page.select_one('.subtitle').text,'点击题号进入题目')
            for link in page.select('.column .links [data-jump]'):
                target=link['data-jump']
                self.assertEqual(data['pages'][target]['kind'],'question')
                self.assertEqual(data['pages'][target]['parent'],key)
        self.assertEqual(questions,before)

    def test_renamed_identifiers_do_not_change_columns_or_page_count(self):
        signatures=[]
        for prefix in ['original-','renamed-']:
            data,pages=self.export(self.questions(prefix,31))
            signatures.append([[p.text for p in page.select('.column h2,.catalog-subheading,.column .links button')]
                               for key,page in pages.items() if data['pages'][key]['kind']=='lesson'])
        self.assertEqual(signatures[0],signatures[1])
        self.assertGreater(len(signatures[0]),1)

    def test_sources_filter_same_page_with_no_knowledge_point_pages(self):
        questions=self.questions(count=4)
        for i,q in enumerate(questions):q['catalog_source']=dict(id='old' if i<2 else 'new',title='原有练习' if i<2 else '补充练习')
        data,pages=self.export(questions)
        lessons=[s for key,s in pages.items() if data['pages'][key]['kind']=='lesson']
        self.assertEqual(len(lessons),2)
        for page in lessons:
            self.assertEqual(len(page.select('.source-tabs button')),2)
            self.assertEqual(len(page.select('.column .links button')),2)
            self.assertFalse(page.select('.card'))

    def test_long_titles_and_many_questions_keep_every_question_once(self):
        qs=self.questions(count=23)
        child=dict(id='any',title='较长栏目名称用于检查通用分页规则',kind='section',questions=qs,children={})
        node=dict(title='长标题课时',context='章',questions=[],children={'any':child})
        pages,height=plan_columns(node,True)
        actual=[q['id'] for page in pages for col in page for b in col['blocks'] for q in b['questions']]
        self.assertEqual(actual,[q['id'] for q in qs])
        self.assertLess(height,464)
        self.assertTrue(all(len(page)<=5 for page in pages))

    def test_overflow_columns_repeat_source_title_without_generated_suffix(self):
        for prefix in ('first-', 'renamed-'):
            for heading in ('较长栏目名称用于检查分栏', '原稿已有（续）字样', '目录栏目（续）', '目录栏目 (续) '):
                questions=self.questions(prefix,31)
                for q in questions:
                    q['catalog_path']=q['catalog_path'][:4]
                    q['catalog_path'][-1]['title']=heading
                before=copy.deepcopy(questions)
                data,pages=self.export(questions)
                directories=[p for key,p in pages.items() if data['pages'][key]['kind']=='lesson']
                titles=[h.text for page in directories for h in page.select('.column h2')]
                self.assertGreater(len(titles),1)
                expected=re.sub(r'\s*[（(]续[）)]\s*$', '', heading)
                self.assertEqual(set(titles),{expected})
                self.assertEqual([b.text for page in directories for b in page.select('.links button')],
                                 [str(i) for i in range(1,32)])
                self.assertEqual(questions,before)

    def test_flat_and_deep_sources_use_identical_lesson_headers(self):
        original=self.questions('same-',4);supplement=self.questions('same-',4)
        for q in original:
            q['catalog_path']=q['catalog_path'][:4]
            q['catalog_source']=dict(id='original',title='原资料')
        for i,q in enumerate(supplement):
            q['id']='supplement-'+str(i);q['course_layout'][0]['id']='supplement-page-'+str(i)
            q['catalog_source']=dict(id='supplement',title='补充资料')
            q['catalog_path'].insert(3,dict(id='topic',title='专题',kind='topic'))
        data,pages=self.export(original+supplement)
        lessons=[page for key,page in pages.items() if data['pages'][key]['kind']=='lesson']
        self.assertEqual(len(lessons),2)
        self.assertEqual(str(lessons[0].select_one('.dir-head')),str(lessons[1].select_one('.dir-head')))
        self.assertTrue(all(page.section['class']==['slide','directory'] for page in lessons))
        self.assertTrue(all(not page.select('.card') for page in lessons))

    def test_explicit_long_labels_are_budgeted_before_rendering(self):
        questions=self.questions(count=20)
        node=dict(title='课时',context='章',questions=[],children={'section':dict(title='栏目',questions=questions,children={})})
        short,_=plan_columns(node,True)
        for q in questions:q['number']='不同条件下的变式题组'
        long,_=plan_columns(node,True)
        largest=lambda pages:max(sum(len(b['questions']) for b in col['blocks']) for page in pages for col in page)
        self.assertLess(largest(long),largest(short))

    def test_legacy_source_numbers_survive_other_lessons_and_reordering(self):
        questions=self.questions(count=4)
        for i,q in enumerate(questions):
            q.pop('number');q['title']='栏目 · '+str([1,2,11,17][i])
        unrelated=self.questions('other-',30)
        for selected in [unrelated+questions,questions[::-1]]:
            data,pages=self.export(selected)
            links=[link for key,page in pages.items() if data['pages'][key]['kind']=='lesson'
                   for link in page.select('.column .links button') if link['data-jump'] in {q['course_layout'][0]['id'] for q in questions}]
            self.assertEqual({link['data-jump']:link.text for link in links},{q['course_layout'][0]['id']:q['title'].split(' · ')[-1] for q in questions})

    def test_missing_numbers_fall_back_per_nearest_structure_and_source(self):
        questions=self.questions(count=6)
        for q in questions:q.pop('number')
        before=copy.deepcopy(questions);data,pages=self.export(questions)
        links=[link.text for key,page in pages.items() if data['pages'][key]['kind']=='lesson' for link in page.select('.column .links button')]
        self.assertEqual(links,['1','2','3','1','2','3'])
        self.assertEqual(questions,before)
        same_leaf=self.questions(count=4)
        for i,q in enumerate(same_leaf):
            q.pop('number');q['catalog_path']=q['catalog_path'][:4]
            q['catalog_source']=dict(id='source-a' if i<2 else 'source-b',title='资料甲' if i<2 else '资料乙')
        data,pages=self.export(same_leaf)
        links=[link.text for key,page in pages.items() if data['pages'][key]['kind']=='lesson' for link in page.select('.column .links button')]
        self.assertEqual(links,['1','2','1','2'])

    def test_single_or_filtered_source_has_no_source_bar_or_label(self):
        questions=self.questions(count=4)
        for q in questions:q['catalog_source']=dict(id='one-source',title='唯一资料')
        data,pages=self.export(questions)
        for key,page in pages.items():
            if data['pages'][key]['kind']=='lesson':
                self.assertFalse(page.select('.source-tabs'))
                self.assertNotIn('资料来源',page.get_text())
        for q in questions[2:]:q['catalog_source']=dict(id='second',title='另一资料')
        data,pages=self.export(questions[2:])
        self.assertTrue(all(not page.select('.source-tabs') for key,page in pages.items() if data['pages'][key]['kind']=='lesson'))

    def test_number_metadata_and_wrapped_numbers_take_precedence(self):
        from backend.course_catalog import label
        self.assertEqual(label(dict(number='7',title='栏目 · 18')),'7')
        self.assertEqual(label(dict(number='第 7 题')),'7')
        self.assertEqual(label(dict(number='例1')),'例1')
        self.assertEqual(label(dict(number=0)),'0')
