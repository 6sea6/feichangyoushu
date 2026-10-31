from pathlib import Path
import json,sqlite3
p=Path('dev-runtime/test-data/workspace/bank.sqlite3').resolve()
with sqlite3.connect(p.as_uri()+'?mode=ro',uri=True) as db:
 db.execute('pragma query_only=ON')
 q=json.loads(db.execute('select payload from questions limit 1').fetchone()[0]); print(json.dumps({k:v for k,v in q.items() if 'catalog' in k or 'source' in k},ensure_ascii=False))
a=json.loads(Path('制作/测试-20261030/inventory.json').read_text(encoding='utf-8'))
for d in a:
 print(d['id'],[(p['page'],[(s['text'][:8],round(s['x'],1),round(s['y'],1)) for s in p['starts'] if s['x']<80]) for p in d['pages']])
