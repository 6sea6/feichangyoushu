"""Compare a maintained workspace with the consistent pre-task snapshot."""
from pathlib import Path
import sqlite3,json,hashlib,sys
QA=Path(__file__).resolve().parent
def connect(path):
    return sqlite3.connect(path.resolve().as_uri()+'?mode=ro',uri=True)
def verify(workspace):
    before=connect(QA/'live-before.sqlite3');after=connect(workspace/'bank.sqlite3')
    old=dict(before.execute('select id,payload from questions'));new=dict(after.execute('select id,payload from questions'))
    assert old.keys()==new.keys()
    expected={p['id'] for p in json.loads((QA/'final-prose-plan.json').read_text('utf-8'))['patches']}
    changed={i for i in old if old[i]!=new[i]};assert changed==expected,(changed^expected)
    allowed={'pages','stem_html','plain_text','body_edited','revision','updated_at'}
    fields=set()
    for i in changed:
        a=json.loads(old[i]);b=json.loads(new[i]);diff={k for k in a.keys()|b.keys() if a.get(k)!=b.get(k)}
        assert diff<=allowed,(i,diff);fields|=diff
        assert b['revision']==a.get('revision',1)+1
        assert after.execute('select search_text from question_index where question_id=?',(i,)).fetchone()
    derived={'questions','question_index','question_knowledge','question_methods','question_catalog','workspace_meta'}
    personal=[]
    for name, in before.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'"):
        if name not in derived:
            assert before.execute('select * from "'+name+'" order by rowid').fetchall()==after.execute('select * from "'+name+'" order by rowid').fetchall(),name
            personal.append(name)
    assert '平移' in after.execute('select search_text from question_index where question_id=1403').fetchone()[0]
    before.close();after.close()
    protected=json.loads((QA/'protected.json').read_text('utf-8'))
    for path,digest in protected.items():
        with Path(path).open('rb') as f:assert hashlib.file_digest(f,'sha256').hexdigest()==digest,path
    return {'changed':len(changed),'unchanged':len(old)-len(changed),'changed_fields':sorted(fields),'personal_tables_unchanged':personal,'protected_files_unchanged':len(protected),'search_projection_updated':True}
if __name__=='__main__':
    report=verify(Path(sys.argv[1]));Path(sys.argv[2]).write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=True))
