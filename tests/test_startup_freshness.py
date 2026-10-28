"""Exercise launcher decisions with mocked processes; no real process is stopped."""
import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from backend.runtime_revision import source_revision


@unittest.skipUnless(shutil.which('powershell') or shutil.which('pwsh'), 'PowerShell required')
class StartupFreshnessTests(unittest.TestCase):
    def test_reuse_update_and_foreign_service_guards(self):
        root=Path(__file__).resolve().parents[1]
        source=(root/'start.ps1').read_text(encoding='utf-8-sig')
        source=source[:source.index("if (-not (Test-Path -LiteralPath '.venv\\Scripts\\python.exe'))")]
        source=source.replace('$PSScriptRoot',"'"+str(root).replace("'","''")+"'")
        cases=[('current',source_revision(),True,True,False),('stale','0'*64,True,True,True),
               ('old-health',None,True,True,True),('foreign','0'*64,True,False,False),
               ('other-data','0'*64,False,True,False)]
        with tempfile.TemporaryDirectory() as directory:
            folder=Path(directory);target=folder/'launcher.ps1';target.write_text(source+"\nWrite-Output 'START_READY'\n",encoding='utf-8-sig')
            for name,revision,same_data,owned,stop_expected in cases:
                with self.subTest(name=name):
                    health=dict(status='ok',data_dir=str(root/'data') if same_data else str(folder/'other'))
                    if revision is not None:health['source_revision']=revision
                    command=str(root/'.venv/Scripts/python.exe') if owned else r'C:\unrelated\python.exe'
                    command='"'+command+'" -m uvicorn backend.main:app --host 127.0.0.1 --port 8000'
                    stopped=folder/(name+'.stopped')
                    script="""
param()
$global:Stopped = $false
function global:Invoke-WebRequest {
 $bytes=[Text.Encoding]::UTF8.GetBytes(HEALTH)
 return @{RawContentStream=[IO.MemoryStream]::new($bytes)}
}
function global:Get-NetTCPConnection { if (-not $global:Stopped) { [pscustomobject]@{OwningProcess=99991} } }
function global:Get-CimInstance { [pscustomobject]@{ProcessId=99991;ParentProcessId=99990;CommandLine=COMMAND} }
function global:Stop-Process { param($Id);$global:Stopped=$true;Set-Content -LiteralPath STOPFILE -Value $Id }
function global:Start-Sleep {}
& TARGET -NoBrowser
"""
                    quote=lambda text:"'"+text.replace("'","''")+"'"
                    for key,value in [('HEALTH',json.dumps(health,ensure_ascii=False)),('COMMAND',command),('STOPFILE',str(stopped)),('TARGET',str(target))]:
                        script=script.replace(key,quote(value))
                    harness=folder/(name+'.ps1');harness.write_text(script,encoding='utf-8-sig')
                    result=subprocess.run([shutil.which('powershell') or shutil.which('pwsh'),'-NoProfile','-File',str(harness)],capture_output=True,timeout=20)
                    self.assertEqual(stopped.exists(),stop_expected,result.stderr.decode(errors='replace'))
                    if same_data and owned:self.assertEqual(result.returncode,0,result.stderr.decode(errors='replace'))
                    else:self.assertNotEqual(result.returncode,0)
