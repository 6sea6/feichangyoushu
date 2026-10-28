"""Isolated end-to-end API contract checks; no model calls or source file mutation."""
import base64, hashlib, io, json, os, tempfile, time, unittest, zipfile
from pathlib import Path
from PIL import Image
test_data=tempfile.TemporaryDirectory()
os.environ['MATH_BANK_DATA_DIR']=test_data.name
from fastapi.testclient import TestClient
from backend.main import app
from backend.importer import asset_bytes, import_html, sanitize
client=TestClient(app)

class LocalTests(unittest.TestCase):
    def test_01_import_security_and_merge(self):
        out=io.BytesIO();Image.new('RGB',(40,20),'white').save(out,'PNG');data=out.getvalue()
        uri='data:;base64,'+base64.b64encode(data).decode()
        metadata={'id':'fixture','groups':[{'id':'g','title':'练习'}],'pages':{'dir':{'kind':'lesson','lesson':'l'},'q1-p1':{'question':'q1','group':'g','lesson':'l','sources':[{'file':'题目.pdf','page':1}]},'q1-p2':{'question':'q1','group':'g','lesson':'l'},'q2-p1':{'question':'q2','group':'g','lesson':'l'}}}
        source=Path(test_data.name)/'course.html'
        source.write_text('<script id="course-data" type="application/json">'+json.dumps(metadata)+'</script><section class="slide directory" id="dir"><h1>课时</h1></section>'+''.join('<section class="slide question" id="'+pid+'"><div class="slide-title">题目</div><p>x<sup>2</sup>=1</p><img src="'+uri+'"><div class="fig-tools"><button>删除</button></div><script>window.hacked=1</script></section>' for pid in ('q1-p1','q1-p2','q2-p1')),encoding='utf-8')
        result=import_html(source)
        self.assertEqual((result['inserted'],result['pages'],result['assets']),(2,3,1))
        self.assertEqual(import_html(source)['skipped'],2)
        q=next(q for q in client.get('/api/questions',params={'group':'练习','page_size':100}).json()['items'] if q['source_key']=='fixture:g:q1')
        self.assertEqual(len(q['pages']),2);self.assertEqual(q['lesson'],'课时')
        self.assertNotIn('window.hacked',q['stem_html']);self.assertNotIn('删除',q['stem_html'])
        self.assertEqual(asset_bytes(data),'.png')
        self.assertEqual(asset_bytes(b'<svg xmlns="http://www.w3.org/2000/svg"><defs/><use href="#a"/></svg>'),'.svg')
        with self.assertRaises(ValueError):asset_bytes(b'<svg><script>alert(1)</script></svg>')
        cleaned=sanitize('<p onclick="x()">ok<img src="https://bad/x"><iframe>bad</iframe><script>x</script></p>')
        self.assertEqual(cleaned,'<p>ok<img></p>')
    def test_02_edit_basket_snapshot_and_mistakes(self):
        a=client.post('/api/questions',json={'title':'例题A','stem_html':'<p>计算a+1</p>','knowledge':['整式'],'methods':['运算'],'answer_html':'<p>2</p>','answer_reviewed':True}).json()
        b=client.post('/api/questions',json={'title':'例题B','stem_html':'<p>计算b+2</p>','knowledge':['整式'],'methods':['运算'],'difficulty':4}).json()
        c=client.post('/api/questions',json={'title':'例题C','stem_html':'<p>证明</p>','knowledge':['几何'],'methods':['运算']}).json()
        rec=client.get('/api/recommendations',params={'question_id':a['id']}).json()
        self.assertIn(b['id'],[x['id'] for x in rec['items']]);self.assertNotIn(c['id'],[x['id'] for x in rec['items']])
        basket=client.post('/api/baskets',json={'name':'冻结练习','question_ids':[a['id'],b['id']],'settings':{'default_score':8,'answer_space':2}}).json()
        self.assertEqual(basket['items'][0]['score'],8)
        snap=client.post('/api/baskets/'+str(basket['id'])+'/snapshot').json()
        updated=client.patch('/api/questions/'+str(a['id']),json={'stem_html':'<p>已更新</p>','expected_revision':a['revision']})
        self.assertEqual(updated.status_code,200)
        self.assertEqual(client.patch('/api/questions/'+str(a['id']),json={'notes':'stale','expected_revision':a['revision']}).status_code,409)
        self.assertIn('a+1',client.get('/api/snapshots/'+str(snap['id'])).json()['questions'][0]['stem_html'])
        mistake=client.post('/api/mistakes',json={'question_id':a['id'],'cause':'运算错误'}).json()
        review=client.post('/api/mistakes/'+str(mistake['id'])+'/reviews',json={'note':'复习一次','status':'已掌握'}).json()
        self.assertEqual(len(review['review_records']),1);self.assertEqual(client.get('/api/mistakes/'+str(mistake['id'])).json()['status'],'已掌握')
    def test_03_local_backup_restore(self):
        self.assertFalse(any(route.path.startswith('/api/ai') for route in app.routes))
        backup=client.post('/api/backup').json();raw=client.get(backup['download_url']).content
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            self.assertFalse(any('private' in name or name.startswith('uploads/') for name in archive.namelist()))
            self.assertIn('bank.sqlite3',archive.namelist())
            self.assertTrue(any(name.startswith('assets/') for name in archive.namelist()))
        count=client.get('/api/questions').json()['total'];client.post('/api/questions',json={'stem_html':'<p>恢复后应消失</p>'})
        restored=client.post('/api/restore',files={'file':('backup.zip',raw,'application/zip')})
        self.assertEqual(restored.status_code,200,restored.text);self.assertEqual(client.get('/api/questions').json()['total'],count)
        bad=io.BytesIO()
        with zipfile.ZipFile(bad,'w') as archive:
            archive.writestr('manifest.json','{"format":"math-bank-backup"}');archive.writestr('bank.sqlite3',b'x');archive.writestr('../escape',b'bad')
        self.assertEqual(client.post('/api/restore',files={'file':('bad.zip',bad.getvalue())}).status_code,422)
        self.assertEqual(client.post('/api/backup',headers={'origin':'https://example.com'}).status_code,403)
    def test_04_formula_notation_is_rendered(self):
        response=client.post('/api/questions',json={'title':'公式','stem_html':r'<p>求 $\frac{1}{2}+x^2$ 的值。</p>','answer_html':r'<p>\(x^2\)</p>'})
        self.assertEqual(response.status_code,200,response.text)
        q=response.json()
        self.assertIn('<math',q['stem_html']);self.assertIn('<mfrac>',q['stem_html']);self.assertIn('<msup>',q['answer_html'])
        self.assertNotIn(r'$\frac',q['stem_html'])
    def test_06_search_question_id_and_text(self):
        target=client.post('/api/questions',json={'title':'编号搜索回归','stem_html':'<p>蜂鸟质量科学记数</p>','knowledge':['编号筛选回归']}).json()
        identity=target['id']
        decoy=client.post('/api/questions',json={'title':'文本搜索回归','stem_html':f'<p>编号文字 {identity} 蜂鸟质量</p>'}).json()
        for query in (str(identity),f'NO.{identity}',f'no. {identity}',f'#{identity}',f'  {identity}  '):
            result=client.get('/api/questions',params={'q':query}).json()
            self.assertEqual([x['id'] for x in result['items']],[identity],query)
        self.assertEqual(client.get('/api/questions',params={'q':'99999999'}).json()['total'],0)
        self.assertEqual(client.get('/api/questions',params={'q':str(identity),'knowledge':'编号筛选回归'}).json()['total'],1)
        self.assertEqual(client.get('/api/questions',params={'q':str(identity),'knowledge':'不匹配分类'}).json()['total'],0)
        self.assertEqual(client.get('/api/questions',params={'q':str(identity),'question_type':'选择题'}).json()['total'],0)
        self.assertEqual([x['id'] for x in client.get('/api/questions',params={'q':f'编号文字 {identity} 蜂鸟'}).json()['items']],[decoy['id']])
        self.assertEqual({x['id'] for x in client.get('/api/questions',params={'q':'蜂鸟质量'}).json()['items']},{identity,decoy['id']})
    def test_05_recommendations_deduplicate_before_limit(self):
        def create(stem,methods,difficulty=3):
            response=client.post('/api/questions',json={'stem_html':stem,'knowledge':['推荐去重回归'],'methods':methods,'difficulty':difficulty})
            self.assertEqual(response.status_code,200,response.text)
            return response.json()
        original=create('<p>回归原题：计算 x+1。</p>',['运算'])
        lower=create('<p>回归变式：计算 x+2。</p>',[],5)
        higher=create('<div>回归变式：计算 x+2。</div>',['运算'])
        clone=create('<div>回归原题：计算 x+1。</div>',['运算'])
        other=create('<p>回归另一变式：计算 x+3。</p>',[])
        result=client.get('/api/recommendations',params={'question_id':original['id'],'limit':2}).json()
        self.assertEqual([item['id'] for item in result['items']],[higher['id'],other['id']])
        self.assertEqual(result['total'],2)
        self.assertNotIn(lower['id'],[item['id'] for item in result['items']])
        self.assertNotIn(clone['id'],[item['id'] for item in result['items']])
        tied=create('<p>回归变式：计算 x+2。</p>',['运算'])
        limited=client.get('/api/recommendations',params={'question_id':original['id'],'limit':1}).json()
        self.assertEqual([item['id'] for item in limited['items']],[higher['id']])
        self.assertNotEqual(higher['id'],tied['id'])

if __name__=='__main__':unittest.main(verbosity=2)
