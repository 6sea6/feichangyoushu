import tempfile
import unittest
from pathlib import Path

from backend.runtime_revision import source_revision


class RuntimeRevisionTests(unittest.TestCase):
    def test_backend_and_template_changes_invalidate_but_data_does_not(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);(root/'backend/template').mkdir(parents=True)
            code=root/'backend/main.py';code.write_text('value=1',encoding='utf-8')
            first=source_revision(root)
            (root/'data').mkdir();(root/'data/bank.sqlite3').write_bytes(b'new data')
            (root/'backend/__pycache__').mkdir();(root/'backend/__pycache__/ignored.py').write_text('ignored')
            self.assertEqual(source_revision(root),first)
            code.write_text('value=2',encoding='utf-8');second=source_revision(root)
            self.assertNotEqual(second,first)
            (root/'backend/template/style.html').write_text('style',encoding='utf-8')
            self.assertNotEqual(source_revision(root),second)

    def test_frontend_build_is_included_and_result_is_deterministic(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);(root/'frontend/dist').mkdir(parents=True)
            first=source_revision(root)
            (root/'frontend/dist/index.html').write_text('new build',encoding='utf-8')
            self.assertNotEqual(source_revision(root),first)
            self.assertEqual(source_revision(root),source_revision(root))
