from pathlib import Path
import sqlite3,json,hashlib,os
W=Path('qa/math-word-compat-20261030').resolve();src=Path('dev-runtime/test-data/workspace').resolve();target=W/'workspace-snapshot';target.mkdir()
with sqlite3.connect(src.joinpath('bank.sqlite3').as_uri()+'?mode=ro',uri=True) as source:
 source.execute('pragma query_only=ON')
 with sqlite3.connect(target/'bank.sqlite3') as dest:source.backup(dest)
 rows=list(source.execute('select id,payload from questions order by id'))
 proof={str(i):hashlib.sha256(p.encode()).hexdigest() for i,p in rows}
for name in ['assets','originals']:
 (target/name).mkdir()
 for f in (src/name).iterdir():
  if f.is_file():os.link(f,target/name/f.name)
(W/'formal-before.json').write_text(json.dumps({'workspace':str(src),'questions':len(rows),'payload_sha256':proof,'backup_database':str(target/'bank.sqlite3'),'assets':'Immutable assets linked read-only in the verification snapshot; source not written'},ensure_ascii=False,indent=2),encoding='utf-8')
print('safe snapshot',len(rows),'questions')
