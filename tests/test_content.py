"""Local JSON exchange regression checks, using only fictional temporary data."""
import copy, json, os, tempfile, unittest
test_data = tempfile.TemporaryDirectory(prefix='math-content-dev-')
os.environ['MATH_BANK_DATA_DIR'] = test_data.name
from fastapi.testclient import TestClient
from backend.main import app
from backend import content_exchange as exchange
client = TestClient(app)

class ContentTests(unittest.TestCase):
    def setUp(self):
        exchange.PREVIEWS.clear()
        self.q = client.post('/api/questions', json={'title':'虚构回归题','stem_html':'<p>直角三角形两直角边为3和4，求斜边。</p>','answer_html':'<p>5</p>','answer_reviewed':True}).json()
        self.template = client.get('/api/content/template', params={'question_ids':self.q['id']}).json()

    def latest(self):
        return client.get('/api/questions/'+str(self.q['id'])).json()

    def preview(self, data):
        return client.post('/api/content/preview', files={'file':('filled.json',json.dumps(data,ensure_ascii=False).encode('utf-8'),'application/json')})

    def apply(self, p, answers=None):
        return client.post('/api/content/apply',json={'preview_id':p['preview_id'],'reviewed_ids':[q['id'] for q in p['questions']],'answer_reviewed_ids':answers or []})

    def test_unchanged_answer_keeps_existing_human_approval(self):
        self.template['questions'][0]['knowledge']=['勾股定理']
        p=self.preview(self.template)
        self.assertEqual(p.status_code,200,p.text)
        self.assertFalse(p.json()['questions'][0]['answer_changed'])
        self.assertEqual(self.latest(),self.q)
        r=self.apply(p.json());self.assertEqual(r.status_code,200,r.text)
        q=self.latest();self.assertTrue(q['answer_reviewed']);self.assertTrue(q['reviewed'])
        self.assertEqual(q['revision'],self.q['revision']+1)
        for field in ('id','source_key','stem_html','pages'):
            self.assertEqual(q[field],self.q[field])

    def test_changed_answer_needs_independent_confirmation(self):
        self.template['questions'][0]['answer_html']='<p>斜边 $\\sqrt{3^2+4^2}=5$。</p>'
        p=self.preview(self.template).json()
        self.assertTrue(p['questions'][0]['answer_changed'])
        self.assertIn('<math',p['questions'][0]['after']['answer_html'])
        self.assertEqual(self.apply(p).status_code,200)
        self.assertFalse(self.latest()['answer_reviewed'])
        fresh=client.get('/api/content/template',params={'question_ids':self.q['id']}).json()
        p=self.preview(fresh).json()
        self.assertEqual(self.apply(p,[self.q['id']]).status_code,200)
        self.assertTrue(self.latest()['answer_reviewed'])

    def test_bad_input_rejected_without_writes(self):
        for field,value in [('reviewed',True),('answer_reviewed',True),('pages',[]),('source_key','forged'),('expected_revision',False),('knowledge',[' 重复 ',' 重复 ']),('difficulty',True),('title',''),('answer_html','<svg><use href="https://bad.invalid"/></svg>')]:
            with self.subTest(field=field):
                data=copy.deepcopy(self.template);data['questions'][0][field]=value
                r=self.preview(data);self.assertEqual(r.status_code,422,r.text)
                self.assertIn('errors',r.json()['detail']);self.assertEqual(self.latest(),self.q)
        raw=b'{"format":"math-bank-content","version":1,"version":1,"questions":[]}'
        r=client.post('/api/content/preview',files={'file':('duplicate.json',raw)})
        self.assertEqual(r.status_code,422)
        self.assertEqual(self.latest(),self.q)

    def test_partial_patch_and_approval_validation(self):
        self.template['questions'][0]={k:v for k,v in self.template['questions'][0].items() if k in ('id','source_key','expected_revision')}
        self.template['questions'][0]['notes']='只提交备注'
        p=self.preview(self.template).json()
        for reviewed,answers in [([],[]),([self.q['id'],self.q['id']],[]),([True],[]),([self.q['id']],[999999])]:
            r=client.post('/api/content/apply',json={'preview_id':p['preview_id'],'reviewed_ids':reviewed,'answer_reviewed_ids':answers})
            self.assertEqual(r.status_code,422,r.text);self.assertEqual(self.latest(),self.q)
        self.assertEqual(self.apply(p).status_code,200)
        q=self.latest();self.assertEqual(q['answer_html'],self.q['answer_html']);self.assertTrue(q['answer_reviewed'])

    def test_expiry_replay_and_batch_conflict(self):
        p=self.preview(self.template).json();exchange.PREVIEWS[p['preview_id']]['expires']=0
        self.assertEqual(self.apply(p).status_code,409);self.assertEqual(self.latest(),self.q)
        p=self.preview(self.template).json();exchange.PREVIEWS.clear()
        self.assertEqual(self.apply(p).status_code,409)
        other=client.post('/api/questions',json={'title':'第二虚构题','stem_html':'<p>x+1=2，求x。</p>'}).json()
        template=client.get('/api/content/template',params={'question_ids':f"{self.q['id']},{other['id']}"}).json()
        for q in template['questions']:q['notes']='整个批次'
        p=self.preview(template).json()
        client.patch('/api/questions/'+str(other['id']),json={'notes':'并发修改'})
        r=self.apply(p);self.assertEqual(r.status_code,409,r.text);self.assertEqual(self.latest(),self.q)
        p=self.preview(self.template).json();self.assertEqual(self.apply(p).status_code,200)
        self.assertEqual(self.apply(p).status_code,409)

    def test_empty_answer_cannot_be_approved_and_provider_routes_absent(self):
        self.template['questions'][0]['answer_html']=''
        p=self.preview(self.template).json()
        self.assertEqual(self.apply(p,[self.q['id']]).status_code,422)
        self.assertEqual(self.latest(),self.q)
        self.assertFalse(any(r.path.startswith('/api/ai') for r in app.routes))
        self.assertEqual(client.get('/api/ai/config').status_code,404)
        self.assertEqual(client.post('/api/ai/tasks',json={}).status_code,405)

if __name__=='__main__':
    unittest.main(verbosity=2)
