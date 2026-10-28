import hashlib,json,re,shutil,sqlite3
from pathlib import Path
ROOT=Path(__file__).resolve().parent
SOURCE=ROOT.parents[1]/'dev-runtime/test-data/workspace'
WORK=ROOT/'selected-workspace'
def signatures(db):
 result={}
 for table in ('questions','baskets','snapshots','mistakes','settings','datasets'):
  h=hashlib.sha256()
  for row in db.execute(f'SELECT * FROM {table} ORDER BY rowid'):h.update(json.dumps(row,ensure_ascii=False).encode())
  result[table]=h.hexdigest()
 return result
if __name__=='__main__':
 WORK.mkdir(exist_ok=False)
 with sqlite3.connect((SOURCE/'bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True) as source:
  baseline=signatures(source)
  with sqlite3.connect(WORK/'bank.sqlite3') as db:
   source.backup(db)
   selected=db.execute('SELECT id,payload FROM questions WHERE id IN (147,718,719) ORDER BY id').fetchall()
   assert len(selected)==3
   db.execute('DELETE FROM questions WHERE id NOT IN (147,718,719)')
   for table in ('question_index','question_knowledge','question_methods','question_catalog'):db.execute(f'DELETE FROM {table} WHERE question_id NOT IN (147,718,719)')
   for table in ('baskets','snapshots','mistakes','jobs'):db.execute(f'DELETE FROM {table}')
   files=set(re.findall(r'assets/[a-f0-9]{64}\.[a-z]+',''.join(p for _,p in selected)))
   lessons={(json.loads(p).get('course_id'),json.loads(p).get('source_lesson')) for _,p in selected}
   for (payload,) in db.execute('SELECT payload FROM datasets'):
    course=json.loads(payload)
    for original in course.get('originals',[]):
     if any((course['id'],lesson) in lessons for lesson in original.get('lesson_ids',[])):files.add(original['stored_file'])
   hashes={}
   for name in sorted(files):
    target=WORK/name;target.parent.mkdir(exist_ok=True);shutil.copyfile(SOURCE/name,target);hashes[name]=hashlib.sha256(target.read_bytes()).hexdigest()
   db.commit()
  proof={'source_opened_read_only':True,'tables':baseline,'selected_payload_sha256':hashlib.sha256(json.dumps(selected,ensure_ascii=False).encode()).hexdigest(),'assets':hashes,'questions':[{'id':i,'number':json.loads(p).get('number'),'lesson':json.loads(p).get('lesson')} for i,p in selected]}
  (ROOT/'input-proof.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf-8')
  print(json.dumps({'questions':len(selected),'files':len(files)}))
