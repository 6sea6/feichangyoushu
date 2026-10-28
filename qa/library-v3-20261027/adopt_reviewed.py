"""Apply the user-authorized complete v3 migration after independent verification."""
from pathlib import Path
import json,sqlite3,hashlib,subprocess
from reviewed_publish import FINAL
from pipeline import WORK, ROOT, run, manifest, TARGET

ACTUAL=ROOT/'dev-runtime/test-data/workspace'
def snapshot():
    with sqlite3.connect((ACTUAL/'bank.sqlite3').as_uri()+'?mode=ro',uri=True) as db:
        payloads={str(i):p for i,p in db.execute('select id,payload from questions order by id')}
        personal={n:list(db.execute('select * from "'+n+'" order by rowid')) for n in ['baskets','snapshots','mistakes','settings','jobs']}
        types=dict(db.execute('select question_id,question_type from question_index'))
    return payloads,personal,types

def adopt():
    proof=json.loads((WORK/'reviewed-publication-proof.json').read_text(encoding='utf-8'))
    assert hashlib.sha256(FINAL.read_bytes()).hexdigest()==proof['sha256']
    running=subprocess.run(['powershell.exe','-NoProfile','-NonInteractive','-Command',"@(Get-Process -Name 'feichang-math' -ErrorAction SilentlyContinue).Count"],capture_output=True,text=True,check=True)
    assert running.stdout.strip()=='0','Close the development application before migration'
    raw,personal,types=snapshot()
    expected=json.loads((WORK/'input-proof.json').read_text(encoding='utf-8'))['source_payload_sha256']
    assert {i:hashlib.sha256(p.encode()).hexdigest() for i,p in raw.items()}==expected,'Current edits changed; do not apply an outdated snapshot'
    before={int(i):json.loads(p) for i,p in raw.items()}
    doc=manifest(FINAL)
    assert {q['source_key'] for q in before.values()}=={q['source_key'] for q in doc['questions']}
    run('actual-migration',['migrate',FINAL,'--data-dir',ACTUAL,'--report',WORK/'actual-migration.json'])
    after_raw,after_personal,after_types=snapshot(); after={int(i):json.loads(p) for i,p in after_raw.items()}
    assert set(before)==set(after)
    for i,q in before.items():
        assert q['source_key']==after[i]['source_key']
        for field in ['notes','created_at','knowledge','methods','difficulty','answer_html','latex','reviewed','answer_reviewed','needs_image_review','needs_formula_review']:
            if field in q: assert q[field]==after[i].get(field),(i,field)
        assert after[i]['content_version']==3 and after[i].get('package_baseline')
    assert personal==after_personal,'Personal tables changed'
    assert types==after_types,'Effective classifications changed'
    result=json.loads((WORK/'actual-migration.json').read_text(encoding='utf-8'))
    backup=ACTUAL/'exports'/result['previous_backup']['filename']; assert backup.stat().st_size==result['previous_backup']['bytes']
    corrected=next(q for q in after.values() if q['source_key']==TARGET)
    assert 'F</i> 为 <i' in corrected['pages'][1]['html'] or 'F</i>为<i' in corrected['pages'][1]['html'] or __import__('re').search(r'F</i>\s*为\s*<i[^>]*>CE</i>\s*的中点',corrected['pages'][1]['html'])
    run('actual-repeat',['import',FINAL,'--data-dir',ACTUAL,'--preview-only','--report',WORK/'actual-repeat.json'])
    counts=json.loads((WORK/'actual-repeat.json').read_text(encoding='utf-8'))['counts']
    assert counts=={'new':0,'updated':0,'conflicts':0,'unchanged':1288}
    (WORK/'actual-migration-proof.json').write_text(json.dumps({'questions':1288,'ids_and_source_keys_preserved':True,'notes_preserved':sum(bool(q.get('notes')) for q in before.values()),'personal_tables_preserved':{k:len(v) for k,v in personal.items()},'review_flags_preserved':True,'effective_classifications_preserved':True,'same_package_counts':counts,'backup':str(backup),'zip':str(FINAL),'sha256':proof['sha256']},ensure_ascii=False,indent=2),encoding='utf-8')
    print('Actual workspace migrated and verified',flush=True)

if __name__=='__main__': adopt()
