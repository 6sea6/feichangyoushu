from pathlib import Path
import sys,json,zipfile,copy,re,sqlite3,hashlib
from pipeline import WORK,ROOT,EXE,STAGE,run,manifest,TARGET

def future():
    workspace=WORK/'synthetic-workspace'
    run('synthetic-import',['import',WORK/'synthetic.zip','--data-dir',workspace])
    run('synthetic-library-export',['export-library','--data-dir',workspace,'--output',WORK/'synthetic-library.zip','--overwrite'])
    run('synthetic-library-repeat',['import',WORK/'synthetic-library.zip','--data-dir',workspace,'--preview-only','--report',WORK/'synthetic-library-repeat.json'])
    counts=json.loads((WORK/'synthetic-library-repeat.json').read_text(encoding='utf-8'))['counts']
    assert counts=={'new':0,'updated':0,'conflicts':0,'unchanged':3},counts
    # Native Word contains editable math and exactly one instance per diagram.
    result=json.loads((WORK/'synthetic-preview/preview-result.json').read_text(encoding='utf-8'))
    with zipfile.ZipFile(result['exports']['docx']['saved_path']) as z:
        xml=z.read('word/document.xml').decode()
        assert '<m:f>' in xml and xml.count('<w:drawing>')==2
    (WORK/'future-maker-proof.json').write_text(json.dumps({'semantic_authored_and_continued_roundtrip_unchanged':counts,'word_editable_fraction':True,'word_diagrams':2},indent=2),encoding='utf-8')

def revision_and_sample():
    package=ROOT/'题库数据包/全部题库-1288题-v3.zip'
    doc=manifest(package);revision=copy.deepcopy(doc);revision['course']['revision']+=1
    target=next(q for q in revision['questions'] if q['source_key']==TARGET)
    target['pages'][1]['html']+='<p>独立验证：单题修订.</p>'
    test=WORK/'one-revision.zip'
    with zipfile.ZipFile(package) as src,zipfile.ZipFile(test,'w',compression=zipfile.ZIP_DEFLATED) as dest:
        for item in src.infolist():dest.writestr(item.filename,json.dumps(revision,ensure_ascii=False,separators=(',',':')).encode() if item.filename=='manifest.json' else src.read(item.filename))
    run('one-question-revision',['import',test,'--data-dir',STAGE,'--preview-only','--report',WORK/'one-question-revision.json'])
    counts=json.loads((WORK/'one-question-revision.json').read_text(encoding='utf-8'))['counts']
    assert counts=={'new':0,'updated':1,'conflicts':0,'unchanged':1287},counts

    with sqlite3.connect(ROOT/'dev-runtime/test-data/workspace/bank.sqlite3') as db:
        source=[dict(json.loads(p),id=i) for i,p in db.execute('select id,payload from questions order by id')]
        types={i:t for i,t in db.execute('select question_id,question_type from question_index')}
    with sqlite3.connect(STAGE/'bank.sqlite3') as db:
        after={i:t for i,t in db.execute('select question_id,question_type from question_index')}
    assert types==after,'Effective question classifications changed'
    by_key={q['source_key']:q for q in doc['questions']}
    chosen={TARGET}
    predicates=[lambda q:'池塘' in q.get('plain_text',''),lambda q:q.get('body_edited')==True,lambda q:q.get('body_edited')!=True and not q.get('course_layout'),lambda q:'week9' in q['source_key'],lambda q:q.get('course_layout') and 'week9' not in q['source_key']]
    for predicate in predicates:
        hits=[q for q in source if predicate(q)];assert hits
        chosen.add(hits[0]['source_key'])
    sample=copy.deepcopy(doc);sample['course']['id']='v3-output-sample';sample['course']['title']='新版题库验收样例';sample['course']['revision']=1
    sample['questions']=[q for q in doc['questions'] if q['source_key'] in chosen]
    ids={q['id'] for q in sample['questions']};sections=set();lessons=set();chapters=[]
    for chapter in sample['chapters']:
        retained=[]
        for lesson in chapter['lessons']:
            keeps=[]
            for section in lesson['sections']:
                section['question_ids']=[q for q in section['question_ids'] if q in ids]
                if section['question_ids']:keeps.append(section);sections.add(section['id'])
            if keeps:lesson['sections']=keeps;retained.append(lesson);lessons.add(lesson['id'])
        if retained:chapter['lessons']=retained;chapters.append(chapter)
    sample['chapters']=chapters
    for key in ['paths','section_sources']:
        sample['course']['catalog'][key]={k:v for k,v in sample['course']['catalog'][key].items() if k in sections}
    originals=[]
    for original in sample['originals']:
        original['lesson_ids']=[l for l in original['lesson_ids'] if l in lessons]
        if original['lesson_ids']:originals.append(original)
    sample['originals']=originals
    body=json.dumps(sample['questions'],ensure_ascii=False)
    used=set(re.findall(r'assets/[a-f0-9]{64}\.[a-z]+',body))
    sample['assets']=[a for a in sample['assets'] if a['file'] in used]
    files=used|{o['file'] for o in originals}
    path=WORK/'real-sample.zip'
    with zipfile.ZipFile(package) as src,zipfile.ZipFile(path,'w',compression=zipfile.ZIP_DEFLATED) as dest:
        dest.writestr('manifest.json',json.dumps(sample,ensure_ascii=False,separators=(',',':')))
        for name in sorted(files):dest.writestr(name,src.read(name))
    run('real-sample-preview',['preview',path,'--output',WORK/'real-sample-preview','--formats','html','docx','pdf','--overwrite'])
    (WORK/'real-sample-selection.json').write_text(json.dumps({'source_keys':sorted(chosen),'counts':counts,'effective_question_types_preserved':1288},ensure_ascii=False,indent=2),encoding='utf-8')

if sys.argv[1]=='future':future()
elif sys.argv[1]=='sample':revision_and_sample()
else:raise ValueError(sys.argv[1])
