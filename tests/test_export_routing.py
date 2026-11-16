"""Retired writers must never be revived by a compatibility entry point."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from backend.exports import export_questions
from backend.course_package import export_package_preview
from backend.course_cli_compat import main

class ExportRoutingTests(unittest.TestCase):
    def test_raw_export_stops_without_creating_output(self):
        with tempfile.TemporaryDirectory() as folder:
            output=Path(folder)/'not-created'/'paper.pdf'
            with self.assertRaisesRegex(RuntimeError,'Rust'):
                export_questions([{'stem_html':'<p>x</p>'}],'pdf',False,output,Path(folder))
            self.assertFalse(output.parent.exists())

    def test_cli_forwards_explicit_exe_paths_and_arguments(self):
        with tempfile.TemporaryDirectory() as folder:
            exe=Path(folder)/'current.exe';exe.touch()
            with patch.dict(os.environ,{'MATH_BANK_DESKTOP_EXE':str(exe)}), patch('backend.course_cli_compat.subprocess.call',return_value=7) as call:
                self.assertEqual(main(['preview','fixture.zip','--output','result','--formats','html','--teacher']),7)
                args=call.call_args.args[0]
                self.assertEqual(args[:3],[str(exe),'course','preview'])
                self.assertTrue(Path(args[3]).is_absolute())
                self.assertTrue(Path(args[5]).is_absolute())
                self.assertEqual(args[-3:],['--formats','html','--teacher'])

    def test_module_preview_reads_rust_report_and_propagates_failure(self):
        with tempfile.TemporaryDirectory() as folder:
            output=Path(folder);report={'questions':2,'exports':{'html':{'saved_path':'fixture.html'}}}
            (output/'preview-result.json').write_text(json.dumps(report),encoding='utf-8')
            with patch('backend.course_cli_compat.main',return_value=0) as call:
                returned=export_package_preview(b'fixture bytes',output,['html'],True)
                self.assertEqual(returned['exports']['html']['file'],'fixture.html')
                self.assertFalse(Path(call.call_args.args[0][1]).exists())
                self.assertEqual(call.call_args.args[0][-3:],['--formats','html','--teacher'])
            with patch('backend.course_cli_compat.main',return_value=1):
                with self.assertRaisesRegex(RuntimeError,'Rust'):
                    export_package_preview('fixture.zip',output,['html'])

    def test_old_web_routes_are_gone_without_writes(self):
        with tempfile.TemporaryDirectory() as folder, patch.dict(os.environ,{'MATH_BANK_DATA_DIR':folder}):
            from backend.main import app
            from fastapi.testclient import TestClient
            client=TestClient(app)
            for route in ['/api/catalog/export','/api/baskets/999/export']:
                response=client.post(route,json={'format':'pdf'})
                self.assertEqual(response.status_code,410)
                self.assertIn('Rust',response.json()['detail'])

if __name__=='__main__':unittest.main()
