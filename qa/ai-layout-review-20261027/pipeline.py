"""Verify opt-in diagnostics and the existing AI layout roundtrip in isolation."""
from pathlib import Path
import hashlib,json,sqlite3,subprocess

root=Path(__file__).resolve().parent
fixtures=root.parent/'layout-review-20261026'
exe=root.parent.parent/'dev-runtime/feichang-math.exe'
inputs={p:hashlib.sha256(p.read_bytes()).hexdigest() for p in [fixtures/'candidate-final.zip',fixtures/'candidate.json',fixtures/'reviewed.json',fixtures/'diagram.svg',fixtures/'assets.json']}

def run(name,args,expected=0):
    result=subprocess.run([str(exe),'course',*map(str,args)],capture_output=True)
    (root/(name+'.log')).write_bytes(result.stdout+b'\n'+result.stderr)
    assert result.returncode==expected,(name,result.returncode,result.stderr.decode('utf-8','replace'))
    print(name,'PASS',flush=True)

run('ordinary-unchecked',['preview',fixtures/'candidate-final.zip','--output',root/'unchecked-draft','--formats','html'])
ordinary=json.loads((root/'unchecked-draft/preview-result.json').read_text(encoding='utf-8'))
assert 'layout' not in ordinary['exports']['html']
assert list((root/'unchecked-draft').glob('*.html')) and not list((root/'unchecked-draft').rglob('layout-report.json'))

run('explicit-check',['preview',fixtures/'candidate-final.zip','--output',root/'explicit-check','--formats','html','--check-layout'],1)
failed=json.loads((root/'explicit-check/layout-report.json').read_text(encoding='utf-8'))
assert not failed['passed'] and len(list((root/'explicit-check').glob('*.png')))==3

guard=root/'guard.zip';guard.write_bytes(b'keep-existing')
run('explicit-report-gate',['build','--manifest',fixtures/'candidate.json','--assets',fixtures/'assets.json','--output',guard,'--overwrite','--require-layout-review',root/'explicit-check/layout-report.json'],1)
assert guard.read_bytes()==b'keep-existing'

run('build-without-report',['build','--manifest',fixtures/'reviewed.json','--assets',fixtures/'assets.json','--output',root/'ai-reviewed.zip'])
run('independent-import',['import',root/'ai-reviewed.zip','--data-dir',root/'imported-workspace'])
with sqlite3.connect(root/'imported-workspace/bank.sqlite3') as database:
    records=[json.loads(row[0]) for row in database.execute('select payload from questions')]
crowded=next(q for q in records if q['source_question_id']=='crowded')
assert len(records)==2 and len(crowded['course_layout'])==3
figure=crowded['course_layout'][2]['figures'][0]
assert figure['placement']=={'x':1120,'y':390,'width':340} and figure['layout_revision']=='ai-reviewed-split-v1'
run('ordinary-reviewed-export',['preview',root/'ai-reviewed.zip','--output',root/'published-preview','--formats','html'])
export=json.loads((root/'published-preview/preview-result.json').read_text(encoding='utf-8'))
assert 'layout' not in export['exports']['html']
assert '本页题图空间不足' not in next((root/'published-preview').glob('*.html')).read_text(encoding='utf-8')
assert all(hashlib.sha256(p.read_bytes()).hexdigest()==digest for p,digest in inputs.items())
result={'source_revision':export['source_revision'],'ordinary_export_without_layout_gate':True,'explicit_check_reports_failure_and_screenshots':True,
        'explicit_report_gate_still_enforced':True,'build_without_report':True,'saved_pages_placement_revision_roundtrip':True,
        'source_and_asset_unchanged':True,'scope':'independent synthetic fixtures; no user library or external source edits'}
(root/'pipeline-result.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
print('PASS AI review workflow and optional diagnostics',flush=True)
