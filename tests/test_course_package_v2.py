"""V2 originals and print metadata use only an isolated test data directory."""
import copy
import gzip
import io
import json
import os
import tempfile
import unittest
import uuid
import zipfile
from pathlib import Path

sandbox = tempfile.TemporaryDirectory(prefix='math-package-v2-tests-')
os.environ['MATH_BANK_DATA_DIR'] = sandbox.name

import fitz
from PIL import Image, ImageCms
from backend import package_import, storage as s
from backend.course_package import build_package, final_asset, read_package, sha, validate_document
from backend.originals import find_original, read_original


def packed(document, binaries):
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, 'w', zipfile.ZIP_DEFLATED) as archive:
        archive.writestr('manifest.json', json.dumps(document))
        for name, raw in binaries.items(): archive.writestr(name, raw)
    return stream.getvalue()


class PackageV2Tests(unittest.TestCase):
    def test_composite_panel_grid_build_import_edit_and_backup_restore(self):
        from fastapi.testclient import TestClient
        from backend.main import app
        from backend.print_content import prepare_print_questions
        source=json.loads(self.manifest.read_text('utf-8'))
        source['chapters'][0]['lessons'][0]['sections'][0]['questions'][0]['print_layout']={
            'figures':[{'id':'f','role':'composite','complexity':'standard','panel_grid':{'rows':1,'columns':2}}]}
        self.manifest.write_text(json.dumps(source),'utf-8')
        build_package(self.manifest,self.approvals,self.package,require_figure_complexity=True,require_panel_grid=True)
        document,binaries=read_package(self.package)
        self.assertEqual({k:v for k,v in binaries.items() if k.startswith('assets/')},
                         {k:v for k,v in self.binaries.items() if k.startswith('assets/')})
        identity=self.apply(document,binaries)['question_ids'][0]
        q=s.get('questions',identity)
        self.assertEqual(q['print_layout']['figures'][0]['panel_grid'],{'rows':1,'columns':2})
        old=copy.deepcopy(q);old['print_layout']['figures'][0].pop('panel_grid')
        actual,_=prepare_print_questions([q],s.ASSETS);previous,_=prepare_print_questions([old],s.ASSETS)
        self.assertIn('data-print-panel-columns="2"',actual[0]['stem_html'])
        self.assertNotIn('data-print-panel-columns',previous[0]['stem_html'])
        client=TestClient(app)
        response=client.patch('/api/questions/'+str(identity),json={'print_layout':q['print_layout']})
        self.assertEqual(response.status_code,200,response.text)
        self.assertEqual(response.json()['print_layout']['figures'][0]['complexity'],'standard')
        backup=client.post('/api/backup').json();raw=client.get(backup['download_url']).content
        client.patch('/api/questions/'+str(identity),json={'print_layout':old['print_layout']})
        response=client.post('/api/restore',files={'file':('backup.zip',raw,'application/zip')})
        self.assertEqual(response.status_code,200,response.text)
        self.assertEqual(s.get('questions',identity)['print_layout'],q['print_layout'])

    def test_composite_panel_grid_rejects_invalid_counts_and_roles(self):
        for grid in ({},{'rows':0,'columns':2},{'rows':True,'columns':2},{'rows':1,'columns':2.5},
                     {'rows':1,'columns':17},{'rows':1,'columns':2,'extra':1}):
            document=copy.deepcopy(self.doc)
            document['questions'][0]['print_layout']['figures'][0].update(role='composite',panel_grid=grid)
            with self.subTest(grid=grid),self.assertRaisesRegex(ValueError,'panel_grid'):
                validate_document(document,self.binaries)
        document=copy.deepcopy(self.doc)
        document['questions'][0]['print_layout']['figures'][0]['panel_grid']={'rows':1,'columns':2}
        with self.assertRaisesRegex(ValueError,'panel_grid'):validate_document(document,self.binaries)

    def test_new_maker_checks_levels_and_package_retains_optional_metadata(self):
        before=self.package.read_bytes()
        with self.assertRaisesRegex(ValueError,'缺少复杂程度'):
            build_package(self.manifest,self.approvals,self.package,require_figure_complexity=True)
        self.assertEqual(self.package.read_bytes(),before)
        source=json.loads(self.manifest.read_text(encoding='utf-8'))
        for chapter in source['chapters']:
            for lesson in chapter['lessons']:
                for section in lesson['sections']:
                    for question in section['questions']:
                        question['print_layout']={'figures':[{'id':f['id'],'complexity':'complex'} for p in question['pages'] for f in p.get('figures',[])]}
        self.manifest.write_text(json.dumps(source),encoding='utf-8')
        build_package(self.manifest,self.approvals,self.package,require_figure_complexity=True)
        doc,binaries=read_package(self.package)
        self.assertTrue(all(f['complexity']=='complex' for q in doc['questions'] for f in q['print_layout']['figures']))
        saved=package_import.records(doc)[0]
        self.assertEqual(saved['print_layout']['figures'][0]['complexity'],'complex')
        self.assertEqual({k:v for k,v in binaries.items() if k.startswith('assets/')},
                         {k:v for k,v in self.binaries.items() if k.startswith('assets/')})
    def test_explicit_incoming_selection_can_correct_legacy_question_type(self):
        old=package_import.records(self.doc)[0]
        old.pop('package_baseline');old.pop('package_incoming_hash')
        old['question_type']='填空题';old['notes']='保留学习笔记'
        identity=s.put('questions',old,source_key=old['source_key'])['id']
        incoming=copy.deepcopy(self.doc);incoming['questions'][0]['question_type']='解答题'
        self.apply(incoming,selected=[old['source_key']])
        saved=s.get('questions',identity)
        self.assertEqual(saved['question_type'],'解答题');self.assertEqual(saved['notes'],'保留学习笔记')

    def test_preview_encodes_only_referenced_figures(self):
        from unittest.mock import patch
        import base64
        q=package_import.records(self.doc)[0]
        binaries={**self.binaries,'assets/'+('f'*64)+'.png':b'unused'}
        with patch('backend.package_import.base64.b64encode',wraps=base64.b64encode) as encode:
            result=package_import._preview_question(q,binaries)
        self.assertEqual(encode.call_count,1)
        self.assertIn('data:image/',result['stem_html'])
        self.assertNotIn('data:image/',q['stem_html'])

    def test_mathml_namespace_is_not_a_windows_path(self):
        document=copy.deepcopy(self.doc)
        document['questions'][0]['pages'][0]['html']='<p><math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</mi></math></p>'
        validate_document(document,self.binaries)
        for path in ('C:/maker/source.pdf', r'E:\maker\source.pdf', r'\\server\share\source.pdf'):
            document['questions'][0]['title']=path
            with self.assertRaisesRegex(ValueError,'本机绝对路径'):
                validate_document(document,self.binaries)

    def test_explicit_question_type_preserves_original_section(self):
        source=json.loads(self.manifest.read_text(encoding='utf-8'))
        section=source['chapters'][0]['lessons'][0]['sections'][0]
        section['title']='反馈训练'
        section['questions'][0]['question_type']='选择题'
        self.manifest.write_text(json.dumps(source),encoding='utf-8')
        build_package(self.manifest,self.approvals,self.package)
        document,binaries=read_package(self.package)
        self.assertEqual(document['questions'][0]['question_type'],'选择题')
        result=self.apply(document,binaries)
        q=s.get('questions',result['question_ids'][0])
        self.assertEqual(q['question_type'],'选择题')
        self.assertEqual(q['section'],'反馈训练')
        document['questions'][0]['question_type']='任意名称'
        with self.assertRaisesRegex(ValueError,'题型无效'):read_package(packed(document,binaries))

    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix='math-v2-maker-')
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        previous = {name: getattr(s, name) for name in ('DATA','ASSETS','EXPORTS','DB')}
        self.addCleanup(lambda: [setattr(s,name,value) for name,value in previous.items()])
        s.DATA = self.root / 'data'; s.ASSETS = s.DATA / 'assets'; s.EXPORTS = s.DATA / 'exports'; s.DB = s.DATA / 'bank.sqlite3'
        for folder in (s.DATA,s.ASSETS,s.EXPORTS): folder.mkdir(parents=True,exist_ok=True)
        s.init()
        document = fitz.open(); page = document.new_page(); page.insert_text((40, 40), 'Original PDF byte preservation')
        self.pdf = document.tobytes() + b'\n% original trailing bytes\n'; document.close()
        (self.root / 'source.pdf').write_bytes(self.pdf)
        image = Image.new('RGBA', (96, 64), (0, 0, 0, 0))
        for x in range(96):
            for y in range(64): image.putpixel((x, y), (x * 2, y * 3, 70, 255 if x > 10 else 0))
        profile = ImageCms.ImageCmsProfile(ImageCms.createProfile('sRGB')).tobytes()
        image.save(self.root / 'approved.png', icc_profile=profile)
        source = {'id': 'v2-' + uuid.uuid4().hex, 'title': '原PDF与题图测试',
                  'originals': [{'id': key, 'title': '原稿' + key, 'src': str(self.root / 'source.pdf'), 'lesson_ids': ['le']} for key in ('original1', 'original2')],
                  'chapters': [{'id': 'ch', 'title': '章', 'lessons': [{'id': 'le', 'title': '课时', 'sections': [{'id': 'se', 'title': '解答题', 'questions': [
                      {'id': 'q', 'title': '题', 'pages': [{'id': 'p', 'html': '<p>原条件。</p>', 'layout': 'bottom', 'figures': [
                          {'id': 'f', 'asset_id': 'a', 'src': 'approved.png'}]}],
                       'print_layout': {'html': '<p>连续打印正文。</p>', 'layout': 'right', 'figures': [{'id': 'f', 'width_mm': 48, 'role': 'diagram', 'repeat': False}]}}
                  ]}]}]}]}
        self.manifest = self.root / 'source.json'; self.manifest.write_text(json.dumps(source), encoding='utf-8')
        self.approvals = self.root / 'assets.json'
        self.approvals.write_text(json.dumps([{'id': 'a', 'candidate': 'approved.png', 'candidateRevision': 7, 'approvedRevision': 7, 'userApproval': 'approved'}]), encoding='utf-8')
        self.package = self.root / 'course.zip'; build_package(self.manifest, self.approvals, self.package)
        self.doc, self.binaries = read_package(self.package)

    def apply(self, doc=None, binaries=None, selected=()):
        preview = package_import.preview(packed(doc or self.doc, binaries or self.binaries))
        return package_import.apply(preview['preview_id'], selected, backup=lambda: 'isolated-test-backup')

    def test_short_figure_flow_is_validated_and_imported(self):
        document=copy.deepcopy(self.doc)
        document['questions'][0]['print_layout']['figure_flow']='question-right'
        checked,binaries=read_package(packed(document,self.binaries))
        self.assertEqual(checked['questions'][0]['print_layout']['figure_flow'],'question-right')
        result=self.apply(checked,binaries)
        self.assertEqual(s.get('questions',result['question_ids'][0])['print_layout']['figure_flow'],'question-right')
        checked['questions'][0]['print_layout']['figure_flow']=[]
        with self.assertRaisesRegex(ValueError,'图文排列'):
            read_package(packed(checked,binaries))

    def test_build_and_import_print_hints_without_duplicate_body_or_width(self):
        source=json.loads(self.manifest.read_text(encoding='utf-8'))
        q=source['chapters'][0]['lessons'][0]['sections'][0]['questions'][0]
        q['print_layout']={'figures':[{'id':'f','role':'grid'}]}
        self.manifest.write_text(json.dumps(source),encoding='utf-8')
        build_package(self.manifest,self.approvals,self.package)
        document,binaries=read_package(self.package)
        self.assertNotIn('html',document['questions'][0]['print_layout'])
        self.assertNotIn('width_mm',document['questions'][0]['print_layout']['figures'][0])
        identity=self.apply(document,binaries)['question_ids'][0]
        from backend.print_content import prepare_print_questions
        printed,_=prepare_print_questions([s.get('questions',identity)],s.ASSETS)
        html=printed[0]['stem_html']
        self.assertIn('原条件',html);self.assertNotIn('连续打印正文',html)
        self.assertIn('data-print-width-mm="44"',html)
        self.assertIn('print-layout-right',html);self.assertNotIn('figure-caption',html)

    def test_omitted_print_plan_and_empty_hints_use_program_defaults(self):
        from backend.print_content import prepare_print_questions
        for hints in (None,{}, {'layout':'auto'}):
            doc=copy.deepcopy(self.doc)
            if hints is None:doc['questions'][0].pop('print_layout')
            else:doc['questions'][0]['print_layout']=hints
            validate_document(doc,self.binaries)
            q=package_import.records(doc)[0]
            out,_=prepare_print_questions([q],Path('.'))
            self.assertIn('原条件',out[0]['stem_html'])
            self.assertIn('data-print-width-mm="40"',out[0]['stem_html'])

    def test_maker_preview_cli_does_not_initialize_a_question_bank(self):
        import subprocess,sys
        document=copy.deepcopy(self.doc);document['questions'][0]['print_layout']={}
        source=self.root/'preview-input.zip';source.write_bytes(packed(document,self.binaries))
        data=self.root/'must-not-be-created'
        completed=subprocess.run([sys.executable,'-m','backend.course_package','preview',str(source),'--output',str(self.root/'preview'),'--formats','docx','html'],
            cwd=Path(__file__).resolve().parents[1],env={**os.environ,'MATH_BANK_DATA_DIR':str(data)},capture_output=True,text=True,timeout=60)
        self.assertEqual(completed.returncode,0,completed.stderr)
        self.assertFalse(data.exists())
        self.assertTrue(completed.stdout.lstrip().startswith('{'),repr(completed.stdout))
        report=json.loads(completed.stdout)
        self.assertTrue(Path(report['exports']['docx']['file']).is_file())
        self.assertIn('原条件',Path(report['exports']['html']['file']).read_text(encoding='utf-8'))

    def test_originals_deduplicate_and_restore_exact_bytes(self):
        self.assertEqual(self.doc['version'], 2)
        originals = [name for name in self.binaries if name.startswith('originals/')]
        self.assertEqual(len(originals), 1)
        self.assertEqual(self.binaries[originals[0]], self.pdf)
        self.assertNotIn(str(self.root), json.dumps(self.doc))
        with zipfile.ZipFile(self.package) as archive:
            self.assertEqual(archive.getinfo(originals[0]).compress_type, zipfile.ZIP_DEFLATED)
        result = self.apply(); metadata = find_original(self.doc['course']['id'], 'original1')
        target = s.DATA / metadata['stored_file']
        self.assertEqual(read_original(metadata), self.pdf)
        self.assertEqual(gzip.decompress(target.read_bytes()), self.pdf)
        self.assertEqual(metadata['sha256'], sha(self.pdf)); self.assertEqual(metadata['size'], len(self.pdf))
        stored = target.read_bytes(); before = target.stat().st_mtime_ns
        self.assertEqual(self.apply()['question_ids'], result['question_ids'])
        self.assertEqual(target.stat().st_mtime_ns, before)
        self.assertEqual(target.read_bytes(), stored)
        root = next(item for item in package_import.catalog()['sources'] if item['id'] == 'course:' + self.doc['course']['id'])
        lesson = root['children'][0]['children'][0]
        self.assertEqual(len(lesson['originals']), 2)
        self.assertEqual(lesson['originals'][0]['download_url'], '/api/originals/' + self.doc['course']['id'] + '/original1')
        with self.assertRaises(ValueError): read_original({**metadata, 'size': metadata['size'] - 1})
        with self.assertRaises(ValueError): read_original({**metadata, 'stored_file': '../source.pdf'})

    def test_lossless_optimization_preserves_decoded_pixels_icc_and_approval(self):
        before = (self.root / 'approved.png').read_bytes()
        raw, kind = final_asset(before)
        self.assertLessEqual(len(raw), len(before)); self.assertIn(kind, ('png', 'webp'))
        with Image.open(io.BytesIO(before)) as original, Image.open(io.BytesIO(raw)) as result:
            self.assertEqual(original.size, result.size)
            self.assertEqual(original.convert('RGBA').tobytes(), result.convert('RGBA').tobytes())
            self.assertEqual(original.info['icc_profile'], result.info['icc_profile'])
        self.assertEqual(self.doc['assets'][0]['approved_revision'], 7)
        self.assertEqual((self.root / 'approved.png').read_bytes(), before)
        vector = b'<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0L2 2"/></svg>'
        self.assertEqual(final_asset(vector), (vector, 'svg'))

    def test_print_body_is_atomic_with_local_stem(self):
        identity = self.apply()['question_ids'][0]
        local = s.get('questions', identity); local['stem_html'] = '<p>本地编辑条件。</p>'; local['body_edited'] = True
        s.put('questions', local, identity)
        updated = copy.deepcopy(self.doc); updated['course']['revision'] = 2
        updated['questions'][0]['print_layout']['html'] = '<p>新版打印正文。</p>'
        preview = package_import.preview(packed(updated, self.binaries))
        self.assertEqual(preview['counts']['conflicts'], 1)
        package_import.apply(preview['preview_id'], backup=lambda: 'isolated')
        kept = s.get('questions', identity)
        self.assertEqual(kept['print_layout'], local['print_layout'])
        self.assertEqual(kept['stem_html'], local['stem_html'])
        key = preview['changes'][0]['key']
        self.apply(updated, selected=[key])
        adopted = s.get('questions', identity)
        self.assertIn('新版打印正文', adopted['print_layout']['html'])
        self.assertNotIn('本地编辑', adopted['stem_html'])

    def test_strict_v2_originals_and_print_references(self):
        for edit in (
            lambda doc: doc.update(version=1),
            lambda doc: doc['originals'][0].update(lesson_ids=['missing']),
            lambda doc: doc['originals'][0].update(file='originals/' + '0' * 64 + '.pdf'),
            lambda doc: doc['questions'][0]['print_layout'].update(html='<img src="x">'),
            lambda doc: doc['questions'][0]['print_layout']['figures'][0].update(id='foreign'),
            lambda doc: doc['questions'][0]['print_layout']['figures'][0].update(width_mm=0),
            lambda doc: doc['questions'][0]['print_layout']['figures'][0].update(width_mm=True),
        ):
            broken = copy.deepcopy(self.doc); edit(broken)
            with self.assertRaises(ValueError): validate_document(broken, self.binaries)
        name = self.doc['originals'][0]['file']; broken = {**self.binaries, name: self.pdf + b'changed'}
        with self.assertRaises(ValueError): validate_document(self.doc, broken)
        broken_doc = copy.deepcopy(self.doc); invalid = b'%PDF-1.7\ninvalid'
        name2 = 'originals/' + sha(invalid) + '.pdf'
        for original in broken_doc['originals']: original['file'] = name2
        binaries = {name: raw for name, raw in self.binaries.items() if name.startswith('assets/')}; binaries[name2] = invalid
        with self.assertRaises(ValueError): validate_document(broken_doc, binaries)


if __name__ == '__main__': unittest.main()
