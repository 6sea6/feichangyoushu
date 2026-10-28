"""One-time, read-only source snapshot; all changes are confined to this QA workspace."""
from pathlib import Path
import sqlite3,json,hashlib,zipfile,os,gzip

ROOT=Path(__file__).resolve().parents[2]
WORK=Path(__file__).resolve().parent
SOURCE=ROOT/'dev-runtime/test-data/workspace'
STAGE=WORK/'staging-final/workspace'
assert not STAGE.exists(),'Refusing to replace a previous snapshot'
STAGE.mkdir(parents=True)
for name in ['assets','originals']:
    (STAGE/name).mkdir()
    for source in (SOURCE/name).iterdir():
        assert source.is_file() and not source.is_symlink()
        os.link(source,STAGE/name/source.name)

with sqlite3.connect(SOURCE.joinpath('bank.sqlite3').as_uri()+'?mode=ro',uri=True) as source:
    with sqlite3.connect(STAGE/'bank.sqlite3') as target:source.backup(target)

reference=ROOT/'题库数据包/全部题库-1263题-直接导入-修正版.zip'
pairs=json.loads((ROOT/'qa/course-package-handoff/correspondence.json').read_text(encoding='utf-8'))
aliases=json.loads((ROOT/'crates/core/resources/legacy_catalog.json').read_bytes())['aliases']
keys={p['merged']:aliases.get('course:'+p['course']+':'+p['original'],'course:'+p['course']+':'+p['original']) for p in pairs}
with zipfile.ZipFile(reference) as archive,sqlite3.connect(STAGE/'bank.sqlite3') as database:
    manifest=json.loads(archive.read('manifest.json'))
    mapping={}
    for chapter in manifest['chapters']:
        for lesson in chapter['lessons']:
            for section in lesson['sections']:
                for qid in section['question_ids']:mapping[qid]=(chapter['id'],lesson['id'],section['id'])
    provided={keys[q['id']]:(q,mapping[q['id']]) for q in manifest['questions']}
    before={i:p for i,p in database.execute('select id,payload from questions')}
    for identity,payload in before.items():
        question=json.loads(payload)
        if question['source_key'] in provided:
            original,(chapter,lesson,section)=provided[question['source_key']]
            if not question.get('number'):question['number']=str(original.get('number',''))
            question.update(course_id=manifest['course']['id'],source_chapter=chapter,source_lesson=lesson,source_section=section)
        layout=question.get('classroom_layout')
        if layout and layout.get('figure_height') in [360,400]:layout['figure_height']=320
        database.execute('update questions set payload=? where id=?',(json.dumps(question,ensure_ascii=False,separators=(',',':')),identity))
    dataset=dict(manifest['course'],chapters=manifest['chapters'],originals=[])
    for original in manifest['originals']:
        raw=archive.read(original['file']);sha=hashlib.sha256(raw).hexdigest();assert original['file']==f'originals/{sha}.pdf'
        name=f'originals/{sha}.pdf.gz';destination=STAGE/name
        if not destination.exists():destination.write_bytes(gzip.compress(raw,mtime=0))
        else:assert gzip.decompress(destination.read_bytes())==raw
        dataset['originals'].append(dict(original,sha256=sha,size=len(raw),stored_file=name))
    database.execute('insert into datasets(id,payload) values(?,?) on conflict(id) do update set payload=excluded.payload',(dataset['id'],json.dumps(dataset,ensure_ascii=False,separators=(',',':'))))
    proof={'questions':len(before),'source_payload_sha256':{str(i):hashlib.sha256(p.encode()).hexdigest() for i,p in before.items()},'reference_zip_sha256':hashlib.sha256(reference.read_bytes()).hexdigest(),'reused_pdfs':len(manifest['originals']),'scope':'Only staging metadata changed; source SQLite opened mode=ro, immutable assets linked without writing their bytes.'}
    (WORK/'input-proof.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps({'staging':str(STAGE),'questions':len(before),'reference_originals':len(manifest['originals'])},ensure_ascii=True))
