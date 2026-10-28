"""Native v3 publication and isolated migration. Never opens the user's library for writing."""
from pathlib import Path
import subprocess,json,zipfile,hashlib,sqlite3,time,re,copy

WORK=Path(__file__).resolve().parent
ROOT=WORK.parents[1]
EXE=ROOT/'dev-runtime/feichang-math.exe'
STAGE=WORK/'staging-final/workspace'
TARGET='math-weekend-and-lesson-practice-20261012:weekend-homework:week7-q23'

def run(name,args,expected=0):
    started=time.monotonic()
    with (WORK/(name+'.log')).open('wb') as log:
        result=subprocess.run([str(EXE),'course',*map(str,args)],stdout=log,stderr=subprocess.STDOUT)
    assert result.returncode==expected,(name,result.returncode,(WORK/(name+'.log')).read_text(encoding='utf-8',errors='replace')[-1600:])
    print(name,'PASS',round(time.monotonic()-started,2),'s',flush=True)

def manifest(path):
    with zipfile.ZipFile(path) as z:return json.loads(z.read('manifest.json'))

def database(path):
    with sqlite3.connect(path/'bank.sqlite3') as db:
        questions={i:json.loads(p) for i,p in db.execute('select id,payload from questions')}
        tables={}
        for (name,) in db.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'"):
            if name in ['baskets','snapshots','mistakes','jobs','settings']:
                tables[name]=list(db.execute('select * from "'+name+'" order by rowid'))
    return questions,tables

def prepare():
    fixtures=ROOT/'qa/layout-review-20261026'
    approval=fixtures/'assets.json'
    asset=str(fixtures/'diagram.svg')
    maker={'id':'v3-native-fixture','title':'新版包验证','chapters':[{'id':'ch','title':'合成章','lessons':[{'id':'lesson','title':'合成课时','sections':[{'id':'section','title':'解答题','questions':[
        {'id':'plain','number':'1','source_key':'qa:v3:plain','pages':[{'id':'plain-main','html':'<p>计算：<math><mfrac><mn>1</mn><mn>2</mn></mfrac></math>＋1.</p>'}]},
        {'id':'positioned','number':'2','source_key':'qa:v3:positioned','pages':[{'id':'positioned-main','layout':'authored','classes':['text'],'html':f'<div class="qtext"><p>说明题图中的线段关系.</p></div><div class="figure-group" data-figure-id="positioned-figure" data-layout-revision="reviewed-v3" style="left:1040px;top:300px;width:320px"><img src="{asset}" alt="合成图形"></div>','figures':[{'id':'positioned-figure','asset_id':'fixture','src':asset,'alt':'合成图形','layout_revision':'reviewed-v3'}]}]},
        {'id':'continued','number':'3','source_key':'qa:v3:continued','pages':[{'id':'continued-main','html':'<p>已知条件：两条线段长度相等.</p><p>第一问：确定对应关系.</p>'},{'id':'continued-next','html':'<p class="continuation-context">已知条件：两条线段长度相等.</p><p>第二问：写出证明过程.</p>','layout':'right','figures':[{'id':'continued-figure','asset_id':'fixture','src':asset,'alt':'续页题图','placement':{'x':1040,'y':300,'width':340},'layout_revision':'continued-reviewed-v3'}]}]}
    ]}]}]}]}
    (WORK/'synthetic.json').write_text(json.dumps(maker,ensure_ascii=False,indent=2),encoding='utf-8')
    run('synthetic-build',['build','--manifest',WORK/'synthetic.json','--assets',approval,'--output',WORK/'synthetic.zip','--overwrite'])
    run('synthetic-preview',['preview',WORK/'synthetic.zip','--output',WORK/'synthetic-preview','--formats','html','docx','pdf','--overwrite'])
    run('legacy-rejected',['validate',ROOT/'题库数据包/全部题库-1263题-直接导入-修正版.zip'],1)

def publish():
    run('candidate-export',['export-library','--data-dir',STAGE,'--output',WORK/'candidate-v3.zip','--overwrite','--report',WORK/'build-report.json'])
    candidate=WORK/'candidate-v3.zip'
    doc=manifest(candidate);before=copy.deepcopy(doc)
    assert doc['version']==3 and len(doc['questions'])==1288
    target=next(q for q in doc['questions'] if q['source_key']==TARGET)
    changes=0
    for page in target['pages']:
        pattern=r'(求证：)(<i\b[^>]*>)D(</i>\s*为\s*<i\b[^>]*>CE</i>\s*的中点)'
        page['html'],count=re.subn(pattern,r'\1\2F\3',page['html']);changes+=count
    assert changes==1,('Expected the single confirmed correction',changes)
    assert all(a==b for a,b in zip(before['questions'],doc['questions']) if a['source_key']!=TARGET)
    corrected=WORK/'corrected-v3.zip'
    with zipfile.ZipFile(candidate) as source,zipfile.ZipFile(corrected,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as destination:
        for item in source.infolist():
            raw=json.dumps(doc,ensure_ascii=False,separators=(',',':')).encode() if item.filename=='manifest.json' else source.read(item.filename)
            if item.filename!='manifest.json':assert hashlib.sha256(raw).hexdigest()==Path(item.filename).stem
            destination.writestr(item.filename,raw)
    run('corrected-validate',['validate',corrected])
    old,personal=database(STAGE)
    run('isolated-migrate',['migrate',corrected,'--data-dir',STAGE,'--report',WORK/'isolated-migration.json'])
    new,after=database(STAGE)
    assert set(old)==set(new) and all(old[i]['source_key']==new[i]['source_key'] for i in old)
    assert all(old[i].get('notes')==new[i].get('notes') for i in old)
    assert personal==after,'Personal tables changed'
    assert all(q.get('content_version')==3 and q.get('package_baseline') for q in new.values())
    run('isolated-repeat',['import',corrected,'--data-dir',STAGE,'--preview-only','--report',WORK/'isolated-repeat.json'])
    assert json.loads((WORK/'isolated-repeat.json').read_text(encoding='utf-8'))['counts']=={'new':0,'updated':0,'conflicts':0,'unchanged':1288}
    final=ROOT/'题库数据包/全部题库-1288题-v3.zip'
    run('publish-export',['export-library','--data-dir',STAGE,'--output',final,'--overwrite','--report',WORK/'published-report.json'])
    published=manifest(final)
    assert published['questions']==doc['questions'],'Re-export changed canonical content'
    assert published['assets']==doc['assets'] and published['originals']==doc['originals']
    run('published-repeat',['import',final,'--data-dir',STAGE,'--preview-only','--report',WORK/'published-repeat.json'])
    assert json.loads((WORK/'published-repeat.json').read_text(encoding='utf-8'))['counts']=={'new':0,'updated':0,'conflicts':0,'unchanged':1288}
    (WORK/'isolated-proof.json').write_text(json.dumps({'questions':len(new),'ids_and_source_keys_preserved':True,'personal_tables_preserved':list(personal),'notes_preserved':True,'same_package_unchanged':1288,'canonical_reexport_identical':True,'assets':len(doc['assets']),'originals':len(doc['originals']),'correction':{'source_key':TARGET,'pages':len(target['pages']),'only_change':'D to F in midpoint clause'},'zip':str(final),'sha256':hashlib.sha256(final.read_bytes()).hexdigest()},ensure_ascii=False,indent=2),encoding='utf-8')

if __name__=='__main__':
    import sys
    if sys.argv[1]=='prepare':prepare()
    elif sys.argv[1]=='publish':publish()
    else:raise ValueError(sys.argv[1])
