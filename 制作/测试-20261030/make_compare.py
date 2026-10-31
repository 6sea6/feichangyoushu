from pathlib import Path
from PIL import Image,ImageDraw
import json
W=Path('制作/测试-20261030');r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'))
for batch in range(6):
 rows=r[batch*10:(batch+1)*10];sheet=Image.new('RGB',(1400,10*340),'white');d=ImageDraw.Draw(sheet)
 for row,x in enumerate(rows):
  c=W/'enhanced'/(x['id']+'.png')
  if not c.exists():continue
  d.text((10,row*340+5),x['id']+'  ORIGINAL / ENHANCED',fill='black')
  for col,p in enumerate([Path(x['original']),c]):
   im=Image.open(p).convert('RGB');im.thumbnail((670,300));sheet.paste(im,(col*700+10,row*340+30))
 sheet.save(W/f'compare-{batch+1}.jpg')
