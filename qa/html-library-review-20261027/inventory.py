from pathlib import Path
import zipfile,json,collections,re
from lxml import html
ROOT=Path(__file__).resolve().parent
SOURCE=Path('D:/实验/wen/全部题库.zip')
with zipfile.ZipFile(SOURCE) as z:
 m=json.loads(z.read('manifest.json'))
groups=[]; inline=[]
for q in m['questions']:
 for p in q['pages']:
  d=html.fromstring('<main>'+p['html']+'</main>')
  for g in d.xpath('.//*[contains(concat(" ",normalize-space(@class)," ")," figure-group ")]'):
   groups.append({'q':q['id'],'page':p['id'],'id':g.get('data-figure-id'),'auto':g.get('data-auto-position'),'revision':g.get('data-layout-revision'),'style':g.get('style'),'images':[dict(i.attrib) for i in g.xpath('.//img')]})
  inline.extend([{'q':q['id'],'page':p['id'],**dict(i.attrib)} for i in d.xpath('.//img') if not i.xpath('ancestor::*[contains(concat(" ",normalize-space(@class)," ")," figure-group ")]')])
out={'questions':len(m['questions']),'pages':sum(len(q['pages']) for q in m['questions']),'groups':groups,'inline':inline}
(ROOT/'inventory.json').write_text(json.dumps(out,ensure_ascii=False,indent=2),encoding='utf-8')
print('questions/pages/groups/inline',out['questions'],out['pages'],len(groups),len(inline))
print('auto',collections.Counter(g['auto'] for g in groups))
print('revisions',collections.Counter((g['revision'] or '').split('-')[0] for g in groups))
print('inline classes',collections.Counter(g.get('class') for g in inline))
print('styles',collections.Counter(g['style'] for g in groups).most_common(8))
