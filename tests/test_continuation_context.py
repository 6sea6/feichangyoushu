import copy
import unittest
from pathlib import Path
from bs4 import BeautifulSoup
from backend.course_package import compatibility_pages
from backend.print_content import prepare_print_questions


class ContinuationContextTests(unittest.TestCase):
    def prepare(self,pages,identity='sample'):
        question=dict(id=identity,course_layout=pages,pages=compatibility_pages(pages),question_type='填空题')
        before=copy.deepcopy(question)
        prepared,_=prepare_print_questions([question],Path('.'))
        self.assertEqual(question,before)
        return prepared[0]['stem_html']

    def test_exact_marked_inline_condition_and_table_print_once(self):
        condition='<span class="continuation-context">按<math><mi>a</mi></math>的次数降幂排列.</span>'
        table='<table class="continuation-context"><tr><td>1 2 1</td><td><math><msup><mi>x</mi><mn>2</mn></msup></math></td></tr></table>'
        pages=[dict(id='p1',html='<p>阅读规律：'+condition+'</p>'+table,figures=[]),
               dict(id='p2',html='<p>'+condition+'</p>'+table+'<p>求系数<span class="blank">____</span>.</p>',figures=[])]
        first=self.prepare(pages);renamed=self.prepare(pages,'other-identity')
        soup=BeautifulSoup(first,'html.parser')
        self.assertEqual(first,renamed)
        self.assertEqual(len(soup.select('table')),1)
        self.assertEqual(len(soup.select('span.continuation-context')),1)
        self.assertEqual(soup.text.count('求系数'),1)
        self.assertFalse(any(not p.text.strip() and not p.select('.blank') for p in soup.select('p')))

    def test_changed_context_and_unmarked_repetition_are_preserved(self):
        pages=[dict(id='p1',html='<p class="continuation-context">条件一</p><table><tr><td>1</td></tr></table>',figures=[]),
               dict(id='p2',html='<p class="continuation-context">条件二</p><table><tr><td>1</td></tr></table><p>求解.</p>',figures=[])]
        soup=BeautifulSoup(self.prepare(pages),'html.parser')
        self.assertIn('条件一',soup.text);self.assertIn('条件二',soup.text)
        self.assertEqual(len(soup.select('table')),2)

    def test_context_tracking_does_not_cross_question_boundaries(self):
        pages=[dict(id='p',html='<table class="continuation-context"><tr><td>规律</td></tr></table><p>应用.</p>',figures=[])]
        self.assertIn('规律',self.prepare(pages,'one'))
        self.assertIn('规律',self.prepare(pages,'two'))


if __name__=='__main__':unittest.main()
