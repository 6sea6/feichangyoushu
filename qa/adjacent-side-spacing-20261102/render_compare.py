from pathlib import Path
from PIL import Image,ImageChops,ImageOps,ImageDraw
from zipfile import ZipFile
import json,subprocess
Q=Path(__file__).resolve().parent;P=Q.parent/'short-flow-tail-20261102'
out=Q/'pages';out.mkdir(exist_ok=True)
inputs={'wps-before':Q/'before-wps.pdf','wps-after':Q/'wps/catalog-docx.pdf','native-before':P/'service-exports/catalog-pdf.pdf','native-after':Q/'service-exports/catalog-pdf.pdf'}
for n,p in inputs.items():
 subprocess.run(['pdftoppm','-f','2','-l','5','-scale-to','1000','-png',str(p),str(out/n)],check=True,capture_output=True)
for n,p in [('wps-basket',Q/'wps/basket-docx.pdf'),('native-basket',Q/'service-exports/basket-pdf.pdf')]:
 subprocess.run(['pdftoppm','-f','1','-l','1','-scale-to','1200','-singlefile','-png',str(p),str(Q/n)],check=True,capture_output=True)
result={}
for kind in ['wps','native']:
 result[kind]={}
 for page in range(2,6):
  a=Image.open(out/f'{kind}-before-{page}.png').convert('RGB');b=Image.open(out/f'{kind}-after-{page}.png').convert('RGB')
  diff=ImageChops.difference(a,b);box=diff.getbbox();result[kind][str(page)]={'pixel_identical':box is None,'different_bounds':box}
  assert box is None,(kind,page,box)
# The final native-only CSS change must not invalidate the WPS source rendering.
with ZipFile(Q/'service-exports/catalog-docx.docx')as a,ZipFile(Q/'service-exports-before-native-margins/catalog-docx.docx')as b:
 differences=[n for n in a.namelist()if a.read(n)!=b.read(n)]
 assert not(set(differences)-{'docProps/core.xml'}),differences
 result['final_word_vs_wps_source_changed_entries']=differences
contact=Image.new('RGB',(4*370,2*550),'#ddd');draw=ImageDraw.Draw(contact)
for row,kind in enumerate(['wps','native']):
 for col,page in enumerate(range(2,6)):
  im=Image.open(out/f'{kind}-after-{page}.png').convert('RGB');im.thumbnail((360,520))
  contact.paste(im,(col*370,row*550+24));draw.text((col*370+10,row*550+5),f'{kind} page {page}',fill='black')
contact.save(Q/'unchanged-pages-contact.png')
(Q/'page-comparison.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf8');print(json.dumps(result,ensure_ascii=False,indent=2))
