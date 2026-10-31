"""Static HTML checks and actual PDF/WPS page evidence; no browser execution."""
from pathlib import Path
import json,re,logging
from zipfile import ZipFile
import pdfplumber
from lxml import etree,html
from PIL import Image
import numpy as np
logging.getLogger('pdfminer').setLevel(logging.ERROR)
QA=Path(__file__).resolve().parent
NS={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
report={'word':[],'pdf':[],'html':{}}
for doc in (QA/'accepted').glob('*.docx'):
    with ZipFile(doc) as z:root=etree.fromstring(z.read('word/document.xml'))
    assert not root.xpath('//w:shd',namespaces=NS)
    report['word'].append({'file':doc.name,'no_cell_shading':True,'headers':len(root.xpath('//w:tblHeader',namespaces=NS))})
for folder in ['accepted','word-accepted']:
    for pdf in (QA/folder).glob('*.pdf'):
        with pdfplumber.open(pdf) as d:
            text='\n'.join(p.extract_text() or '' for p in d.pages)
            if pdf.name.startswith('题篮'):
                groups=[int(n) for n in re.findall(r'第\s*(\d+)\s*组',text)]
                assert sorted(groups)==list(range(1,35)),groups
                headers=[len(p.search('组别')) for p in d.pages]
                assert headers==[1]*len(d.pages),headers
                assert '表格之后的正文必须保留' in text
                first=d.pages[0];label=first.search('表9')[0];header=first.search('组别')[0]
                assert label['bottom']<header['top']
                record={'file':f'{folder}/{pdf.name}','pages':len(d.pages),'rows_once':34,'header_each_page':True,'caption_with_first_rows':True}
            else:
                assert len(d.pages)==1 and '如下表所示' in text
                assert len(d.pages[0].search('表1'))==2 and len(d.pages[0].search('表2'))==2
                assert not re.search('表3',text)
                record={'file':f'{folder}/{pdf.name}','pages':1,'double_table_captions':True,'single_table_unchanged':True}
            report['pdf'].append(record)
for p in (QA/'review').glob('*/*/page-*.png'):
    a=np.asarray(Image.open(p).convert('RGB')).astype('int16')
    assert int(np.count_nonzero(a.max(2)-a.min(2)>2))==0,p
source=(QA/'accepted/目录-双表与单表.html').read_text('utf-8');container=html.fromstring(source)
# Packed pages are inert JSON strings; decode them without executing the runtime.
pages=[json.loads(n.text) for n in container.xpath('//script[@type="application/json"]') if (n.get('id') or '').startswith('packed-page-')]
tree=html.fragment_fromstring(''.join(pages),create_parent='div')
tables=tree.xpath('.//table')
assert len(tables)==3,len(tables)
assert [t.xpath('./caption/text()') for t in tables]==[['表1'],['表2'],[]]
assert '如下表所示' in source
assert '.qtext table,.qtext td,.qtext th{background:#fff;color:#000}' in source
assert '.qtext td,.qtext th{border-color:#000}' in source
report['html']={'tables':3,'captions':['表1','表2'],'single_table_has_no_added_caption':True,'white_background_black_border_rules':True,'browser_visual_review':'blocked_by_file_protocol_policy'}
(QA/'output-verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(report,ensure_ascii=False))
