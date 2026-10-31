from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import sqlite3,json,hashlib,logging,shutil
import pdfplumber
logging.getLogger().setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;ROOT=Q.parents[1];LIVE=ROOT/'dev-runtime/test-data/workspace'
NS={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','a':'http://schemas.openxmlformats.org/drawingml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
def db(p):return sqlite3.connect(p.as_uri()+'?mode=ro',uri=True)
def rows(c,t):return c.execute('select * from '+t+' order by 1').fetchall()
def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def records(c):return {i:json.loads(raw)for i,raw in c.execute('select id,payload from questions')}
plan=json.loads((Q/'cleanup-plan-final.json').read_text('utf-8'));changed={p['id']for p in plan['patches']}
assert len(changed)==40 and plan['removed_markers']==43 and not plan['unresolved']
allowed={'pages','stem_html','plain_text','revision','updated_at'}
report={'questions':1487,'changed_questions':40,'removed_markers':43,'remaining_questions_unchanged':1447,'native':{},'word':{},'wps':'pending user-rendered PDFs'}
with db(Q/'baseline.sqlite3') as b,db(Q/'workspace-final/bank.sqlite3') as c,db(LIVE/'bank.sqlite3') as live:
    before=records(b);after=records(c);current=records(live);assert len(before)==len(after)==1487
    for i,a in before.items():
        z=after[i]
        if i not in changed:assert a==z,i
        else:
            assert {k:v for k,v in a.items()if k not in allowed}=={k:v for k,v in z.items()if k not in allowed},i
            assert z['revision']==a.get('revision',1)+1
            assert '▲' not in z['stem_html']
    live_done=(Q/'live-cleanup.json').exists()
    if live_done:
        for i,q in current.items():assert {k:v for k,v in q.items()if k!='updated_at'}=={k:v for k,v in after[i].items()if k!='updated_at'},i
        with db(Q/'live-before-cleanup.sqlite3') as backup:
            tables=[t for (t,) in backup.execute("select name from sqlite_master where type='table'")]
            for table in tables:assert rows(b,table)==rows(backup,table),table
            assert backup.execute('pragma integrity_check').fetchone()[0]=='ok'
            report['backup_main_tables']=len(tables)
        assert rows(c,'question_index')==rows(live,'question_index')
        assert rows(c,'workspace_meta')==rows(live,'workspace_meta')
    else:assert current==before,'live records differ from expected state'
    for (table,) in b.execute("select name from sqlite_master where type='table'"):
        if table not in ['questions','question_index','workspace_meta','baskets']:assert rows(b,table)==rows(c,table),table
        if table not in ['questions','question_index','workspace_meta'] or not live_done:assert rows(b,table)==rows(live,table),table
    report['live_cleanup_applied']=live_done
def docx(p):
    with ZipFile(p) as z:
        root=E.fromstring(z.read('word/document.xml'));rels={n.get('Id'):n.get('Target')for n in E.fromstring(z.read('word/_rels/document.xml.rels'))};pictures=[]
        for d in root.xpath('//w:drawing',namespaces=NS):
            ext=d.find('.//wp:extent',NS);blip=d.find('.//a:blip',NS);target=rels[blip.get('{'+NS['r']+'}embed')];target=target.lstrip('/')if target.startswith('/')else'word/'+target
            pictures.append((hashlib.sha256(z.read(target)).hexdigest(),int(ext.get('cx')),int(ext.get('cy'))))
        return root,pictures
output=Q/'service-exports';delivery=Q/'交付';delivery.mkdir(exist_ok=True)
for source,label in [('catalog','集中作业-目录'),('basket','占位功能-题篮')]:
    off,pictures0=docx(output/f'{source}-off-docx.docx');on,pictures1=docx(output/f'{source}-on-docx.docx')
    text=lambda r:''.join(r.xpath('//w:t/text()|//m:t/text()',namespaces=NS))
    clean=lambda t:''.join(t.replace('▲','').replace('开启','').replace('关闭','').split())
    assert pictures0==pictures1
    assert clean(text(off))==clean(text(on))
    assert '▲' not in text(off)
    markers=text(on).count('▲');assert markers>0
    assert [E.tostring(n,method='c14n')for n in off.xpath('//m:oMath',namespaces=NS)]==[E.tostring(n,method='c14n')for n in on.xpath('//m:oMath',namespaces=NS)]
    report['word'][source]={'markers_off':0,'markers_on':markers,'picture_bytes_and_dimensions_equal':True,'math_equal':True,'text_equal_except_markers_and_title':True}
    with pdfplumber.open(output/f'{source}-off-pdf.pdf') as a,pdfplumber.open(output/f'{source}-on-pdf.pdf') as b:
        assert len(a.pages)==len(b.pages)
        for left,right in zip(a.pages,b.pages):
            assert clean(left.extract_text()or'')==clean(right.extract_text()or'')
            assert [(i['x0'],i['top'],i['x1'],i['bottom'],i['srcsize'])for i in left.images]==[(i['x0'],i['top'],i['x1'],i['bottom'],i['srcsize'])for i in right.images]
        count=lambda d:sum((p.extract_text()or'').count('▲')for p in d.pages)
        assert count(a)==0 and count(b)==markers
        report['native'][source]={'pages_off':len(a.pages),'pages_on':len(b.pages),'markers_on':markers,'picture_geometry_equal':True}
    for state,word in [('off','不占位'),('on','加占位')]:
        for ext in ['docx','pdf']:
            origin=output/f'{source}-{state}-{ext}.{ext}';target=delivery/f'{label}-{word}.{ext}'
            if target.exists():assert target.read_bytes()==origin.read_bytes()
            else:shutil.copy2(origin,target)
classroom=(output/'classroom-html.html').read_text('utf-8')
assert '▲' not in classroom
assert 'min-width:3.5em' in classroom,'legacy screen line width was lost'
report['classroom']={'markers':0,'legacy_line_width_retained':True}
protected=json.loads((Q/'protected.json').read_text('utf-8'))
for p,sha in protected.items():assert digest(Path(p))==sha,p
report['protected_files_unchanged']=len(protected)
if (Q/'wps-verification.json').exists():
    report['wps']=json.loads((Q/'wps-verification.json').read_text('utf-8'))
    assert report['wps']['status']=='passed'
    for p,sha in report['wps']['files_sha256'].items():assert digest(Q/p)==sha,p
(Q/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(report,ensure_ascii=False))
