from pathlib import Path
from zipfile import ZipFile
from lxml import etree as E
import json,re,logging
import pdfplumber
logging.getLogger('pdfminer').setLevel(logging.ERROR)
Q=Path(__file__).resolve().parent
def pdf(path):
    with pdfplumber.open(path) as d:
        return {'pages':len(d.pages),'text':[''.join(re.sub(r'\s','',p.extract_text() or ''))for p in d.pages],
                'images':[{'page':i+1,'width_mm':(im['x1']-im['x0'])*25.4/72,'height_mm':(im['bottom']-im['top'])*25.4/72}
                          for i,p in enumerate(d.pages) for im in p.images]}
paper=pdf(Q/'wps-final-paper.pdf');boundary=pdf(Q/'wps-final-boundary.pdf')
assert paper['pages']==5 and boundary['pages']==2
def captions(d,nums):
    result={str(n):[i+1 for i,t in enumerate(d['text']) if f'第{n}题' in t]for n in nums}
    assert all(len(v)==1 for v in result.values()),result
    return {k:v[0] for k,v in result.items()}
paper['caption_pages']=captions(paper,[3,8,9,14])
boundary['caption_pages']=captions(boundary,[2,3,4,6,7,9,10])
assert paper['caption_pages']['8']==1
assert paper['caption_pages']['9']==2
assert '8.如图' in paper['text'][0] and '9.现有一段旧围墙' in paper['text'][1]
ns={'wp':'http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing'}
sizes=[]
with ZipFile(Q/'service-exports/catalog-docx.docx') as z:
    root=E.fromstring(z.read('word/document.xml'))
    sizes=[(int(e.get('cx'))/36000,int(e.get('cy'))/36000)for e in root.xpath('//wp:extent',namespaces=ns)]
assert len(sizes)==len(paper['images'])==9
errors=[]
remaining=sizes[:]
for im in paper['images']:
    best=min(remaining,key=lambda s:abs(s[0]-im['width_mm'])+abs(s[1]-im['height_mm']))
    error=max(abs(best[0]-im['width_mm']),abs(best[1]-im['height_mm']))
    assert error<0.15,(best,im,error)
    errors.append(error);remaining.remove(best)
native_paper=pdf(Q/'service-exports/catalog-pdf.pdf');native_boundary=pdf(Q/'service-exports/basket-pdf.pdf')
assert native_paper['pages']==paper['pages'] and native_boundary['pages']==boundary['pages']
native_captions=captions(native_paper,[8,9])
assert native_captions=={'8':1,'9':1}
result={'status':'historical-observation-superseded','superseded_by':'../q9-page-fit-20261101/README.md','wps_paper':paper,'wps_boundary':boundary,
        'native_caption_pages':native_captions,'word_image_dimension_max_error_mm':max(errors),
        'visual_pages_reviewed':{'wps_paper':[1,2,3,4,5],'wps_boundary':[1,2],
                                 'native_paper':[1,2,3,4,5],'native_boundary':[1,2]},
        'finding':'WPS q8 moved back to page 1 after independent-table separation; q9 stays beside its text on page 2. Native q8/q9 both page 1. No added pages, detached captions, overlap, or lost content found in the tested scope.',
        'microsoft_word':'not tested'}
(Q/'wps-verification.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8')
verification=json.loads((Q/'verification.json').read_text('utf-8'))
verification['wps_visual_validation']={'status':'historical-observation-superseded','superseded_by':'../q9-page-fit-20261101/README.md','pages':[paper['pages'],boundary['pages']],
    'paper_caption_pages':paper['caption_pages'],'native_caption_pages':native_captions,
    'image_dimension_max_error_mm':max(errors),'scope':'WPS only; see wps-verification.json for the reader difference'}
(Q/'verification.json').write_text(json.dumps(verification,ensure_ascii=False,indent=2),'utf-8')
print('Historical WPS observation (superseded):',paper['pages'],boundary['pages'],'pages; caption pages',paper['caption_pages'])
print('Maximum image dimension deviation:',round(max(errors),4),'mm')
