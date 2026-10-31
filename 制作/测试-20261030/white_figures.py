from pathlib import Path
import fitz,json
W=Path('制作/测试-20261030');a=json.loads((W/'inventory.json').read_text(encoding='utf-8'));r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'));docs={it['id']:fitz.open(Path.home()/'Downloads'/(it['name']+'.pdf')) for it in a};out=[]
for x in r:
 k,p,i=x['id'].split('-');pi=int(p[1:])-1
 if x['id']=='test6-p1-i15':
  for n,(l,rr) in zip([5,6,10],[(143.2,250),(250,365),(365,487.2)]):
   v=dict(x,id=f'test6-p1-q{n}',question=f'test6-q{n}',bbox=[l,728.5,rr,811.2]);out.append(v)
 else:out.append(x)
for x in out:
 k,p,*_=x['id'].split('-');pi=int(p[1:])-1;fn=W/'original-figures'/(x['id']+'.png');docs[k][pi].get_pixmap(matrix=fitz.Matrix(3,3),clip=fitz.Rect(x['bbox']),alpha=False).save(fn);x['original']=str(fn.resolve())
(W/'figure-inputs.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8');print(len(out))
