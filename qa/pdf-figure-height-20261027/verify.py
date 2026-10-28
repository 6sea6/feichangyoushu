from pathlib import Path
import hashlib,json,logging
import pdfplumber
from PIL import Image,ImageDraw

logging.getLogger('pdfminer').setLevel(logging.ERROR)
ROOT=Path(__file__).resolve().parent
def inspect(path):
    with pdfplumber.open(path) as doc:
        images=[image for page in doc.pages for image in page.images]
        for number,page in enumerate(doc.pages,1):
            captions=[word for word in page.extract_words() if word['text'] in [f'第{i}题' for i in range(5,9)]]
            if len(captions)==4:
                candidates=[image for image in page.images if image['bottom']<=max(word['top'] for word in captions)+1]
                row=sorted(sorted(candidates,key=lambda image:image['bottom'],reverse=True)[:4],key=lambda image:image['x0'])
                break
        else:raise AssertionError('Feedback sample captions not found')
        return {'pages':len(doc.pages),'images':len(images),'centers':[(image['top']+image['bottom'])/2 for image in row],
                'caption_tops':[word['top'] for word in captions],
                'pixel_hashes':[hashlib.sha256(image['stream'].get_data()).hexdigest() for image in images],
                'dimensions':[(image['width'],image['height']) for image in images],
                'row_page':number,'row_top':min(image['top'] for image in row),
                'row_bottom':max(word['bottom'] for word in captions),'page_height':page.height}

before=inspect(ROOT.parent/'figure-spacing-20261027/preview/第2周周末作业.pdf')
after=inspect(ROOT/'preview/第2周周末作业.pdf')
assert before['pixel_hashes']==after['pixel_hashes']
assert before['images']==after['images']==29
assert before['pages']==after['pages']==5
width_delta=max(abs(x[0]-y[0]) for x,y in zip(before['dimensions'],after['dimensions']))
height_delta=max(abs(x[1]-y[1]) for x,y in zip(before['dimensions'],after['dimensions']))
# Skia snaps moved bitmap edges to the print pixel grid; the CSS millimetre sizes stay unchanged.
assert width_delta<.0001 and height_delta<=.751
assert max(after['centers'])-min(after['centers'])<.05
assert max(after['caption_tops'])-min(after['caption_tops'])<.05
for data in [before,after]:data.pop('pixel_hashes')
proof={'before':before,'after':after,'same_image_pixels':True,'max_width_rounding_pt':width_delta,'max_height_rounding_pt':height_delta}
(ROOT/'geometry-proof.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf-8')
contact=Image.new('RGB',(450*3,665*((after['pages']+2)//3)),'#ddd');draw=ImageDraw.Draw(contact)
for i in range(after['pages']):
    image=Image.open(ROOT/f'pdf-{i+1}.png').convert('RGB');image.thumbnail((450,640));x=(i%3)*450;y=(i//3)*665
    contact.paste(image,(x,y+25));draw.text((x+8,y+5),str(i+1),fill='black')
contact.save(ROOT/'contact.png')
image=Image.open(ROOT/f"pdf-{after['row_page']}.png");scale=image.height/after['page_height']
image.crop((75,int(after['row_top']*scale)-10,image.width-65,int(after['row_bottom']*scale)+12)).save(ROOT/'修正后的图片行.png')
print(json.dumps({'pages':after['pages'],'images':after['images'],'center_spread_pt':max(after['centers'])-min(after['centers']),'caption_spread_pt':max(after['caption_tops'])-min(after['caption_tops'])}))
