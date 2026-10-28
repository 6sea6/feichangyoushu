from pathlib import Path
from PIL import Image,ImageDraw,ImageFont
import json,sys
root=Path(__file__).resolve().parent/(sys.argv[1] if len(sys.argv)>1 else 'before')
audit=json.loads((root/'audit.json').read_text(encoding='utf-8'))['records']
selected=[r for r in audit if (not r['passed'] if '--issues' in sys.argv else True)]
font=ImageFont.truetype('C:/Windows/Fonts/arial.ttf',16)
out=root/('issues-contact' if '--issues' in sys.argv else 'contact');out.mkdir(exist_ok=True)
for offset in range(0,len(selected),24):
 batch=selected[offset:offset+24];sheet=Image.new('RGB',(1920,6*294),'#bbb')
 draw=ImageDraw.Draw(sheet)
 for n,r in enumerate(batch):
  x=n%4*480;y=n//4*294
  im=Image.open(root/'screens'/f'{r["index"]:04d}.jpg');im.thumbnail((480,270));sheet.paste(im,(x,y+24))
  draw.text((x+4,y+3),f'{r["index"]} {r["id"]} '+('FAIL' if not r['passed'] else ''),font=font,fill='red' if not r['passed'] else 'black')
 sheet.save(out/f'{offset//24:03d}.jpg',quality=88)
print(out,len(selected),'pages',len(list(out.glob('*.jpg'))),'sheets')
