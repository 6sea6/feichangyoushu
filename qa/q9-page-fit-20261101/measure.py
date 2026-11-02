from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
from PIL import Image
import pdfplumber,json,logging
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
P=Q.parent/'figure-layout-choice-20261101'
with pdfplumber.open(P/'wps-final-paper.pdf') as pdf:
    first,second=pdf.pages[:2]
    scale=297/first.height
    body_bottom=(297-15.5)/scale
    chars1=[c for c in first.chars if c['top']<body_bottom and c['bottom']<body_bottom]
    end1=max([c['bottom'] for c in chars1]+[i['bottom']for i in first.images])
    words2=second.extract_words()
    print('Page2 first words',[(w['text'],round(w['top']*scale,2),round(w['bottom']*scale,2))for w in words2[:65]])
    next_heading=[w for w in words2 if w['text'].startswith('10.')]
    assert len(next_heading)==1,next_heading
    q9_bottom_limit=next_heading[0]['top']
    chars2=[c for c in second.chars if c['top']<q9_bottom_limit-1]
    images2=[i for i in second.images if i['top']<q9_bottom_limit-1]
    q9_top=min([c['top']for c in chars2]+[i['top']for i in images2])
    q9_bottom=max([c['bottom']for c in chars2]+[i['bottom']for i in images2])
    result={'page_height_mm':297,'body_bottom_mm':281.5,
            'page1_last_content_bottom_mm':end1*scale,
            'page1_available_mm':281.5-end1*scale,
            'reported_font_bbox_top_mm':q9_top*scale,'reported_font_bbox_bottom_mm':q9_bottom*scale,
            'reported_font_bbox_height_mm':(q9_bottom-q9_top)*scale,
            'q9_page_start_to_next_question_start_mm':q9_bottom_limit*scale-16.5,
            'page1_room_after_caption_2mm_and_two_1pt_terminators_mm':281.5-end1*scale-2-2*25.4/72-25.4/1440,
            'note':'OMML font bounding boxes extend below visible ink and overlap the next heading. Use raster ink and block intervals, not these font boxes, for layout evidence.'}
    for name,page in [('first',first),('second',second)]:
        result[name+'_images']=[{k:round(i[k]*scale,3)for k in ['x0','x1','top','bottom']}for i in page.images]
for filename in ['wps-final-paper-1.png','wps-final-paper-2.png']:
    image=Image.open(P/filename).convert('L')
    # Actual rendered ink. Exclude the footer and page margins.
    left,top,right,bottom=map(round,(17.5/210*image.width,16.5/297*image.height,192.5/210*image.width,281.5/297*image.height))
    if filename.endswith('-2.png'):bottom=round(q9_bottom_limit*scale/297*image.height-4)
    ink=image.crop((left,top,right,bottom)).point(lambda p:255 if p<180 else 0)
    bbox=ink.getbbox()
    result[filename]={'ink_top_mm':(bbox[1]+top)/image.height*297,
                      'ink_bottom_mm':(bbox[3]+top)/image.height*297}
ns={'w':'http://schemas.openxmlformats.org/wordprocessingml/2006/main'}
with ZipFile(P/'service-exports/catalog-docx.docx') as z:
    root=E.fromstring(z.read('word/document.xml'))
    body=root.find('w:body',ns)
    for i,e in enumerate(body):
        t=''.join(e.xpath('.//w:t/text()',namespaces=ns))
        if t.startswith(('8.','9.','10.')):
            result[f'block-{i}']={'type':E.QName(e).localname,'text_start':t[:80]}
            for j,p in enumerate(e.xpath('.//w:p',namespaces=ns)):
                print(i,j,''.join(p.xpath('.//w:t/text()',namespaces=ns))[:55],E.tostring(p.find('w:pPr',ns),encoding='unicode'))
print(json.dumps(result,ensure_ascii=False,indent=2))
(Q/'measurements.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
