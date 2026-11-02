from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
from PIL import Image,ImageChops
import pdfplumber,json,re,logging
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent;P=Q.parent/'week8-rule-audit-20261102'
ns={'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
with ZipFile(Q/'交付/第8周-图组整体居中.docx')as z:
 root=E.fromstring(z.read('word/document.xml'));sizes=[(int(e.get('cx'))/36000,int(e.get('cy'))/36000)for e in root.xpath('//wp:extent',namespaces=ns)]
with pdfplumber.open(Q/'wps.pdf')as d:
 assert len(d.pages)==4
 images=[{'page':i+1,'left_mm':im['x0']*25.4/72,'right_mm':im['x1']*25.4/72,'top_mm':im['top']*25.4/72,'bottom_mm':im['bottom']*25.4/72,'width_mm':(im['x1']-im['x0'])*25.4/72,'height_mm':(im['bottom']-im['top'])*25.4/72}for i,p in enumerate(d.pages)for im in p.images]
 assert len(images)==len(sizes)==6
 errors=[]
 for im in images:
  best=min(sizes,key=lambda s:abs(s[0]-im['width_mm'])+abs(s[1]-im['height_mm']));err=max(abs(best[0]-im['width_mm']),abs(best[1]-im['height_mm']));assert err<.15;errors.append(err);sizes.remove(best)
 row=[im for im in images if im['page']==1];assert len(row)==2
 left=min(im['left_mm']for im in row)-17.5;right=192.5-max(im['right_mm']for im in row)
 assert abs(left-right)<.15,(left,right)
 centers=[(im['top_mm']+im['bottom_mm'])/2 for im in row];assert abs(centers[0]-centers[1])<.15
 a=d.pages[0].search(r'第\s*5\s*题')[0];b=d.pages[0].search(r'第\s*6\s*题')[0];assert abs(a['top']-b['top'])<.5
 assert re.sub(r'\s','',d.pages[1].extract_text()).startswith('10.')
caption_error=[]
for cap,im in zip([a,b],row):
 cap_center=(cap['x0']+cap['x1'])/2*25.4/72
 caption_error.append(abs(cap_center-(im['left_mm']+im['right_mm'])/2));assert caption_error[-1]<.15
unchanged=[i for i in [2,3,4]if ImageChops.difference(Image.open(Q/f'wps-{i}.png'),Image.open(P/f'wps-week8-{i}.png')).getbbox()is None]
assert unchanged==[2,3,4],unchanged
result={'status':'passed in inspected scope','pages':4,'outer_blank_mm':[left,right],'group_center_offset_mm':(left-right)/2,'picture_vertical_centers_mm':centers,'max_image_dimension_error_mm':max(errors),'caption_center_errors_mm':caption_error,'pages_2_to_4_pixel_identical_to_prior_wps':True,'all_picture_sizes_and_media_unchanged':True,'scope':'Normal catalog export rendered by user in WPS; first page reviewed, other pages pixel-identical to previously reviewed WPS pages. Microsoft Word not tested.'}
(Q/'wps-verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');v=json.loads((Q/'verification.json').read_text('utf-8'));v['wps_rendering']=result;(Q/'verification.json').write_text(json.dumps(v,ensure_ascii=False,indent=2),'utf-8')
print(json.dumps(result,ensure_ascii=False,indent=2))
