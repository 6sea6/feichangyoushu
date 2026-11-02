from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import json,pdfplumber,logging,re
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;P=Q.parent/'short-flow-tail-20261102'
out={}
for label,file in [('current-original',P/'before-wps.pdf'),('latest-fixed-short-tail',P/'after-wps.pdf')]:
 with pdfplumber.open(file)as d:
  p=d.pages[0]
  def box(s):
   r=p.search(s)[0];return {k:r[k]*25.4/72 for k in ['x0','x1','top','bottom']}
  q8=box(r'8\.');q9=box(r'9\.');cap8=box(r'第\s*8\s*题');cap9=box(r'第\s*9\s*题')
  pics=[{k:im[k]*25.4/72 for k in ['x0','x1','top','bottom']}for im in p.images if im['top']>p.height/2]
  # The four final choice labels before question 9 belong to question 8.
  labels=[r for r in p.search(r'[ABCD]\.')if q8['top']*72/25.4<r['top']<q9['top']*72/25.4]
  last_options=max(r['bottom']for r in labels)*25.4/72
  out[label]={'q8_number':q8,'q9_number':q9,'caption8':cap8,'caption9':cap9,'pictures':pics,'q8_option_label_bottom_mm':last_options,'q8_options_to_q9_text_mm':q9['top']-last_options,'caption8_to_q9_text_mm':q9['top']-cap8['bottom'],'caption8_to_q9_image_mm':pics[-1]['top']-cap8['bottom'],'q9_image_above_q9_text_mm':q9['top']-pics[-1]['top']}
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
with ZipFile(P/'service-exports/catalog-docx.docx')as z:
 d=E.fromstring(z.read('word/document.xml'))
 for p in d.xpath('//w:p',namespaces=ns):
  t=''.join(p.xpath('.//w:t/text()',namespaces=ns))
  if re.match(r'^[89]\.',t):
   table=p
   while table is not None and table.tag!='{'+ns['w']+'}tbl':table=table.getparent()
   print(t[:100],{E.QName(k).localname:v for k,v in p.find('w:pPr/w:spacing',ns).attrib.items()},'table grid',[e.get('{'+ns['w']+'}w')for e in table.xpath('./w:tblGrid/w:gridCol',namespaces=ns)])
(Q/'measurements.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(out,ensure_ascii=False,indent=2))
