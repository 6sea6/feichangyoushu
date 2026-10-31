from pathlib import Path
import fitz,json
W=Path('制作/测试-20261030');a=json.loads((W/'inventory.json').read_text(encoding='utf-8'));out=[]
for it in a:
 d=fitz.open(Path.home()/'Downloads'/(it['name']+'.pdf'))
 for pi,p in enumerate(d):
  ims=p.get_image_info(xrefs=True)
  for j,im in enumerate(ims):out.append({'id':f'{it["id"]}-p{pi+1}-i{j+1}','xref':im['xref'],'bbox':[round(v,1) for v in im['bbox']]})
print(json.dumps(out,ensure_ascii=False,indent=1));(W/'image-inventory.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8')
r=json.loads((W/'transcription-report.json').read_text(encoding='utf-8'));print([(x['id'],x.get('warnings',x.get('error'))) for x in r if x.get('warnings') or x.get('error')])
