from pathlib import Path
import fitz
from PIL import Image,ImageDraw
W=Path('qa/math-word-compat-20261030');d=fitz.open(W/'native-all175-word.pdf')
for n in [1,2,13,18,19,29]:d[n-1].get_pixmap(matrix=fitz.Matrix(1.4,1.4)).save(W/f'word-page-{n}.png')
for start in [0,15]:
 sheet=Image.new('RGB',(1500,5*430),'#dddddd');draw=ImageDraw.Draw(sheet)
 for i in range(start,min(start+15,len(d))):
  p=d[i].get_pixmap(matrix=fitz.Matrix(.5,.5));im=Image.frombytes('RGB',(p.width,p.height),p.samples);im.thumbnail((290,405));x=((i-start)%5)*300;y=((i-start)//5)*430;sheet.paste(im,(x,y+20));draw.text((x+5,y+3),f'Page {i+1}',fill='black')
 sheet.crop((0,0,1500,3*430)).save(W/f'word-overview-{start+1}.jpg')
print(len(d),'pages rendered')
