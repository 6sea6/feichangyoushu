from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import pdfplumber,re,json,logging,shutil
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
source=Path('D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx')
shutil.copy2(next((Q/'word-render').glob('*.pdf')),Q/'before.pdf')
with pdfplumber.open(Q/'before.pdf')as d:
 p=d.pages[1]
 last14=p.search('度数为')[0];last15=p.search('取值范围是')[0];first16=p.search('在平面直')[0]
 first15=next(c for c in p.chars if c['text']=='已'and 125<c['top']*25.4/72<135)
 caption=p.search(r'第\s*14\s*题')[0]
 rows={
  '14_to_15':{'previous_text_bottom_mm':last14['bottom']*25.4/72,'next_text_top_mm':first15['top']*25.4/72,'gap_mm':(first15['top']-last14['bottom'])*25.4/72},
  '15_to_16':{'previous_text_bottom_mm':last15['bottom']*25.4/72,'next_text_top_mm':first16['top']*25.4/72,'gap_mm':(first16['top']-last15['bottom'])*25.4/72},
  'caption_below_q15_text_mm':(caption['bottom']-last15['bottom'])*25.4/72,
  'note':'Measured text glyph bounding boxes in the actual WPS PDF; not a claim about directly configured paragraph spacing.'}
 print(json.dumps(rows,ensure_ascii=False,indent=2));print('images',[(im['top']*25.4/72,im['bottom']*25.4/72)for im in p.images])
 (Q/'measurements-before.json').write_text(json.dumps(rows,ensure_ascii=False,indent=2),'utf-8')
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
with ZipFile(source)as z:
 doc=E.fromstring(z.read('word/document.xml'))
 for p in doc.xpath('//w:p',namespaces=ns):
  t=''.join(p.xpath('.//w:t/text()',namespaces=ns))
  if re.match(r'^(14|15|16)\.',t):
   print('PARAGRAPH',t[:230])
   ancestor=p.getparent()
   while ancestor is not None and ancestor.tag!='{'+ns['w']+'}body':
    print(' IN',E.QName(ancestor).localname)
    if ancestor.tag=='{'+ns['w']+'}tbl':
     print('TABLE GRID',[e.get('{'+ns['w']+'}w')for e in ancestor.xpath('./w:tblGrid/w:gridCol',namespaces=ns)])
     for r in ancestor.xpath('./w:tr',namespaces=ns):
      print(' ROW',[( ''.join(c.xpath('.//w:t/text()',namespaces=ns))[:65],[{E.QName(k).localname:v for k,v in e.attrib.items()}for e in c.xpath('.//w:spacing',namespaces=ns)])for c in r.xpath('./w:tc',namespaces=ns)])
    ancestor=ancestor.getparent()
