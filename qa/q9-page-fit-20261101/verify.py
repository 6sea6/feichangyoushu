from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
from hashlib import sha256
import sqlite3,json,logging
import pdfplumber
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;P=Q.parent/'figure-layout-choice-20261101';R=Q.parents[1]
def load(p):return json.loads(p.read_text('utf-8'))
def db(p):
    with sqlite3.connect(p.resolve().as_uri()+'?mode=ro',uri=True)as c:
        return {n:sorted(map(repr,c.execute('SELECT * FROM "'+n.replace('"','""')+'"')))
                for n, in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
before=db(Q/'baseline.sqlite3');assert before==db(R/'dev-runtime/test-data/workspace/bank.sqlite3')
protected=load(Q/'protected.json')
for p,h in protected.items():assert sha256(Path(p).read_bytes()).hexdigest()==h,p
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
old_path=P/'service-exports/catalog-docx.docx';new_path=Q/'service-exports/catalog-docx.docx'
with ZipFile(old_path)as old,ZipFile(new_path)as new:
    a=E.fromstring(old.read('word/document.xml'));b=E.fromstring(new.read('word/document.xml'))
    removed=0;removed_terminators=0
    for table in a.xpath('./w:body/w:tbl[count(w:tr)=1][count(w:tr/w:tc)=3]',namespaces=ns):
        cells=table.findall('w:tr/w:tc',ns)
        if cells[2].xpath('.//w:drawing',namespaces=ns):
            for keep in cells[0].xpath('./w:p[1]/w:pPr/w:keepNext',namespaces=ns):
                keep.getparent().remove(keep);removed+=1
            last=cells[0][-1]
            if E.QName(last).localname=='p' and not last.xpath('.//w:t|.//w:drawing',namespaces=ns) and last.xpath('./w:pPr/w:spacing[@w:line="20"]',namespaces=ns):
                cells[0].remove(last);removed_terminators+=1
    assert removed==2,removed
    assert removed_terminators==2,removed_terminators
    separators=[p for p in a.xpath('./w:body/w:p[w:pPr/w:spacing[@w:line="1"]]',namespaces=ns)
                if not(E.QName(p.getprevious()).localname=='tbl' and E.QName(p.getnext()).localname=='tbl')]
    assert len(separators)==4,len(separators)
    for p in separators:p.getparent().remove(p)
    if E.tostring(a,method='c14n')!=E.tostring(b,method='c14n'):
        (Q/'unexpected-old.xml').write_bytes(E.tostring(a,pretty_print=True))
        (Q/'unexpected-new.xml').write_bytes(E.tostring(b,pretty_print=True))
        raise AssertionError('Document changes exceed the intended constraints and redundant paragraph removal')
    for n in old.namelist():
        if n.startswith('word/media/')or n=='word/styles.xml':assert old.read(n)==new.read(n),n
report=load(Q/'service-exports/report.json')
assert not report['visible_windows_created']
exports=report['exports'];assert len(exports)==4
assert exports[0]['page_fit']==exports[1]['page_fit']
assert exports[2]['page_fit']==exports[3]['page_fit']
assert exports[0]['page_fit']==load(P/'service-exports/report.json')['exports'][0]['page_fit']
native={}
for name in ['catalog-pdf','basket-pdf']:
    with pdfplumber.open(Q/'service-exports'/f'{name}.pdf')as d:
        native[name]={'pages':len(d.pages),'text':[p.extract_text()for p in d.pages]}
assert native['catalog-pdf']['pages']==5
assert native['basket-pdf']['pages']==1
result={'protected_tables':{k:len(v)for k,v in before.items()},'protected_files':len(protected),
        'docx_changes':{'removed_stem_option_bindings':removed,'removed_redundant_cell_terminators':removed_terminators,'removed_redundant_table_separators':len(separators)},'styles_media_math_sizes_and_answer_space_unchanged':True,
        'public_catalog_and_basket_exported':True,'native_pdf':native,
        'measurement':load(Q/'measurements.json'),'wps_visual_validation':'pending'}
(Q/'verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
print('Protected records/files unchanged:',len(before),'tables,',len(protected),'files')
print('DOCX differs only by two paragraph bindings and six redundant empty paragraphs; all content/geometry unchanged')
print('Native pages:',{k:v['pages']for k,v in native.items()})
