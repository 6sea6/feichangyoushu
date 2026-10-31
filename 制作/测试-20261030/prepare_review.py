from pathlib import Path
import json,sys,argparse
W=Path(__file__).parent.resolve()
sys.path.insert(0,r'C:/Users/MSI-NB/.codex/skills/create-math-data-package/scripts')
from prepare_candidate import prepare_candidate
sys.path.insert(0,r'C:/Users/MSI-NB/.codex/skills/create-touch-math-courseware/scripts')
import image_review
rows=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'))
assets=W/'assets.json'
if not assets.exists():assets.write_text(json.dumps(rows,ensure_ascii=False,indent=2),encoding='utf-8')
current={x['id']:x for x in json.loads(assets.read_text(encoding='utf-8'))}
done=[]
for row in rows:
 ident=row['id'];raw=Path(row.get('candidate_input',str(W/'enhanced'/(ident+'.png'))));final=W/'final-figures'/(ident+'.png')
 if not raw.exists():continue
 if not final.exists():prepare_candidate(raw,final)
 if not current[ident].get('candidate'):
  image_review.register(argparse.Namespace(assets=assets,id=ident,candidate=final,method='ai',prompt_file=None))
 done.append(ident)
checked=set(sys.argv[1:])
for ident in checked:
 image_review.reviewed(argparse.Namespace(assets=assets,id=ident,notes='对照原图核对字母、数值、交点、线型、角标及图形完整性；生成后按共享脚本去底纹并裁白边.'))
current=json.loads(assets.read_text(encoding='utf-8'))
selected=[x['id'] for x in current if x.get('candidate') and x.get('selfCheck')=='passed']
if selected:
 image_review.build(argparse.Namespace(assets=assets,output=W/'题图审批.html',review_id='g7-tests-20261030-images',title='七年级第二学期测试 · 题图审批',only=selected,checks=None,source_html=None,state=None))
print('available',len(done),'total',len(rows))
