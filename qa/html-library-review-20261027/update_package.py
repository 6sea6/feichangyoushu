from pathlib import Path
import json,zipfile,re,hashlib,copy
from lxml import html
ROOT=Path(__file__).resolve().parent
SOURCE=Path('D:/实验/wen/全部题库.zip')
DEST=Path('D:/实验/wen/全部题库-HTML排版修订.zip')
repairs=json.loads((ROOT/'all-repairs.json').read_text(encoding='utf-8'))
with zipfile.ZipFile(SOURCE) as src:
 m=json.loads(src.read('manifest.json'));before=copy.deepcopy(m)
 pages={p['id']:p for q in m['questions'] for p in q['pages']}
 changed=[]
 for review in repairs:
  assert review['checked']['passed'],review['id']
  p=pages[review['page']];old=p['html']
  for f in review['placements']:
   position=f['placement'];identity=f['id']
   def patch_tag(match):
    tag=match[0]
    if not re.search(r'data-figure-id="'+re.escape(identity)+r'"',tag):return tag
    tag=re.sub(r'\sdata-auto-[\w-]+="[^"]*"','',tag)
    tag=re.sub(r'\sdata-layout-overflow="[^"]*"','',tag)
    if 'data-layout-revision=' in tag:
     tag=re.sub(r'data-layout-revision="[^"]*"','data-layout-revision="html-360-panels-20261027-v2"',tag)
    else:tag=tag[:-1]+' data-layout-revision="html-360-panels-20261027-v2">'
    style=';'.join(f'{key}:{position[k]:.3f}px' for key,k in [('left','x'),('top','y'),('width','width')])
    return re.sub(r'style="[^"]*"',f'style="{style}"',tag)
   p['html']=re.sub(r'<div\b[^>]*>',patch_tag,p['html'])
   declared=next(x for x in p['figures'] if x['id']==identity)
   declared['placement']=position
   declared['layout_revision']='html-360-panels-20261027-v2'
  if review['tableAdjusted']:
   def cell(match):
    tag=match[0]
    if 'style=' in tag:return re.sub(r'style="([^"]*)"',lambda a:'style="'+a[1]+';padding:4px 16px"',tag)
    return tag[:-1]+' style="padding:4px 16px">'
   p['html']=re.sub(r'<t[dh]\b[^>]*>',cell,p['html'])
  assert p['html']!=old
  a,b=html.fromstring('<main>'+old+'</main>'),html.fromstring('<main>'+p['html']+'</main>')
  assert a.text_content()==b.text_content(),'Text changed'
  assert [dict(i.attrib) for i in a.xpath('.//img')]==[dict(i.attrib) for i in b.xpath('.//img')],'Image changed'
  changed.append({'page':p['id'],'figures':review['placements'],'table_spacing_adjusted':review['tableAdjusted']})
 m['course']['revision']+=1
 with zipfile.ZipFile(DEST,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as out:
  for item in src.infolist():
   raw=json.dumps(m,ensure_ascii=False,separators=(',',':')).encode() if item.filename=='manifest.json' else src.read(item.filename)
   out.writestr(copy.copy(item),raw)
 with zipfile.ZipFile(DEST) as out:
  assert out.namelist()==src.namelist()
  assert all(src.read(i)==out.read(i) for i in src.namelist() if i!='manifest.json')
 for a,b in zip(before['questions'],m['questions']):
  assert a['id']==b['id'] and a['source_key']==b['source_key']
  assert a.get('print_layout')==b.get('print_layout')
proof={'source':str(SOURCE),'output':str(DEST),'questions':len(m['questions']),'pages':len(pages),'changed_pages':changed,'revision':m['course']['revision'],'all_asset_and_original_bytes_identical':True,'text_and_image_attributes_identical':True,'print_metadata_identical':True,'sha256':hashlib.sha256(DEST.read_bytes()).hexdigest()}
(ROOT/'package-changes.json').write_text(json.dumps(proof,ensure_ascii=False,indent=2),encoding='utf-8')
print('Updated',len(changed),'pages; revision',m['course']['revision'],'all original asset bytes and content retained',flush=True)
