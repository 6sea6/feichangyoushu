import copy, io, json, os, tempfile, unittest, uuid, zipfile
from pathlib import Path

sandbox = tempfile.TemporaryDirectory(prefix='math-package-tests-')
os.environ['MATH_BANK_DATA_DIR'] = sandbox.name
from fastapi.testclient import TestClient
from backend.main import app
from backend import storage as s, package_import
from backend.course_package import body_html, read_package, asset_kind, build_package
client = TestClient(app)


def packed(document):
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, 'w') as archive:
        archive.writestr('manifest.json', json.dumps(document, ensure_ascii=False))
    return stream.getvalue()


class PackageTests(unittest.TestCase):
    def setUp(self):
        course = 'test-' + uuid.uuid4().hex
        self.doc = {'format':'math-bank-course','version':2,'originals':[],'course':{'id':course,'title':'测试原目录','revision':1},
                    'chapters':[{'id':'chapter','title':'章','lessons':[{'id':'lesson','title':'课时','sections':[{'id':'section','title':'栏目','question_ids':['q1','q2']}]}]}],
                    'questions':[{'id':key,'title':'题'+key,'number':str(index),'pages':[{'id':key+'-p1','html':'<p>计算 x+1 ≤ 3，∠A=60°</p>','layout':'text','figures':[]}], 'answer_html':'<p>原答案</p>', 'answer_reviewed':False} for index,key in enumerate(('q1','q2'),1)],'assets':[]}
        self.result = self.apply_doc(self.doc)
        self.ids = self.result['question_ids']

    def preview(self, document):
        return client.post('/api/packages/preview', files={'file':('course.zip',packed(document),'application/zip')})

    def apply_doc(self, document, selected=()):
        response=self.preview(document);self.assertEqual(response.status_code,200,response.text)
        response=client.post('/api/packages/apply',json={'preview_id':response.json()['preview_id'],'use_incoming':list(selected)})
        self.assertEqual(response.status_code,200,response.text)
        return response.json()

    def q(self,index=0):return client.get('/api/questions/'+str(self.ids[index])).json()
    def edit(self,patch,index=0):
        response=client.patch('/api/questions/'+str(self.ids[index]),json=patch)
        self.assertEqual(response.status_code,200,response.text)
        return response.json()
    def v2(self):
        result=copy.deepcopy(self.doc);result['course']['revision']=2;return result

    def test_preview_stable_ids_versions_and_no_deletion(self):
        before=client.get('/api/meta').json()['counts']['questions']
        self.assertEqual(self.preview(self.doc).json()['counts']['unchanged'],2)
        self.assertEqual(client.get('/api/meta').json()['counts']['questions'],before)
        self.assertEqual(self.apply_doc(self.doc)['question_ids'],self.ids)
        changed=self.v2();changed['questions'].pop();changed['chapters'][0]['lessons'][0]['sections'][0]['question_ids'].pop()
        self.apply_doc(changed)
        self.assertEqual(self.preview(self.doc).status_code,409)
        changed['questions'][0]['title']='同版本不同内容'
        self.assertEqual(self.preview(changed).status_code,409)
        self.assertEqual(self.q(1)['source_question_id'],'q2')
        tree=client.get('/api/catalog').json()
        root=next(v for v in tree['sources'] if v['id']=='course:'+self.doc['course']['id'])
        self.assertEqual(root['question_ids'],self.ids)
        source=root['children'][0]['children'][0]['children'][0]
        self.assertEqual(source['kind'],'source')
        self.assertEqual(source['children'][0]['kind'],'section')

    def test_upload_preview_returns_structure_without_changing_stored_rows(self):
        with s.connect() as connection:
            before = [dict(row) for row in connection.execute('SELECT * FROM questions ORDER BY id')]
        incoming=self.v2();incoming['chapters'][0]['lessons'][0]['title']='课时新名称'
        result=self.preview(incoming).json()
        self.assertIn('structure',result)
        structure=result['structure']
        self.assertEqual(structure['before_questions'],structure['after_questions'])
        self.assertEqual(structure['counts']['renamed'],1)
        self.assertEqual(structure['moves'][0]['questions'],2)
        self.assertEqual(result['changes'][0]['path'],['测试原目录','章','课时新名称','栏目'])
        with s.connect() as connection:
            after = [dict(row) for row in connection.execute('SELECT * FROM questions ORDER BY id')]
        self.assertEqual(before,after)

    def test_logical_catalog_merges_existing_identity_and_preserves_package_ids(self):
        from backend.catalog_structure import FIGURE_DEFAULTS, navigation_path
        course=package_import.legacy_catalog()['sources'][0]
        chapter=course['chapters'][0];lesson=chapter['lessons'][0]
        prior=copy.deepcopy(self.q());prior.pop('id');prior['source_key']=lesson['source_keys'][0]
        prior.pop('catalog_path');prior.pop('course_id');prior.pop('catalog_source')
        prior['title']='原栏目 · 1'
        old=s.put('questions',prior,source_key=prior['source_key'])
        path=[{'id':n['id'],'title':n['title'],'kind':kind} for n,kind in
              ((course,'course'),(chapter,'chapter'),(lesson,'lesson'))]
        path += [{'id':'basic','title':'基础题','kind':'section'},{'id':'point','title':'知识点','kind':'section'}]
        self.edit({'notes':'保留本地笔记'})
        incoming=self.v2();incoming['course']['catalog']={'source':{'id':'supplement','title':'补充练习'},'paths':{'section':path}}
        incoming['course']['classroom']=FIGURE_DEFAULTS
        baseline=copy.deepcopy(incoming['questions'])
        result=self.apply_doc(incoming)
        self.assertEqual(result['question_ids'],self.ids)
        self.assertEqual(self.q()['notes'],'保留本地笔记')
        self.assertEqual(self.q()['catalog_path'],path)
        self.assertEqual(self.q()['classroom_layout'],FIGURE_DEFAULTS)
        self.assertEqual(incoming['questions'],baseline)
        tree=client.get('/api/catalog').json()
        root=next(n for n in tree['sources'] if n['id']=='course:'+course['id'])
        target=root['children'][0]['children'][0]
        self.assertEqual(set(target['question_ids']),{old['id'],*self.ids})
        self.assertEqual({source['title'] for source in target['sources']},{'原有练习','补充练习'})
        self.assertEqual({node['title']:len(node['question_ids']) for node in target['children']},{'原有练习':1,'补充练习':2})
        self.assertTrue(all(node['kind']=='source' for node in target['children']))
        self.assertEqual(navigation_path(s.get('questions',old['id']))[:3],path[:3])
        self.assertEqual(self.preview(incoming).json()['counts']['unchanged'],2)

    def test_catalog_and_classroom_metadata_rejects_partial_or_unsafe_values(self):
        from backend.catalog_structure import FIGURE_DEFAULTS
        for catalog in ({'source':{'id':'a','title':'来源'},'paths':{}},
                        {'source':{'id':'a','title':'来源'},'paths':{'section':['bad']}}):
            incoming=self.v2();incoming['course']['catalog']=catalog
            self.assertEqual(self.preview(incoming).status_code,422)
        for value in (True, float('inf'), -1, 1000):
            incoming=self.v2();incoming['course']['classroom']={**FIGURE_DEFAULTS,'figure_height':value}
            self.assertEqual(self.preview(incoming).status_code,422)

    def test_title_only_incoming_preserves_local_body_and_learning_records(self):
        local=self.edit({'stem_html':'<p>本地更正的完整题干</p>','notes':'个人笔记'})
        mistake=client.post('/api/mistakes',json={'question_id':self.ids[0],'notes':'错因'}).json()
        basket=client.post('/api/baskets',json={'name':'旧题篮','question_ids':self.ids}).json()
        snapshot=client.post('/api/baskets/'+str(basket['id'])+'/snapshot').json()
        incoming=self.v2();incoming['questions'][0]['title']='新版标题'
        result=self.apply_doc(incoming)
        after=self.q();self.assertEqual(after['stem_html'],local['stem_html']);self.assertEqual(after['pages'],local['pages'])
        self.assertEqual(after['notes'],'个人笔记');self.assertEqual(after['title'],'新版标题')
        self.assertEqual(client.get('/api/mistakes/'+str(mistake['id'])).json()['notes'],'错因')
        self.assertEqual(client.get('/api/baskets/'+str(basket['id'])).json()['question_ids'],self.ids)
        self.assertEqual(client.get('/api/snapshots/'+str(snapshot['id'])).json()['questions'][0]['stem_html'],local['stem_html'])

    def test_conflict_default_pending_and_same_version_can_adopt(self):
        local=self.edit({'stem_html':'<p>本地正文</p>','notes':'仍保留'})
        incoming=self.v2();incoming['questions'][0]['pages'][0]['html']='<p>新版正文</p>'
        response=self.preview(incoming);self.assertEqual(response.json()['counts']['conflicts'],1)
        key=response.json()['changes'][0]['key']
        result=self.apply_doc(incoming);self.assertEqual(result['kept_local'],1)
        self.assertEqual(self.q()['stem_html'],local['stem_html']);self.assertIn('package_pending',self.q())
        self.assertEqual(self.preview(incoming).json()['counts']['conflicts'],1)
        self.apply_doc(incoming,[key]);self.assertIn('新版正文',self.q()['stem_html']);self.assertEqual(self.q()['notes'],'仍保留')
        self.assertNotIn('package_pending',self.q())
        self.assertEqual(self.preview(incoming).json()['counts']['unchanged'],2)

    def test_answer_and_review_merge_atomically(self):
        self.edit({'answer_reviewed':True})
        incoming=self.v2();incoming['questions'][0]['answer_html']='<p>新版答案</p>'
        response=self.preview(incoming);self.assertEqual(response.json()['counts']['conflicts'],1)
        self.apply_doc(incoming)
        self.assertEqual(self.q()['answer_html'],'<p>原答案</p>');self.assertTrue(self.q()['answer_reviewed'])
        self.apply_doc(incoming,[response.json()['changes'][0]['key']])
        self.assertEqual(self.q()['answer_html'],'<p>新版答案</p>');self.assertFalse(self.q()['answer_reviewed'])

    def test_only_body_changes_set_body_marker(self):
        self.assertFalse(self.edit({'notes': '补充笔记'}).get('body_edited', False))
        edited = self.edit({'stem_html': '<p>人工正文修订</p>'})
        self.assertTrue(edited['body_edited'])
        self.assertEqual(edited['pages'][0]['id'], edited['source_key'])
        self.assertTrue(self.edit({'notes': '后续笔记'})['body_edited'])
        page = dict(self.q(1)['pages'][0], html='<p>同一课堂页的新正文</p>')
        self.assertTrue(self.edit({'pages': [page]}, 1)['body_edited'])

    def test_stale_preview_and_invalid_inputs(self):
        incoming=self.v2();incoming['questions'][0]['title']='新版'
        response=self.preview(incoming).json();self.edit({'notes':'预览期间修改'})
        self.assertEqual(client.post('/api/packages/apply',json={'preview_id':response['preview_id']}).status_code,409)
        self.assertEqual(client.post('/api/packages/preview',files={'file':('bad.zip',b'bad')}).status_code,422)
        self.assertEqual(client.post('/api/packages/apply',json={'preview_id':'bad','use_incoming':[1]}).status_code,422)
        self.assertEqual(client.post('/api/catalog/export',json={'question_ids':[]}).status_code,410)
        self.assertEqual(client.post('/api/import/html',json={}).status_code,405)

    def test_retired_pdf_export_does_not_create_basket(self):
        before=client.get('/api/baskets').json()
        response=client.post('/api/catalog/export',json={'question_ids':self.ids[::-1]+self.ids,'format':'pdf'})
        self.assertEqual(response.status_code,410,response.text)
        self.assertIn('Rust',response.json()['detail'])
        self.assertEqual(client.get('/api/baskets').json(),before)

    def test_explicit_section_types_filter_and_preserve_local_edits(self):
        incoming=copy.deepcopy(self.doc);incoming['course']['id']='types-'+uuid.uuid4().hex
        incoming['questions']=[];sections=[]
        for kind,count in [('选择题',10),('填空题',7),('解答题',6)]:
            keys=[]
            for _ in range(count):
                key='type-q'+str(len(incoming['questions'])+1);keys.append(key)
                question=copy.deepcopy(self.doc['questions'][0]);question.update(id=key,title='第'+str(len(incoming['questions'])+1)+'题')
                question['pages'][0]['id']=key+'-p1';incoming['questions'].append(question)
            sections.append({'id':'s'+str(len(sections)), 'title':kind, 'question_ids':keys})
        incoming['chapters'][0]['lessons'][0]['sections']=sections
        ids=self.apply_doc(incoming)['question_ids']
        for kind,count in [('选择题',10),('填空题',7),('解答题',6)]:
            response=client.get('/api/questions',params={'group':incoming['course']['title'],'question_type':kind,'page_size':200}).json()
            self.assertEqual(len([q for q in response['items'] if q['id'] in ids]),count)
        first=client.get('/api/questions/'+str(ids[0])).json()
        first['question_type']='综合题';s.put('questions',first,first['id'])
        changed=copy.deepcopy(incoming);changed['course']['revision']=2;changed['questions'][0]['title']='新版标题'
        self.apply_doc(changed)
        self.assertEqual(client.get('/api/questions/'+str(ids[0])).json()['question_type'],'综合题')
        # Same-version reimport also upgrades records made before this field,
        # while a pre-existing explicit local type has no inferred replacement.
        old=client.get('/api/questions/'+str(ids[1])).json();old.pop('question_type');old['package_baseline'].pop('question_type');s.put('questions',old,old['id'])
        local=client.get('/api/questions/'+str(ids[2])).json();local['question_type']='综合题';local['package_baseline'].pop('question_type');s.put('questions',local,local['id'])
        self.apply_doc(changed)
        self.assertEqual(client.get('/api/questions/'+str(ids[1])).json()['question_type'],'选择题')
        self.assertEqual(client.get('/api/questions/'+str(ids[2])).json()['question_type'],'综合题')

    def test_math_symbols_survive_and_executable_markup_rejected(self):
        value='<p>−x² ≤ 3，∠ABC=60°，α∥β，a &lt; b</p><math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>'
        self.assertEqual(body_html(value),value)
        for html in ('<script>alert(1)</script>','<p onclick="bad()">题</p>','<p><img src="http://bad"></p>'):
            with self.assertRaises(ValueError):body_html(html)
        broken=copy.deepcopy(self.doc);broken['questions'][0]['pages'][0]['html']='<script>bad()</script>'
        self.assertEqual(self.preview(broken).status_code,422)

    def test_explicit_legacy_alias_reuses_integer_id_and_keeps_unknown_baseline(self):
        incoming=copy.deepcopy(self.doc);incoming['course']['id']='math-week7-weekend-20261015'
        incoming['questions']=incoming['questions'][:1];incoming['questions'][0]['id']='week7-q1'
        incoming['chapters'][0]['lessons'][0]['sections'][0]['question_ids']=['week7-q1']
        old=package_import.records(incoming)[0]
        for key in ('package_baseline','package_incoming_hash'):old.pop(key)
        old['source_key']=package_import.legacy_catalog()['aliases']['course:math-week7-weekend-20261015:week7-q1']
        old['stem_html']='<p>既有人工题干</p>';old['title']='既有人工标题';old['notes']='旧笔记'
        saved=s.put('questions',old,source_key=old['source_key'])
        p=self.preview(incoming).json();self.assertEqual(p['counts']['conflicts'],1)
        result=self.apply_doc(incoming);self.assertEqual(result['new'],0);self.assertEqual(result['question_ids'],[saved['id']])
        after=client.get('/api/questions/'+str(saved['id'])).json()
        self.assertEqual(after['stem_html'],old['stem_html']);self.assertEqual(after['title'],old['title']);self.assertEqual(after['notes'],'旧笔记')
        self.assertEqual(after['source_key'],old['source_key'])
        tree=client.get('/api/catalog').json();self.assertEqual(sum(saved['id'] in root['question_ids'] for root in tree['sources']),1)

    def test_image_container_detection_and_current_revision_approval(self):
        from PIL import Image, PngImagePlugin
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);candidate=root/'candidate.png';metadata=PngImagePlugin.PngInfo();metadata.add_text('c2pa','<svg><path/></svg>')
            Image.new('RGB',(20,30),'white').save(candidate,pnginfo=metadata)
            self.assertEqual(asset_kind(candidate.read_bytes()),'png')
            q=copy.deepcopy(self.doc['questions'][0]);q['pages'][0]['figures']=[{'id':'f1','asset_id':'a1','src':'candidate.png'}]
            source={'id':self.doc['course']['id'],'title':'制作测试','chapters':[{'id':'ch','title':'章','lessons':[{'id':'le','title':'课时','sections':[{'id':'se','title':'栏目','questions':[q]}]}]}]}
            manifest=root/'source.json';manifest.write_text(json.dumps(source,ensure_ascii=False),encoding='utf-8')
            record={'id':'a1','candidate':'candidate.png','candidateRevision':2,'userApproval':'approved','approvedRevision':1}
            assets=root/'assets.json';assets.write_text(json.dumps([record]),encoding='utf-8')
            with self.assertRaises(ValueError):build_package(manifest,assets,root/'course.zip')
            record.pop('approvedRevision');record['mergedRevision']=2;assets.write_text(json.dumps([record]),encoding='utf-8')
            build_package(manifest,assets,root/'course.zip')
            document,binaries=read_package(root/'course.zip')
            self.assertEqual(document['assets'][0]['approved_revision'],2)
            self.assertTrue(next(iter(binaries)).endswith('.webp'))

if __name__=='__main__':unittest.main()
