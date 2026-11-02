from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
Q=Path(__file__).resolve().parent;source=Path('D:/实验/wen/目前/初一年级数学学科期末模拟集中练习.docx')
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'};w=ns['w']
for name,reset_head in [('tail-only',False),('tail-and-head',True)]:
 with ZipFile(source)as z:
  d=E.fromstring(z.read('word/document.xml'));body=d.find('w:body',ns)
  table=next(t for t in body if t.tag=='{'+w+'}tbl'and'14.'in ''.join(t.xpath('.//w:t/text()',namespaces=ns))and'15.'in ''.join(t.xpath('.//w:t/text()',namespaces=ns)))
  last=table.findall('w:tr',ns)[-1]
  if not ''.join(last.xpath('.//w:t/text()',namespaces=ns))and not last.xpath('.//w:drawing',namespaces=ns):table.remove(last)
  picture_cell=table.xpath('./w:tr/w:tc[.//w:drawing]',namespaces=ns)[0]
  for s in picture_cell.xpath('.//w:spacing',namespaces=ns):
   if s.get('{'+w+'}after')=='113':s.set('{'+w+'}after','0')
   if s.get('{'+w+'}line')=='20':s.set('{'+w+'}line','1')
  if reset_head:
   p=next(p for p in body if p.tag=='{'+w+'}p'and''.join(p.xpath('.//w:t/text()',namespaces=ns)).startswith('16.'))
   p.find('w:pPr/w:spacing',ns).set('{'+w+'}before','0')
  with ZipFile(Q/(name+'.docx'),'w')as out:
   for n in z.namelist():out.writestr(n,E.tostring(d,xml_declaration=True,encoding='UTF-8',standalone=True)if n=='word/document.xml'else z.read(n))
