"""Read-only post-application checks against the actual workspace and backup."""
import hashlib
import json
import sqlite3
from pathlib import Path

r=Path(__file__).resolve().parent
root=Path(r'D:/实验/1/dev-runtime/test-data/workspace')
pre=json.loads((r/'before-apply-manifest.json').read_text('utf8'))
initial={q['id']:q for q in json.loads((r.parent/'questions-before.json').read_text('utf8'))}
report=json.loads((r/'正式更新报告.json').read_text('utf8'))
assert report['applied'] is True
expected={q['id']:q for q in report['questions']}
con=sqlite3.connect('file:'+str(root/'bank.sqlite3')+'?mode=ro',uri=True)
now={i:dict(json.loads(p),id=i) for i,p in con.execute('select id,payload from questions')}
assert set(now)==set(initial)
changed=[i for i in now if now[i]!=initial[i]]
assert set(changed)==set(pre['scope'])==set(expected)
allowed={'pages','stem_html','course_layout','print_layout','body_edited','plain_text','revision','updated_at'}
changes={}
for i in changed:
    assert now[i]==expected[i]
    assert now[i]['revision']==initial[i].get('revision',1)+1
    keys={k for k in set(initial[i])|set(now[i]) if initial[i].get(k)!=now[i].get(k)}
    assert keys<=allowed,(i,keys-allowed)
    changes[i]={'fields':sorted(keys),'revision':[initial[i].get('revision',1),now[i]['revision']]}
backup=sqlite3.connect('file:'+str(r/'题库更新前备份.sqlite3')+'?mode=ro',uri=True)
back_questions={i:dict(json.loads(p),id=i) for i,p in backup.execute('select id,payload from questions')}
assert back_questions==initial
current_tables={}
for (name,) in con.execute("select name from sqlite_master where type='table' order by name"):
    rows=con.execute('select * from "'+name.replace('"','""')+'"').fetchall()
    encoded=sorted(json.dumps(row,ensure_ascii=False,default=lambda x:{'hex':x.hex()},separators=(',',':')) for row in rows)
    current_tables[name]={'rows':len(rows),'sha256':hashlib.sha256('\n'.join(encoded).encode()).hexdigest()}
different_tables=[k for k in sorted(set(pre['tables'])|set(current_tables)) if pre['tables'].get(k)!=current_tables.get(k)]
protected_tables=['baskets','mistakes','datasets','jobs','settings','snapshots']
for name in protected_tables:
    assert current_tables[name]==pre['tables'][name],name
assets={str(p.relative_to(root/'assets')):hashlib.sha256(p.read_bytes()).hexdigest() for p in (root/'assets').rglob('*') if p.is_file()}
assert all(assets.get(k)==v for k,v in pre['original_assets'].items())
plan=json.loads((r/'maintenance-plan-classroom.json').read_text('utf8'))
expected_new={a['src'].removeprefix('/assets/') for a in plan['assets']}
assert set(assets)-set(pre['original_assets'])==expected_new
for a in plan['assets']:
    assert (root/a['src'].lstrip('/')).read_bytes()==Path(a['path']).read_bytes()
html_equal=(r/'历史题图更新-课堂HTML.html').read_bytes()==(r/'课堂预览-待审批.html').read_bytes()
assert html_equal,'Actual HTML differs from the visually verified preview.'
result={'applied_questions':len(changed),'untouched_questions':len(now)-len(changed),'total_questions':len(now),'backup_questions_match_before':True,'original_assets_unchanged':len(pre['original_assets']),'new_assets':len(expected_new),'protected_tables_unchanged':protected_tables,'different_tables':different_tables,'changed_fields':changes,'html_identical_to_verified_preview':html_equal,'html_sha256':hashlib.sha256((r/'历史题图更新-课堂HTML.html').read_bytes()).hexdigest()}
(r/'正式更新核对.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf8')
print(json.dumps({k:v for k,v in result.items() if k!='changed_fields'},ensure_ascii=False))
