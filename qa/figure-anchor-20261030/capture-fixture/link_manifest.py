from pathlib import Path
import json,re,copy
from lxml import html,etree
W=Path(__file__).parent.resolve();m=json.loads((W/'manifest-content.json').read_text(encoding='utf-8'))
assets=json.loads((W/'assets.json').read_text(encoding='utf-8'));byq={}
for x in assets:byq.setdefault(x['question'],[]).append(x)
composites={'test1-p4-i2':2,'test2-p3-i2':2,'test2-p4-i1':2,'test3-p1-i1':2,'test3-p4-i1':2,'test4-p3-i2':2,'test4-p4-i1':2,'test5-p1-i2':2,'test5-p3-i1':4,'test5-p4-i1':2,'test6-p1-q5':3,'test6-p4-i1':2,'test7-p4-i1':2}
options={'test1-q4','test3-q10','test7-q6'}
grids={'test1-p4-i1','test2-p2-i3','test3-p2-i1','test3-p3-i1','test4-p1-i2','test4-p3-i3','test4-p4-i2','test5-p1-i1','test5-p2-i1','test6-p1-q6','test6-p1-q10','test6-p2-i4','test7-p2-i1','test7-p2-i3'}
for lesson in m['chapters'][0]['lessons']:
 for sec in lesson['sections']:
  for q in sec['questions']:
   rows=byq.get(q['id'],[]);body=''.join(p['html'] for p in q['pages'])
   captured={f['id']:f for p in q['pages'] for f in p.get('figures',[])}
   anchor_ids=set(html.fromstring('<main>'+body+'</main>').xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," figure-anchor ")]/@data-figure-id'))
   assert anchor_ids<=captured.keys(), '采集插图须先声明对应图形实例'
   captured_hints={f['id']:f for f in q.get('print_layout',{}).get('figures',[])}
   body=body.replace('沿对角线前开','沿对角线剪开').replace('月水量超过','月用水量超过')
   root=html.fromstring('<main>'+body+'</main>')
   if q['id']=='test5-q9':
    root=html.fromstring('<main><p>利用边长为x的正方形和两边长为m、n的长方形，构造出如图所示的两个大正方形，则x的值为（　　）.</p><p>A. <math><mfrac><mn>55</mn><mn>2</mn></mfrac></math>　B. 25　C. <math><mfrac><mn>65</mn><mn>2</mn></mfrac></math>　D. 30</p></main>')
   if q['id']=='test4-q9':q['sources'].append(dict(q['sources'][0],page=2))
   if q['id'] in options:
    for p in list(root.xpath('.//p')):
     if ''.join(p.itertext()).strip() in ['A.','B.','C.','D.']:p.getparent().remove(p)
   blocks=[etree.tostring(c,encoding='unicode',method='html') for c in root]
   chunks=[];current=[];size=0;budget=300 if rows else 450
   for b in blocks:
    length=len(html.fromstring('<div>'+b+'</div>').text_content())
    if current and size+length>budget:chunks.append(current);current=[];size=0
    current.append(b);size+=length
   if current:chunks.append(current)
   pages=[];hints=[]
   for pi,chunk in enumerate(chunks):
    local_anchors=set(html.fromstring('<main>'+''.join(chunk)+'</main>').xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," figure-anchor ")]/@data-figure-id'))
    fs=[]
    for fi,row in enumerate(rows):
     aid=row['id'];fid=f'{q["id"]}-p{pi+1}-fig{fi+1}';candidate=row.get('candidate',str(W/'candidates'/aid/'revision-1.png'))
     anchored=[f for key,f in captured.items() if key in anchor_ids and f['asset_id']==aid]
     local=[f for f in anchored if f['id'] in local_anchors]
     if anchored:fid=local[0]['id'] if local else f'{q["id"]}-repeat-p{pi+1}-fig{fi+1}'
     f={'id':fid,'asset_id':aid,'src':candidate,'alt':row['title']+'题图'}
     if q['id'] in options:f['label']='ABCD'[fi]
     fs.append(f)
     role='option' if q['id'] in options else 'composite' if aid in composites else 'grid' if aid in grids else 'diagram'
     hint={'id':fid,'role':role,'complexity':'complex' if role in ['grid','composite'] else 'standard'}
     if aid in composites:hint['panel_grid']={'rows':1,'columns':composites[aid]}
     if anchored and anchored[0]['id'] in captured_hints:hint=dict(captured_hints[anchored[0]['id']],id=fid)
     hints.append(hint)
    markup=''.join(chunk)
    if pi and blocks:
     # Reuse the original introduction as editable continuation context.
     ie=html.fromstring(blocks[0]);ie.set('class',(ie.get('class','')+' continuation-context').strip());intro=etree.tostring(ie,encoding='unicode',method='html')
     if not intro.startswith('<table'):markup=intro+markup
    if len(chunks)>1 and pi==0:
     rr=html.fromstring('<main>'+markup+'</main>')
     if len(rr) and rr[0].tag=='p':rr[0].set('class',(rr[0].get('class','')+' continuation-context').strip())
     markup=''.join(etree.tostring(c,encoding='unicode',method='html') for c in rr)
    pages.append({'id':f'{q["id"]}-p{pi+1}','html':markup,'layout':'options' if q['id'] in options else 'bottom' if fs else 'text','figures':fs})
   q['pages']=pages
   assert anchor_ids<={f['id'] for p in pages for f in p['figures']}, '重分页面后题图插入引用丢失，请保留采集时的实例ID'
   if hints:q['print_layout']={'figures':hints}
m['classroom']={'figure_height':360,'figure_center_x':1080,'figure_top':340,'figure_right':1514,'figure_max_width':1250,'figure_text_gap':18}
(W/'manifest.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8')
print('manifest linked; awaiting current-candidate approval')
