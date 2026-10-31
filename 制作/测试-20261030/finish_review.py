from pathlib import Path
import json,shutil,subprocess,sys
from lxml import html
W=Path('制作/测试-20261030').resolve();r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'));a=json.loads((W/'assets.json').read_text(encoding='utf-8'));am={x['id']:x for x in a};inv={x['id']:x['name'] for x in json.loads((W/'inventory.json').read_text(encoding='utf-8'))};m=json.loads((W/'manifest.json').read_text(encoding='utf-8'));qs={q['id']:q for l in m['chapters'][0]['lessons'] for s in l['sections'] for q in s['questions']}
repair=W/'enhanced/test7-p1-i3-v2.png';shutil.copy2(Path(r'C:/Users/MSI-NB/.codex/generated_images/01a188c6-4ad1-78a0-b957-eb5daa74b1bf/exec-4599cd11-86e1-49a4-9149-e64a1b5871d3.png'),repair)
for row in r:
 if row['id']=='test7-p1-i3':row['candidate_input']=str(repair)
 key=row['question'];n=key.split('-q')[1];row['title']=inv[key.split('-')[0]]+' 第'+n+'题';row['lesson']=inv[key.split('-')[0]];row['label']='第'+n+'题';row['alt']=row['title']+'原图'
 if key in ['test1-q4','test3-q10','test7-q6']:
  members=[x for x in r if x['question']==key];row['label']+=' 选项'+'ABCD'[members.index(row)]
 row['context']=html.fromstring('<div>'+''.join(p['html'] for p in qs[key]['pages'])+'</div>').text_content()
 am[row['id']].update({k:v for k,v in row.items() if k not in ['candidate','candidateRevision','selfCheck','userApproval']})
(W/'figure-inputs.json').write_text(json.dumps(r,ensure_ascii=False,indent=2),encoding='utf-8');(W/'assets.json').write_text(json.dumps(a,ensure_ascii=False,indent=2),encoding='utf-8')
with (W/'review-build-final.log').open('w',encoding='utf-8') as log:subprocess.run([sys.executable,str(W/'prepare_review.py'),*[x['id'] for x in r]],check=True,stdout=log)
subprocess.run([sys.executable,str(W/'link_manifest.py')],check=True)
(W/'image-prompts.txt').write_text('Tool: built-in image_gen.imagegen. Each of the 60 source figures was edited separately.\nMain prompt: Faithfully enhance the exact existing mathematics exam figure; remove gray paper/noise and lightly sharpen fine lines and labels on pure white; preserve every mathematical detail, coordinates, values, labels, arrows, ticks, shaded regions, solid/dashed lines, intersections, angle symbols, panels, proportions and topology; do not solve, complete, add dots or auxiliary lines.\nRepair test7-p1-i3: preserve the hollow circle at -1 and restore the explicit filled dot at 2, with original gray shading and number-line labels.\nSources are retained read-only; algorithm cleanup and border cropping use shared prepare_candidate.py before registration.\n',encoding='utf-8')
print('review ready',len(r),(W/'题图审批.html').stat().st_size)
