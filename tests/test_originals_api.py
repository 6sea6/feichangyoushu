"""Original-PDF API and backup coverage with synthetic, isolated fixtures only."""
import gzip
import hashlib
import io
import json
import os
import tempfile
import unittest
import zipfile
from xml.etree import ElementTree
from pathlib import Path

_import_sandbox = tempfile.TemporaryDirectory(prefix='math-originals-api-import-')
os.environ['MATH_BANK_DATA_DIR'] = _import_sandbox.name

import fitz
from PIL import Image
from fastapi.testclient import TestClient
from backend.main import app
from backend import package_import, storage as s


def archive_bytes(files):
    target = io.BytesIO()
    with zipfile.ZipFile(target, 'w', zipfile.ZIP_DEFLATED) as archive:
        for name, raw in files.items(): archive.writestr(name, raw)
    return target.getvalue()


class OriginalsApiTests(unittest.TestCase):



    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='math-originals-api-')
        self.addCleanup(temporary.cleanup)
        previous = {key: getattr(s, key) for key in ('DATA', 'ASSETS', 'EXPORTS', 'DB')}
        self.addCleanup(lambda: [setattr(s, key, value) for key, value in previous.items()])
        s.DATA = Path(temporary.name); s.ASSETS = s.DATA / 'assets'; s.EXPORTS = s.DATA / 'exports'; s.DB = s.DATA / 'bank.sqlite3'
        s.ASSETS.mkdir(); s.EXPORTS.mkdir(); s.init()
        self.client = TestClient(app)
        self.addCleanup(self.client.close)
        self.addCleanup(package_import.PREVIEWS.clear)
        document = fitz.open(); page = document.new_page(); page.insert_text((40, 40), 'Synthetic original PDF')
        self.pdf = document.tobytes() + b'\n% marker=ORIGINAL\n'; document.close()
        self.digest = hashlib.sha256(self.pdf).hexdigest()
        image = Image.new('RGB', (24, 16), 'white'); stream = io.BytesIO(); image.save(stream, 'PNG'); png = stream.getvalue()
        asset = 'assets/' + hashlib.sha256(png).hexdigest() + '.png'
        original = 'originals/' + self.digest + '.pdf'
        self.print_layout = {'html': '<p>Print body preserved.</p>', 'layout': 'bottom',
                             'figures': [{'id': 'figure', 'width_mm': 30, 'role': 'diagram', 'repeat': False}]}
        manifest = {'format': 'math-bank-course', 'version': 2, 'course': {'id': 'synthetic-course', 'title': '合成测试课程', 'revision': 1},
                    'chapters': [{'id': 'chapter', 'title': '章', 'lessons': [{'id': 'lesson', 'title': '课时', 'sections': [{'id': 'section', 'title': '解答题', 'question_ids': ['question']}]}]}],
                    'questions': [{'id': 'question', 'title': '合成测试题', 'number': '1', 'pages': [{'id': 'page', 'html': '<p>Classroom body.</p>', 'layout': 'bottom',
                                   'figures': [{'id': 'figure', 'asset_id': 'asset', 'src': '/' + asset, 'alt': 'Synthetic white test image'}]}], 'print_layout': self.print_layout}],
                    'assets': [{'id': 'asset', 'file': asset, 'approved_revision': 1}],
                    'originals': [{'id': 'original', 'title': '合成原稿.pdf', 'file': original, 'lesson_ids': ['lesson']}]}
        # Approval flags belong only to this deliberately synthetic test fixture.
        package = archive_bytes({'manifest.json': json.dumps(manifest).encode(), asset: png, original: self.pdf})
        response = self.client.post('/api/packages/preview', files={'file': ('synthetic.zip', package, 'application/zip')})
        self.assertEqual(response.status_code, 200, response.text)
        response = self.client.post('/api/packages/apply', json={'preview_id': response.json()['preview_id']})
        self.assertEqual(response.status_code, 200, response.text)
        self.question_id = response.json()['question_ids'][0]
        self.url = '/api/originals/synthetic-course/original'

    def backup_bytes(self):
        response = self.client.post('/api/backup')
        self.assertEqual(response.status_code, 200, response.text)
        result = self.client.get(response.json()['download_url'])
        self.assertEqual(result.status_code, 200)
        return result.content

    def restore_bytes(self, raw):
        return self.client.post('/api/restore', files={'file': ('backup.zip', raw, 'application/zip')})

    def test_download_etag_and_course_lesson_directory_association(self):
        response = self.client.get(self.url)
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(response.content, self.pdf)
        self.assertEqual(response.headers['etag'], '"' + self.digest + '"')
        self.assertEqual(response.headers['content-type'], 'application/pdf')
        self.assertIn('filename*=UTF-8', response.headers['content-disposition'])
        self.assertEqual(self.client.get('/api/originals/synthetic-course/missing').status_code, 404)
        response = self.client.get('/api/catalog'); self.assertEqual(response.status_code, 200)
        root = next(item for item in response.json()['sources'] if item['id'] == 'course:synthetic-course')
        original = root['originals'][0]
        self.assertEqual(original['sha256'], self.digest); self.assertEqual(original['size'], len(self.pdf))
        self.assertEqual(original['download_url'], self.url)
        self.assertEqual(root['children'][0]['children'][0]['originals'], root['originals'])
        self.assertEqual(original['lesson_ids'], ['lesson'])


    def test_backup_restore_preserves_original_bytes_and_print_layout(self):
        backup = self.backup_bytes()
        with zipfile.ZipFile(io.BytesIO(backup)) as archive:
            name = 'originals/' + self.digest + '.pdf.gz'
            self.assertIn(name, archive.namelist())
            self.assertEqual(gzip.decompress(archive.read(name)), self.pdf)
        local = s.get('questions', self.question_id); local['print_layout'] = None; local['notes'] = 'after backup'
        s.put('questions', local, self.question_id)
        (s.DATA / name).write_bytes(b'current original corrupted')
        response = self.restore_bytes(backup)
        self.assertEqual(response.status_code, 200, response.text)
        self.assertEqual(self.client.get(self.url).content, self.pdf)
        restored = self.client.get('/api/questions/' + str(self.question_id)).json()
        self.assertEqual(restored['print_layout'], self.print_layout)
        self.assertNotEqual(restored['notes'], 'after backup')
        self.assertEqual(self.client.get('/api/catalog').json()['sources'][0]['originals'][0]['download_url'], self.url)


    def test_edit_restore_keeps_current_body_and_figure_roles(self):
        q=s.get('questions',self.question_id)
        q['print_layout']={'figures':[{'id':'figure','role':'grid','complexity':'simple'}]}
        s.put('questions',q,self.question_id)
        response=self.client.patch('/api/questions/'+str(self.question_id),json={
            'stem_html':q['stem_html'].replace('Classroom body.','EDITED NEW BODY')})
        self.assertEqual(response.status_code,200,response.text)
        backup=self.backup_bytes()
        self.assertEqual(self.restore_bytes(backup).status_code,200)
        restored=s.get('questions',self.question_id)
        self.assertIn('EDITED NEW BODY',restored['stem_html'])
        self.assertEqual(restored['print_layout'],q['print_layout'])

    def test_invalid_figure_links_are_rejected_on_edit_and_restore(self):
        response=self.client.patch('/api/questions/'+str(self.question_id),json={
            'print_layout':{'figures':[{'id':'not-in-this-question'}]}})
        self.assertEqual(response.status_code,422,response.text)
        before=self.backup_bytes()
        with zipfile.ZipFile(io.BytesIO(before)) as archive:files={name:archive.read(name) for name in archive.namelist()}
        # A valid database with broken references must fail before replacement.
        import sqlite3
        damaged=s.DATA/'damaged.sqlite3';damaged.write_bytes(files['bank.sqlite3'])
        from contextlib import closing
        with closing(sqlite3.connect(damaged)) as connection:
            payload=json.loads(connection.execute('SELECT payload FROM questions WHERE id=?',(self.question_id,)).fetchone()[0])
            payload['print_layout']={'figures':[{'id':'not-in-this-question'}]}
            connection.execute('UPDATE questions SET payload=? WHERE id=?',(json.dumps(payload),self.question_id))
            connection.commit()
        db_before=s.DB.read_bytes()
        response=self.restore_bytes(archive_bytes({**files,'bank.sqlite3':damaged.read_bytes()}))
        self.assertEqual(response.status_code,422,response.text)
        self.assertEqual(s.DB.read_bytes(),db_before)

    def test_bad_gzip_and_wrong_raw_hash_restore_are_rejected_without_changes(self):
        backup = self.backup_bytes()
        with zipfile.ZipFile(io.BytesIO(backup)) as archive:
            files = {name: archive.read(name) for name in archive.namelist()}
        name = 'originals/' + self.digest + '.pdf.gz'
        local = s.get('questions', self.question_id); local['notes'] = 'current data must survive'
        s.put('questions', local, self.question_id)
        database_before = s.DB.read_bytes(); original_before = (s.DATA / name).read_bytes()
        wrong_pdf = self.pdf.replace(b'marker=ORIGINAL', b'marker=MODIFIED')
        self.assertEqual(len(wrong_pdf), len(self.pdf))
        for bad in (b'not a gzip file', original_before[:-8], gzip.compress(wrong_pdf, mtime=0)):
            with self.subTest(corruption='gzip' if bad.startswith(b'not') else 'raw-sha256'):
                response = self.restore_bytes(archive_bytes({**files, name: bad}))
                self.assertEqual(response.status_code, 422, response.text)
                self.assertEqual(s.DB.read_bytes(), database_before)
                self.assertEqual((s.DATA / name).read_bytes(), original_before)
                self.assertEqual(s.get('questions', self.question_id)['notes'], local['notes'])
                self.assertEqual(self.client.get(self.url).content, self.pdf)

    def test_truncated_original_download_returns_integrity_error(self):
        path=s.DATA/('originals/'+self.digest+'.pdf.gz')
        path.write_bytes(path.read_bytes()[:-8])
        self.assertEqual(self.client.get(self.url).status_code,409)


if __name__ == '__main__': unittest.main()
