import json,sqlite3,tempfile,unittest
from pathlib import Path
from contextlib import closing
from build_portable import prepare_seed

class PortableSeedTests(unittest.TestCase):
    def test_full_workspace_and_originals_survive_without_personal_file_filters(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);source=root/'source';source.mkdir()
            payload=json.dumps({'notes':r'C:\数学\原稿.pdf','formula':'x=2','value':7},ensure_ascii=False)
            tables=('questions','datasets','baskets','snapshots','mistakes','jobs','settings')
            with closing(sqlite3.connect(source/'bank.sqlite3')) as db:
                for table in tables:
                    db.execute('CREATE TABLE '+table+'(id TEXT,payload TEXT)')
                    db.execute('INSERT INTO '+table+' VALUES (?,?)',('stable',payload))
                db.commit()
            for directory in ('assets','originals','private','exports'):(source/directory).mkdir()
            (source/'assets/image.svg').write_bytes(b'<svg/>')
            (source/'originals/original.pdf.gz').write_bytes(b'compressed original bytes')
            (source/'private/secret').write_bytes(b'secret')
            (source/'exports/old.pdf').write_bytes(b'old export')
            seed=root/'seed';counts=prepare_seed(source,seed)
            self.assertEqual(counts,dict.fromkeys(tables,1))
            with closing(sqlite3.connect(seed/'bank.sqlite3')) as db:
                for table in tables:self.assertEqual(db.execute('SELECT * FROM '+table).fetchall(),[('stable',payload)])
            self.assertEqual((seed/'originals/original.pdf.gz').read_bytes(),b'compressed original bytes')
            self.assertEqual((seed/'assets/image.svg').read_bytes(),b'<svg/>')
            self.assertFalse((seed/'private').exists());self.assertFalse((seed/'exports').exists())

    def test_existing_seed_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as folder:
            seed=Path(folder)/'seed';seed.mkdir();(seed/'keep').write_bytes(b'unchanged')
            with self.assertRaises(ValueError):prepare_seed(Path(folder)/'missing',seed)
            self.assertEqual((seed/'keep').read_bytes(),b'unchanged')

if __name__=='__main__':unittest.main()
