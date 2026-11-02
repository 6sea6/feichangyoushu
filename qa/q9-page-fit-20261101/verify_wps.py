from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
from PIL import Image
import pdfplumber,json,re,logging
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
with pdfplumber.open(Q/'final-wps.pdf')as d:
    text=[re.sub(r'\s','',p.extract_text()or'')for p in d.pages]
    assert len(d.pages)==5
    assert '8.如图' in text[0] and '9.现有一段旧围墙' in text[0]
    assert '第8题' in text[0] and '第9题' in text[0]
    q9=text[0].split('9.现有一段旧围墙',1)[1]
    assert all(label in q9 for label in ['A.','B.','C.','D.'])
    # A caption alone does not prove that all options stayed with the question.
    assert text[1].startswith('10.'),text[1][:100]
    images=[{'page':i+1,'width_mm':(v['x1']-v['x0'])*25.4/72,'height_mm':(v['bottom']-v['top'])*25.4/72}
            for i,p in enumerate(d.pages) for v in p.images]
ns={'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
with ZipFile(Q/'service-exports/catalog-docx.docx')as z:
    root=E.fromstring(z.read('word/document.xml'))
    sizes=[(int(e.get('cx'))/36000,int(e.get('cy'))/36000)for e in root.xpath('//wp:extent',namespaces=ns)]
assert len(images)==len(sizes)==9
errors=[]
for image in images:
    best=min(sizes,key=lambda s:abs(s[0]-image['width_mm'])+abs(s[1]-image['height_mm']))
    error=max(abs(best[0]-image['width_mm']),abs(best[1]-image['height_mm']))
    assert error<0.15
    sizes.remove(best);errors.append(error)
im=Image.open(Q/'final-wps-1.png').convert('L')
box=tuple(round(v)for v in (17.5/210*im.width,16.5/297*im.height,192.5/210*im.width,281.5/297*im.height))
ink=im.crop(box).point(lambda v:255 if v<180 else 0).getbbox()
ink_bottom=(ink[3]+box[1])/im.height*297
result={'status':'passed in the inspected scope','pages':len(text),
        'q8_q9_complete_on_first_page':True,'second_page_starts_with_question_10':True,
        'first_page_last_visible_ink_mm':ink_bottom,'first_page_remaining_body_mm':281.5-ink_bottom,
        'image_dimension_max_error_mm':max(errors),'image_dimensions':images,
        'wps_pages_visually_reviewed':[1,2,3,4,5],
        'scope':'Normal catalog DOCX rendered by the user in WPS. Microsoft Word was not tested.'}
(Q/'wps-verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
verification=json.loads((Q/'verification.json').read_text('utf-8'));verification['wps_visual_validation']=result
(Q/'verification.json').write_text(json.dumps(verification,ensure_ascii=False,indent=2),'utf-8')
print('WPS:',len(text),'pages; q8/q9 including all four choices on page 1; page 2 starts with q10')
print('First-page remaining body space:',round(281.5-ink_bottom,2),'mm; image size max deviation:',round(max(errors),4),'mm')
