from pathlib import Path
import json,zipfile,copy,hashlib,re
from lxml import html
ROOT=Path(__file__).resolve().parent
SOURCE=Path('D:/实验/wen/全部题库-HTML排版修订.zip')
DEST=Path('D:/实验/wen/全部题库-方案三-340至440px.zip')
rows=json.loads((ROOT/'layouts.json').read_text(encoding='utf8'))
assert len(rows)==580 and sum(len(r['placements']) for r in rows)==660
assert all(r['passed'] for r in rows)
with zipfile.ZipFile(SOURCE) as src:
 m=json.loads(src.read('manifest.json'));before=copy.deepcopy(m);pages={p['id']:p for q in m['questions'] for p in q['pages']}
 for row in rows:
  p=pages[row['page']];old=html.fragment_fromstring(p['html'],create_parent='main');new=html.fragment_fromstring(p['html'],create_parent='main')
  text=new.xpath('.//div[contains(concat(" ",normalize-space(@class)," ")," qtext ")]')[0]
  text.getparent().replace(text,html.fromstring(row['qtext']))
  for f in row['placements']:
   g=new.xpath('.//div[@data-figure-id=$identity]',identity=f['id'])[0];pos=f['placement']
   style={}
   for item in g.get('style','').split(';'):
    if ':' in item:k,v=item.split(':',1);style[k.strip()]=v.strip()
   style.update({key:f'{pos[k]:.3f}px' for key,k in [('left','x'),('top','y'),('width','width')]})
   g.set('style',';'.join(f'{k}:{v}' for k,v in style.items()));g.set('data-layout-revision','scheme3-340-440-20261027-v1')
   for attr in list(g.attrib):
    if attr.startswith('data-auto-') or attr=='data-layout-overflow':del g.attrib[attr]
   spec=next(x for x in p['figures'] if x['id']==f['id']);spec['placement']=pos;spec['layout_revision']='scheme3-340-440-20261027-v1'
  assert old.text_content()==new.text_content(),f'Text changed: {p["id"]}'
  assert [dict(i.attrib) for i in old.xpath('.//img')]==[dict(i.attrib) for i in new.xpath('.//img')],f'Image reference changed: {p["id"]}'
  p['html']=''.join(html.tostring(el,encoding='unicode') for el in new)
 m['course']['revision']=13
 with zipfile.ZipFile(DEST,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as out:
  for item in src.infolist():out.writestr(copy.copy(item),json.dumps(m,ensure_ascii=False,separators=(',',':')).encode() if item.filename=='manifest.json' else src.read(item.filename))
 with zipfile.ZipFile(DEST) as result:
  assert result.namelist()==src.namelist()
  assert all(src.read(n)==result.read(n) for n in src.namelist() if n!='manifest.json')
 for a,b in zip(before['questions'],m['questions']):
  assert a['id']==b['id'] and a['source_key']==b['source_key'] and a.get('print_layout')==b.get('print_layout')
 assert before['chapters']==m['chapters'] and before['course']['catalog']==m['course']['catalog']
proof={'revision':13,'questions':len(m['questions']),'pages':len(pages),'rearranged_pages':len(rows),'figures':660,'text_and_image_attributes_preserved':True,'assets_and_originals_preserved':True,'print_metadata_preserved':True,'catalog_preserved':True,'sha256':hashlib.sha256(DEST.read_bytes()).hexdigest()}
(ROOT/'package-proof.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf8')
print('Package built and verified:',DEST,flush=True)
