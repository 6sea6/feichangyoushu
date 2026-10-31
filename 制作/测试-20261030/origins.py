import fitz,json
from pathlib import Path
for k,n in [(1,'第14周周末作业'),(7,'第10周周末作业')]:
 d=fitz.open(Path.home()/'Downloads'/(n+'.pdf'))
 p=d[1]
 for b in p.get_text('dict')['blocks']:
  for l in b.get('lines',[]):
   s=l['spans'][0];t=''.join(x['text'] for x in l['spans'])
   if s['origin'][0]<80:print(k,s['origin'],t[:32])
