from pathlib import Path
import json,re
p=Path('制作/测试-20261030/manifest.json');m=json.loads(p.read_text(encoding='utf-8'));changes=0
for c in m['chapters']:
 for l in c['lessons']:
  for s in l['sections']:
   for q in s['questions']:
    for pg in q['pages']:
     pg['html'],n=re.subn(r'\s+(?:form|voffset)="[^"]*"','',pg['html']);changes+=n
p.write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8');print('removed unsupported MathML presentation attributes',changes)
