import json,re,collections
from pathlib import Path
from lxml import html
p=Path('制作/测试-20261030/manifest.json');m=json.loads(p.read_text(encoding='utf-8'));allowed=set(re.search(r'const BODY_ATTRIBUTES: &str = "([^"]+)"',Path('crates/core/src/course_validation.rs').read_text(encoding='utf-8'))[1].split());bad=collections.Counter()
for c in m['chapters']:
 for l in c['lessons']:
  for s in l['sections']:
   for q in s['questions']:
    for pg in q['pages']:
     t=html.fromstring('<div>'+pg['html']+'</div>')
     for e in t.iter():
      for a in e.attrib:
       if a not in allowed:bad[a]+=1
print(bad)
