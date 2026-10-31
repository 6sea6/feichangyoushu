from pathlib import Path
import fitz,json
W=Path('制作/测试-20261030');(W/'original-figures').mkdir(exist_ok=True)
a=json.loads((W/'inventory.json').read_text(encoding='utf-8'));ims=json.loads((W/'image-inventory.json').read_text(encoding='utf-8'))
maps={1:{1:[7,4,4,4,4],2:[12,15],3:[20,21,22],4:[23,25]},2:{1:[9,7],2:[16,14,19],3:[21,22],4:[24]},3:{1:[8,9],2:[16,10,10,10,10],3:[19],4:[25]},4:{1:[8,3,9],2:[14],3:[20,21,22],4:[24,25]},5:{1:[5,9],2:[19,14],3:[20],4:[25]},6:{1:[None]*14+[5],2:[None,None,None,19],4:[24,25]},7:{1:[9,4,6,6,6,6],2:[12,15,20],4:[25]}}
records=[]
for k,it in enumerate(a,1):
 d=fitz.open(Path.home()/'Downloads'/(it['name']+'.pdf'))
 for pi,nums in maps[k].items():
  items=[im for im in ims if im['id'].startswith(f'test{k}-p{pi}-')]
  assert len(items)==len(nums),(k,pi)
  for im,n in zip(items,nums):
   if n is None:continue
   raw=d.extract_image(im['xref']);fn=W/'original-figures'/(im['id']+'.'+raw['ext']);fn.write_bytes(raw['image'])
   records.append({'id':im['id'],'original':str(fn.resolve()),'question':f'test{k}-q{n}','title':it['name']+' 第'+str(n)+'题','bbox':im['bbox']})
(W/'figure-inputs.json').write_text(json.dumps(records,ensure_ascii=False,indent=2),encoding='utf-8');print('raster figures',len(records))
