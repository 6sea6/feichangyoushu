from pathlib import Path
import sqlite3,json,hashlib,shutil
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
source=ROOT/'dev-runtime/test-data/workspace';workspace=QA/'workspace'
assert not workspace.exists();workspace.mkdir()
c=sqlite3.connect((source/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)
backup=sqlite3.connect(QA/'live-before.sqlite3');c.backup(backup);backup.close()
copy=sqlite3.connect(workspace/'bank.sqlite3');c.backup(copy);copy.close()
records=dict(c.execute('select id,payload from questions'))
(QA/'live-before.json').write_text(json.dumps({str(i):hashlib.sha256(s.encode()).hexdigest() for i,s in records.items()}),'utf-8')
protected=json.loads((ROOT/'qa/table-pair-20261030/before.json').read_text('utf-8'))['protected']
for name,digest in protected.items():
 with Path(name).open('rb') as f:assert hashlib.file_digest(f,'sha256').hexdigest()==digest
(QA/'protected.json').write_text(json.dumps(protected),'utf-8')
shutil.copytree(source/'assets',workspace/'assets')
snapshot=[]
for name, in c.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'"):
 if name not in ['questions','question_index','question_knowledge','question_methods','question_catalog','workspace_meta']:
  rows=c.execute('select * from "'+name+'"').fetchall();snapshot.append([name,rows])
(QA/'personal-before.json').write_text(json.dumps(snapshot,ensure_ascii=False),'utf-8');c.close()
shutil.copyfile(ROOT/'qa/table-border-20261030/render-word.ps1',QA/'render-word.ps1')
print('SQLite consistent backup and isolated workspace created; protected files verified.')
