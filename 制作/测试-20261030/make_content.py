from pathlib import Path
import fitz,json,re,sys,copy,io,unicodedata,xml.etree.ElementTree as ET
from fontTools.ttLib import TTFont
from svglib.svglib import svg2rlg
sys.path.insert(0,str(Path.cwd()))
from backend.transcription import transcribe_svg
W=Path('制作/测试-20261030'); (W/'panels').mkdir(exist_ok=True)
NS='{http://www.w3.org/2000/svg}'; XL='{http://www.w3.org/1999/xlink}'
ET.register_namespace('',NS[1:-1]);ET.register_namespace('xlink',XL[1:-1])
inv=json.loads((W/'inventory.json').read_text(encoding='utf-8')); report=[]; lessons=[]; originals=[]
def flatten(root):
 out=ET.Element(root.tag,root.attrib)
 def walk(e,m):
  if e.tag==NS+'defs':out.append(copy.deepcopy(e));return
  tr=e.get('transform','');v=re.findall(r'[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?',tr)
  t=fitz.Matrix(*map(float,v)) if tr.startswith('matrix') and len(v)==6 else fitz.Matrix(1,1)
  m=t*m
  if e.tag in [NS+'g',NS+'svg']:
   for c in e:walk(c,m)
  else:
   c=copy.deepcopy(e);c.attrib.pop('clip-path',None);c.set('transform','matrix('+','.join(str(x) for x in m)+')');out.append(c)
 for c in root:walk(c,fitz.Matrix(1,1))
 return out
for item in inv:
 ident=item['id']; name=item['name'];src=Path.home()/'Downloads'/(name+'.pdf');d=fitz.open(src); starts=[]; roots=[]
 for pi,p in enumerate(d):
  rr=flatten(ET.fromstring(p.get_svg_image()))
  # Recover invalid Unicode from the embedded font's own cmap, by SVG font ID.
  maps={}
  for fx in p.get_fonts():
   try:
    ff=TTFont(io.BytesIO(d.extract_font(fx[0])[3]),fontNumber=0)
    maps[fx[4]]={ff.getGlyphID(v):unicodedata.normalize('NFKC',chr(c)) for c,v in ff.getBestCmap().items()}
   except Exception:pass
  for e in rr:
   if e.tag==NS+'use' and '\ufffd' in e.get('data-text',''):
    ref=e.get(XL+'href','');mm=re.search(r'font_(\d+)_(\d+)',ref)
    if mm:
     # MuPDF font IDs follow resource enumeration rather than xref IDs.
     gid=int(mm[2]);choices={v[gid] for v in maps.values() if gid in v}
     if len(choices)==1:e.set('data-text',next(iter(choices)))
  roots.append(rr)
  for b in p.get_text('dict')['blocks']:
   for l in b.get('lines',[]):
    s=l['spans'][0];t=''.join(x['text'] for x in l['spans']);mat=re.match(r'^(\d{1,2})[.．、]',t.strip())
    if mat and s['origin'][0]<100 and int(mat[1])<=25: starts.append((int(mat[1]),pi,s['origin'][0],s['origin'][1]))
 # parallel Q19 starts beyond the ordinary left margin
 if ident=='test7':starts.append((19,1,264,500.809))
 starts=sorted({n:(n,pi,x,y) for n,pi,x,y in starts}.values())
 assert [s[0] for s in starts]==list(range(1,26)),(ident,starts)
 qs=[]
 for ix,(n,pi,x,y) in enumerate(starts):
  nexts=starts[ix+1] if ix+1<len(starts) else (26,3,0,780)
  endpi=nexts[1];pages=[]
  for pno in range(pi,endpi+1):
   lo=y-13 if pno==pi else 65
   hi=nexts[3]-13 if pno==endpi else 780
   if hi<=lo+1:continue
   xmin,xmax=45,555
   if ident=='test7' and n in [18,19]:
    xmin,xmax=(45,255) if n==18 else (255,555); hi=670
   root=roots[pno]; panel=ET.Element(root.tag,root.attrib)
   for e in root:
    tag=e.tag.split('}')[-1]
    if tag=='defs':panel.append(copy.deepcopy(e));continue
    if tag=='path':
     solo=ET.Element(root.tag,root.attrib);solo.append(copy.deepcopy(e))
     dr=svg2rlg(io.BytesIO(ET.tostring(solo)));bb=dr.getBounds() if dr else None
     if bb:
      scale=dr.width/float(root.get('width'));xx0,yy0,xx1,yy1=[v/scale for v in bb]; h=float(root.get('height'));yy0,yy1=h-yy1,h-yy0
      if xmin<=xx0 and xx1<=xmax and lo<=yy0 and yy1<hi:panel.append(copy.deepcopy(e))
     continue
    if tag!='use':continue
    m=list(map(float,re.findall(r'[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?',e.get('transform',''))))
    if len(m)==6 and xmin<=m[4]<=xmax and lo<=m[5]<hi:panel.append(copy.deepcopy(e))
   fn=W/'panels'/f'{ident}-q{n}-p{pno+1}.svg';ET.ElementTree(panel).write(fn,encoding='utf-8')
   try:body,ev=transcribe_svg(fn,{})
   except Exception as ex:report.append({'id':f'{ident}-{n}','error':str(ex)});continue
   body=body.replace('。','.').replace('．','.')
   # Remove original section headings; source labels are preserved in number metadata.
   body=re.sub(r'<p[^>]*>[一二三四五六]、.*?</p>','',body)
   if not body:continue
   pages.append({'id':f'{ident}-q{n}-p{len(pages)+1}','html':body,'layout':'text','figures':[]})
   report.append({'id':f'{ident}-q{n}','page':pno+1,'warnings':ev['warnings'],'recovered':ev['glyph_recovered']})
  qs.append({'id':f'{ident}-q{n}','source_key':f'course:g7-tests-20261030:{ident}-q{n}','number':str(n),'question_type':'选择题' if n<=10 else '填空题' if n<=16 else '解答题','sources':[{'file':str(src),'page':pi+1}],'pages':pages})
 secs=[{'id':f'{ident}-s{i}','title':t,'questions':[q for q in qs if a<=int(q['number'])<=b]} for i,(t,a,b) in enumerate([('一、选择题',1,10),('二、填空题',11,16),('三、解答题',17,25)],1)]
 lessons.append({'id':ident,'title':name,'sections':secs}); originals.append({'id':ident+'-original','title':name,'src':str(src),'lesson_ids':[ident]})
paths={s['id']:[{'id':'math-tests','title':'测试','kind':'course'},{'id':'g7-semester2-tests','title':'七年级第二学期','kind':'chapter'},{'id':l['id'],'title':l['title'],'kind':'lesson'},{'id':s['id'],'title':s['title'],'kind':'section'}] for l in lessons for s in l['sections']}
m={'id':'g7-tests-20261030','title':'七年级第二学期测试（7份）','chapters':[{'id':'g7-semester2-tests','title':'七年级第二学期','lessons':lessons}],'originals':originals,'catalog':{'source':{'id':'g7-tests-original','title':'原卷'},'paths':paths}}
(W/'manifest-draft.json').write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8');(W/'transcription-report.json').write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding='utf-8');print('questions',sum(len(s['questions']) for l in lessons for s in l['sections']));print('warnings',sum(bool(r.get('warnings') or r.get('error')) for r in report))
