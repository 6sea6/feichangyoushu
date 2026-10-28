"""Exercise the real maker commands in independent workspaces, including failures."""
from pathlib import Path
import hashlib,json,subprocess,sys,zipfile,sqlite3
root=Path(__file__).resolve().parent
project=root.parent.parent
exe=project/'dev-runtime/feichang-math.exe'
def run(name,args,expected=0):
    result=subprocess.run([str(exe),'course',*map(str,args)],capture_output=True)
    (root/(name+'.log')).write_bytes(result.stdout+b'\n'+result.stderr)
    assert result.returncode==expected,(name,result.returncode,result.stderr.decode('utf-8','replace'))
    print(name,'PASS',flush=True)
def build(maker,target,review=None,expected=0):
    args=['build','--manifest',root/maker,'--assets',root/'assets.json','--output',root/target,'--overwrite']
    if review:args+=['--require-layout-review',root/review]
    run('build-'+target,args,expected)
def preview(package,directory,check=True,expected=0,formats=('html',)):
    args=['preview',root/package,'--output',root/directory,'--formats',*formats,'--overwrite']
    if check:args+=['--check-layout']
    run('preview-'+directory,args,expected)
asset_before=hashlib.sha256((root/'diagram.svg').read_bytes()).hexdigest()
build('candidate.json','candidate-final.zip')
preview('candidate-final.zip','failed-final',expected=1)
failed=json.loads((root/'failed-final/layout-report.json').read_text(encoding='utf-8'))
assert not failed['passed'] and len(list((root/'failed-final').glob('*.png')))==3
assert all(p['passed'] for p in failed['pages'] if p.get('source_question_id')=='free-space')
build('reviewed.json','reviewed-candidate.zip')
preview('reviewed-candidate.zip','reviewed-check')
report=json.loads((root/'reviewed-check/layout-report.json').read_text(encoding='utf-8'))
assert report['passed']
incomplete=dict(report)
incomplete['pages']=[page for page in report['pages'] if page.get('source_page')!='crowded-continuation']
(root/'incomplete-layout-report.json').write_text(json.dumps(incomplete),encoding='utf-8')

images=[f for p in report['pages'] for f in p['figures']]
assert all(abs(f['image']['bottom']-f['image']['top']-320)<.8 for f in images)
confirmed=[f for p in report['pages'] if p.get('source_page')=='crowded-continuation' for f in p['figures']]
assert len(confirmed)==3 and all(abs(f['left']-1120)<.8 and abs(f['top']-390)<.8 and abs(f['right']-f['left']-340)<.8 for f in confirmed)
build('reviewed.json','published.zip','reviewed-check/layout-report.json')
guard=root/'guard.zip';guard.write_bytes(b'keep-existing')
build('candidate.json','guard.zip','failed-final/layout-report.json',expected=1)
assert guard.read_bytes()==b'keep-existing'
build('reviewed.json','guard.zip','failed-final/layout-report.json',expected=1)
assert guard.read_bytes()==b'keep-existing'
build('reviewed.json','guard.zip','incomplete-layout-report.json',expected=1)
assert guard.read_bytes()==b'keep-existing'
preview('candidate-final.zip','ordinary-unchecked',check=False)
ordinary=json.loads((root/'ordinary-unchecked/preview-result.json').read_text(encoding='utf-8'))
assert list((root/'ordinary-unchecked').glob('*.html')) and 'layout' not in ordinary['exports']['html']
run('import',['import',root/'published.zip','--data-dir',root/'imported-workspace'])
with sqlite3.connect(root/'imported-workspace/bank.sqlite3') as c:
    questions=[json.loads(row[0]) for row in c.execute('select payload from questions')]
assert len(questions)==2
crowded=next(q for q in questions if q['source_question_id']=='crowded')
assert len(crowded['course_layout'])==3
assert crowded['course_layout'][2]['figures'][0]['placement']=={'x':1120,'y':390,'width':340}
preview('published.zip','published-preview',check=False,formats=('html','docx'))
with zipfile.ZipFile(root/'published.zip') as z:
    manifest=json.loads(z.read('manifest.json'))
    assert len(manifest['questions'][0]['pages'])==1 and 'placement' not in manifest['questions'][0]['pages'][0]['figures'][0]
    assert all('layout-report' not in name and not name.endswith('.png') for name in z.namelist())
assert hashlib.sha256((root/'diagram.svg').read_bytes()).hexdigest()==asset_before
html=next((root/'published-preview').glob('*.html')).read_text(encoding='utf-8')
assert '本页题图空间不足' not in html
report_out={'source_revision':report['source_revision'],'rules_revision':report['rules_revision'],'candidate_failure_screenshots':3,
    'height_320_measured':True,'reviewed_placement_roundtrip':True,'failed_and_stale_report_rejected':True,'incomplete_continuation_report_rejected':True,
    'ordinary_export_without_layout_gate':True,'ordinary_page_not_frozen':True,'approved_asset_unchanged':True,
    'scope':'independent synthetic workspaces and normal native maker/import/export commands'}
(root/'pipeline-result.json').write_text(json.dumps(report_out,ensure_ascii=False,indent=2),encoding='utf-8')
print('PASS maker layout review pipeline',flush=True)
