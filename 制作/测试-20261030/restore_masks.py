from pathlib import Path
import fitz,json,io
from PIL import Image
W=Path('制作/测试-20261030');a=json.loads((W/'inventory.json').read_text(encoding='utf-8'));r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'));docs={it['id']:fitz.open(Path.home()/'Downloads'/(it['name']+'.pdf')) for it in a}
lookup={x['id']:x['xref'] for x in json.loads((W/'image-inventory.json').read_text(encoding='utf-8'))}
for x in r:
 x['xref']=lookup.get(x['id'],lookup['test6-p1-i15'])
 k=x['id'].split('-')[0];d=docs[k];pix=fitz.Pixmap(d,x['xref']);meta=d.extract_image(x['xref']);mask=meta.get('smask')
 if mask:
  if pix.alpha:pix=fitz.Pixmap(pix,0)
  pix=fitz.Pixmap(pix,fitz.Pixmap(d,mask))
 im=Image.open(io.BytesIO(pix.tobytes('png'))).convert('RGBA');bg=Image.new('RGBA',im.size,'white');bg.alpha_composite(im);im=bg.convert('RGB')
 if x['id'].startswith('test6-p1-q'):
  l,top,rr,bot=x['bbox'];im=im.crop((round((l-143.2)/344*im.width),0,round((rr-143.2)/344*im.width),im.height))
 im.save(x['original'])
print('restored masks and clean embedded images',len(r))
