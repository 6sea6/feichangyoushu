from pathlib import Path
from zipfile import ZipFile
from lxml import etree
from PIL import Image
import sqlite3,json,hashlib,re,pdfplumber,logging,shutil
logging.getLogger('pdfminer').setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent;ROOT=QA.parents[1]
NS={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def verify_records(workspace):
    a=sqlite3.connect((QA/'baseline.sqlite3').resolve().as_uri()+'?mode=ro',uri=True);b=sqlite3.connect((workspace/'bank.sqlite3').resolve().as_uri()+'?mode=ro',uri=True)
    old=dict(a.execute('select id,payload from questions'));new=dict(b.execute('select id,payload from questions'));assert old.keys()==new.keys()
    changed=[i for i in old if old[i]!=new[i]];assert changed==[1309],changed
    x=json.loads(old[1309]);y=json.loads(new[1309]);fields=sorted(k for k in x.keys()|y.keys() if x.get(k)!=y.get(k));assert fields==['print_layout','revision','updated_at'],fields
    excluded={'questions','question_index','question_catalog','question_knowledge','question_methods','workspace_meta'}
    preserved=[]
    for table, in a.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%'"):
        if table not in excluded:
            assert a.execute('select * from "'+table+'" order by rowid').fetchall()==b.execute('select * from "'+table+'" order by rowid').fetchall(),table;preserved.append(table)
    a.close();b.close()
    protected=json.loads((QA/'protected.json').read_text('utf-8'))
    for path,digest in protected.items():
        with Path(path).open('rb') as f:assert hashlib.file_digest(f,'sha256').hexdigest()==digest,path
    return {'updated':1,'unchanged':len(old)-1,'changed_fields':fields,'personal_and_dataset_tables_unchanged':preserved,'protected_files_unchanged':len(protected)}
def verify_outputs():
    exports=QA/'service-exports';report={'pdf':{},'word':{},'word_visual_rendering':'not performed; no desktop/WPS control'}
    for name in ['catalog-native','basket-native']:
        with pdfplumber.open(exports/(name+'.pdf')) as d:
            assert len(d.pages)==1;page=d.pages[0];assert len(page.images)==2
            first,spare=sorted(page.images,key=lambda p:p['top']);assert abs(first['width']-spare['width'])<.01 and abs(first['height']-spare['height'])<.01
            captions=[x for x in page.search('备用图') if x['top']>=spare['bottom']];assert len(captions)==1
            third=page.search(r'\(3\)')[0];assert third['top']<=spare['top']
            report['pdf'][name]={'pages':1,'both_picture_size_mm':[round(first['width']*25.4/72,3),round(first['height']*25.4/72,3)],'spare_caption_below':True,'spare_remains_at_third_subquestion':True}
    main=next(f for p in json.loads((QA/'before-question.json').read_text('utf-8'))['course_layout'] for f in p['figures'] if f['id']=='week8-q21-p1-f1');png=(ROOT/'dev-runtime/test-data/workspace/assets'/main['src'].split('/')[-1]).read_bytes()
    formulas=[]
    for name in ['catalog-word','basket-word']:
        with ZipFile(exports/(name+'.docx')) as z:
            xml=etree.fromstring(z.read('word/document.xml'));extents=xml.xpath('//wp:extent',namespaces=NS);assert len(extents)==2 and dict(extents[0].attrib)==dict(extents[1].attrib)
            assert ''.join(xml.xpath('//w:t/text()',namespaces=NS)).count('备用图')==2 # title and external caption
            images=[z.read(n) for n in z.namelist() if n.startswith('word/media/')];assert images and all(v==png for v in images)
            formulas.append([etree.tostring(m) for m in xml.xpath('//m:oMath',namespaces=NS)])
            report['word'][name]={'two_equal_extents_emu':dict(extents[0].attrib),'media_matches_approved_main':True,'external_caption_present':True}
    assert formulas[0]==formulas[1]
    normalize=lambda s:re.sub(r'math-bank-[a-f0-9]{32}','math-bank-ID',s)
    assert normalize((exports/'classroom-before.html').read_text('utf-8'))==normalize((exports/'classroom-after.html').read_text('utf-8'))
    report['classroom_html_unchanged_except_session_id']=True
    tail=QA/'footer-check/service-exports/tail-native.pdf'
    with pdfplumber.open(tail) as d:
        caption_pages=[i for i,p in enumerate(d.pages) if p.search('备用图')];assert len(caption_pages)==1
        i=caption_pages[0];p=d.pages[i];caption=p.search('备用图')[0];assert any(im['bottom']<=caption['top'] and caption['top']-im['bottom']<20 for im in p.images)
        report['page_tail']={'pages':len(d.pages),'caption_page':i+1,'caption_shares_page_with_picture':True}
    return report
if __name__=='__main__':
    exports=QA/'service-exports'
    report=verify_outputs();report['live_workspace']=verify_records(ROOT/'dev-runtime/test-data/workspace');report['idempotence']=json.loads((QA/'live-repeat.json').read_text('utf-8'));report['build_sha256']=hashlib.sha256((ROOT/'dev-runtime/feichang-math.exe').read_bytes()).hexdigest();(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
    delivery=QA/'交付';delivery.mkdir(exist_ok=True)
    for source,target in [('catalog-word.docx','备用图-目录.docx'),('catalog-native.pdf','备用图-目录.pdf'),('basket-word.docx','备用图-题篮.docx'),('basket-native.pdf','备用图-题篮.pdf')]:shutil.copyfile(exports/source,delivery/target)
    with pdfplumber.open(exports/'catalog-native.pdf') as d:
        page=d.pages[0];canvas=Image.open(QA/'catalog-page.png');sx=canvas.width/page.width;sy=canvas.height/page.height;clips=[]
        for im in sorted(page.images,key=lambda x:x['top']):clips.append(canvas.crop((round((im['x0']-5)*sx),round((im['top']-3)*sy),round((im['x1']+5)*sx),round((im['bottom']+17)*sy))))
        preview=Image.new('RGB',(clips[0].width+clips[1].width+30,max(x.height for x in clips)), 'white');preview.paste(clips[0],(0,0));preview.paste(clips[1],(clips[0].width+30,0));preview.save(delivery/'同尺寸与外置图注.png')
    print(json.dumps(report,ensure_ascii=True))
