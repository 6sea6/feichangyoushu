import copy,json,re,tempfile,unittest
from pathlib import Path
from PIL import Image
from bs4 import BeautifulSoup
from backend.course_html import export_course_html

class CourseFigureFitTests(unittest.TestCase):
    def render(self,count,role='diagram',manual=False,height=None):
        figures=[dict(id='f'+str(i),src='/assets/test.png') for i in range(count)]
        if manual:figures[0]['placement']=dict(x=600,y=350,width=360)
        q=dict(id='sample',number='1',title='测试',course_layout=[dict(id='p',html='<p>正文</p>',layout='bottom',figures=figures)],print_layout=dict(figures=[dict(id=f['id'],complexity='standard',role=role) for f in figures]))
        if height is not None:q['classroom_layout']={'figure_height':height}
        before=copy.deepcopy(q)
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);Image.new('RGB',(100,100),'white').save(root/'test.png')
            export_course_html([q],False,root/'test.html',root,'测试')
            source=(root/'test.html').read_text(encoding='utf-8')
        self.assertEqual(q,before)
        pages=[BeautifulSoup(json.loads(v),'html.parser') for _,v in re.findall(r'id="packed-page-([^"]+)">(.*?)</script>',source,re.S)]
        return [g for p in pages for g in p.select('.figure-group')]

    def test_only_composite_or_small_row_has_mild_fit_permission(self):
        self.assertEqual(self.render(1)[0]['data-auto-min-scale'],'1')
        self.assertEqual(self.render(1,'composite')[0]['data-auto-min-scale'],'0.85')
        row=self.render(2)
        self.assertTrue(all(g['data-auto-min-scale']=='0.85' and g['data-auto-width']=='380.00' for g in row))
        self.assertNotEqual(row[0]['data-auto-center'],row[1]['data-auto-center'])

    def test_previous_default_uses_360_but_custom_size_is_preserved(self):
        self.assertEqual(self.render(1,height=400)[0]['data-auto-width'],'380.00')
        self.assertEqual(self.render(1,height=300)[0]['data-auto-width'],'320.00')

    def test_manual_and_existing_multirow_keep_their_layout(self):
        self.assertNotIn('data-auto-position',self.render(1,manual=True)[0].attrs)
        self.assertTrue(all('data-auto-position' not in g.attrs for g in self.render(5)))
