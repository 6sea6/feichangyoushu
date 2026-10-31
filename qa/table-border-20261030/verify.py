from pathlib import Path
from zipfile import ZipFile
from lxml import etree
import sqlite3,json,hashlib,re,logging,subprocess,shutil
from PIL import Image
import pdfplumber,numpy as np
logging.getLogger('pdfminer').setLevel(logging.ERROR)
ROOT=Path(__file__).resolve().parents[2];QA=Path(__file__).resolve().parent
report={'renders':{}}
for folder,name,pdf in [('word-accepted','real',QA/'word-accepted/real.pdf'),('word-accepted','boundary',QA/'word-accepted/boundary.pdf'),('native-real','real',QA/'native-real/prototype.pdf'),('native-boundary','boundary',QA/'native-boundary/prototype.pdf')]:
    output=QA/'review'/folder;output.mkdir(parents=True,exist_ok=True)
    subprocess.run([shutil.which('pdftoppm'),'-scale-to','1600','-png',str(pdf),str(output/name)],check=True,capture_output=True)
    with pdfplumber.open(pdf) as d:
        record={'pages':len(d.pages)}
        if name=='real':
            page=d.pages[0];tables=page.find_tables();assert len(tables)>=3
            assert abs(tables[0].bbox[1]-tables[1].bbox[1])<1.
            positions=[];image=np.asarray(Image.open(output/(name+'-1.png')).convert('L'));sx=image.shape[1]/page.width;sy=image.shape[0]/page.height
            for i,table in enumerate(tables[:2],1):
                assert all(len(row.cells)==9 for row in table.rows[:2]),'Missing table columns or border'
                box=(table.bbox[0],table.rows[0].bbox[1],table.bbox[2],table.rows[1].bbox[3]);label=max(page.search(f'表{i}'),key=lambda x:x['top'])
                assert label['top']>box[3]
                center_error=abs((label['x0']+label['x1']-box[0]-box[2])/2);assert center_error<1.5,center_error
                densities=[]
                for x in [box[0],box[2]]:
                    column=round(x*sx);strip=image[round(box[1]*sy)+3:round(box[3]*sy)-3,column-2:column+3]
                    densities.append(float((strip.min(axis=1)<128).mean()))
                assert min(densities)>.97,densities
                positions.append({'columns':9,'caption_below':True,'caption_center_error_pt':round(center_error,3),'vertical_edges_dark_coverage':densities})
            record['tables']=positions
        else:
            text='\n'.join(page.extract_text() or '' for page in d.pages);groups=[int(n) for n in re.findall(r'第\s*(\d+)\s*组',text)]
            assert sorted(groups)==list(range(1,35));assert all(page.search('组别') for page in d.pages)
            labels=[i+1 for i,page in enumerate(d.pages) if page.search('表9')];assert labels==[len(d.pages)]
            assert '表格之后的正文必须保留' in text
            record.update(rows_once=34,repeated_headers=True,caption_last_page=True)
        report['renders'][folder+'/'+name]=record
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main','m':'http://schemas.openxmlformats.org/officeDocument/2006/math'}
def document(path):
    with ZipFile(path) as z:return etree.fromstring(z.read('word/document.xml'))
before=document(QA/'before/双表与单表.docx');after=document(QA/'accepted/real.docx')
assert [etree.tostring(n) for n in before.xpath('//m:oMath',namespaces=ns)]==[etree.tostring(n) for n in after.xpath('//m:oMath',namespaces=ns)]
assert before.xpath('//w:t/text()',namespaces=ns)==after.xpath('//w:t/text()',namespaces=ns)
source=json.loads((QA/'source.json').read_text('utf-8'));assert hashlib.sha256(Path(source['file']).read_bytes()).hexdigest()==source['sha256']
c=sqlite3.connect((ROOT/'dev-runtime/test-data/workspace/bank.sqlite3').as_uri()+'?mode=ro',uri=True)
current={str(i):hashlib.sha256(raw.encode()).hexdigest() for i,raw in c.execute('select id,payload from questions')};c.close()
assert current==json.loads((QA/'live-before.json').read_text('utf-8'))
protected=json.loads((ROOT/'qa/table-pair-20261030/before.json').read_text('utf-8'))['protected']
for filename,digest in protected.items():
    with Path(filename).open('rb') as f:assert hashlib.file_digest(f,'sha256').hexdigest()==digest,filename
report.update(formulas_and_text_unchanged=True,live_questions_unchanged=len(current),protected_files_unchanged=len(protected),source_file_unchanged=True)
(QA/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
Image.open(QA/'review/word-accepted/real-1.png').crop((80,283,1050,414)).save(QA/'review/fixed-tables.png')
delivery=QA/'交付';delivery.mkdir(exist_ok=True)
for src,name in [(QA/'accepted/real.docx','双表与单表-修正版.docx'),(QA/'native-real/prototype.pdf','双表与单表-修正版.pdf'),(QA/'word-accepted/real.pdf','双表与单表-WPS渲染.pdf')]:shutil.copyfile(src,delivery/name)
print(json.dumps(report,ensure_ascii=False))
