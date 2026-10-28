from pathlib import Path
import sys,json,copy,collections,zipfile,hashlib,sqlite3
W=Path(__file__).resolve().parent;ROOT=W.parents[1];sys.path.insert(0,str(ROOT))
from backend.course_package import read_package,validate_document,canonical
from backend.catalog_structure import package_navigation,FIGURE_DEFAULTS,navigation_path,navigation_source
SOURCE=Path(r'E:\实验\文1\output\程序与全部数据-20261023-360\课程数据包');OUT=ROOT/'题库数据包';OUT.mkdir(exist_ok=True)
assert not (OUT/'全部题库-1263题-直接导入.zip').exists(), 'Refusing to overwrite an existing package'
files=sorted(SOURCE.glob('*.zip'),key=lambda p:('补充' in p.name,p.name))
parts=[read_package(p) for p in files]
aliases=json.loads((ROOT/'backend/legacy_catalog.json').read_text(encoding='utf-8'))['aliases']
counts={kind:collections.Counter() for kind in ['question','page','figure']}
for d,_ in parts:
    for q in d['questions']:
        counts['question'][q['id']]+=1
        for p in q['pages']:
            counts['page'][p['id']]+=1
            for f in p['figures']:counts['figure'][f['id']]+=1
combined=dict(format='math-bank-course',version=2,course=dict(id='math-complete-library',title='全部题库',revision=1,classroom=FIGURE_DEFAULTS,catalog=dict(source=dict(id='library-default',title='原有练习'),paths={},section_sources={})),chapters=[],questions=[],assets=[],originals=[])
binaries={};correspondence=[]
for document,assets in parts:
    prefix='c'+hashlib.sha256(document['course']['id'].encode()).hexdigest()[:10]+'-'
    def structural(key):return prefix+key
    def identity(kind,key):return prefix+key if counts[kind][key]>1 else key
    qmap={q['id']:identity('question',q['id']) for q in document['questions']}
    old_questions={q['id']:q for q in document['questions']}
    for chapter in document['chapters']:
        ch=dict(id=structural(chapter['id']),title=chapter['title'],lessons=[]);combined['chapters'].append(ch)
        for lesson in chapter['lessons']:
            le=dict(id=structural(lesson['id']),title=lesson['title'],sections=[]);ch['lessons'].append(le)
            for section in lesson['sections']:
                sid=structural(section['id']);le['sections'].append(dict(id=sid,title=section['title'],question_ids=[qmap[q] for q in section['question_ids']]))
                path,source=package_navigation(document['course'],chapter,lesson,section)
                if 'catalog' not in document['course']:
                    legacy=[]
                    for qid in section['question_ids']:
                        key='course:'+document['course']['id']+':'+qid
                        assert key in aliases,key
                        original=dict(source_key=aliases[key],title=old_questions[qid]['title'])
                        legacy.append((navigation_path(original),navigation_source(original)))
                    assert all(pair==legacy[0] for pair in legacy),section['id']
                    path,source=legacy[0]
                combined['course']['catalog']['paths'][sid]=path
                combined['course']['catalog']['section_sources'][sid]=source
    for q in document['questions']:
        new=copy.deepcopy(q);new['id']=qmap[q['id']]
        original_key='course:'+document['course']['id']+':'+q['id']
        new['source_key']=q.get('source_key',aliases.get(original_key,original_key))
        for p in new['pages']:
            p['id']=identity('page',p['id'])
            for f in p['figures']:f['id']=identity('figure',f['id']);f['asset_id']=structural(f['asset_id'])
        for spec in new.get('print_layout',{}).get('figures',[]):spec['id']=identity('figure',spec['id'])
        combined['questions'].append(new)
        correspondence.append(dict(course=document['course']['id'],original=q['id'],merged=new['id']))
    for item in document['assets']:combined['assets'].append({**item,'id':structural(item['id'])})
    for item in document['originals']:combined['originals'].append({**item,'id':structural(item['id']),'lesson_ids':[structural(i) for i in item['lesson_ids']]})
    for name,raw in assets.items():
        if name in binaries:assert binaries[name]==raw
        binaries[name]=raw
assert len(combined['questions'])==1263
assert len({q['source_key'] for q in combined['questions']})==len(combined['questions'])
package=OUT/'全部题库-1263题-直接导入.zip'
with zipfile.ZipFile(package,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as z:
    z.writestr('manifest.json',canonical(combined))
    for name,raw in binaries.items():z.writestr(name,raw)
with zipfile.ZipFile(package) as z:
    assert json.loads(z.read('manifest.json'))==combined
    assert all(z.read(name)==raw for name,raw in binaries.items())
import subprocess
subprocess.run([str(ROOT/'dev-runtime/feichang-math.exe'),'course','validate',str(package)],check=True)
(W/'correspondence.json').write_text(json.dumps(correspondence,ensure_ascii=False,indent=2),encoding='utf-8')
(W/'build.json').write_text(json.dumps(dict(package=str(package),questions=1263,assets=len(combined['assets']),originals=len(combined['originals']),sha256=hashlib.sha256(package.read_bytes()).hexdigest()),ensure_ascii=False,indent=2),encoding='utf-8')
print(json.dumps(dict(file=str(package),questions=1263,originals=len(combined['originals']),source_groups=list({s['title'] for s in combined['course']['catalog']['section_sources'].values()}))))
