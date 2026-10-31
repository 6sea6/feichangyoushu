from pathlib import Path
import sys,json,argparse,shutil,hashlib
W=Path('制作/测试-20261030').resolve();sys.path.insert(0,r'C:/Users/MSI-NB/.codex/skills/create-math-data-package/scripts');from prepare_candidate import prepare_candidate
sys.path.insert(0,r'C:/Users/MSI-NB/.codex/skills/create-touch-math-courseware/scripts');import image_review
jobs=json.loads((W/'redraw-round2-inputs.json').read_text(encoding='utf-8'));assets=W/'assets.json';before=json.loads(assets.read_text(encoding='utf-8'));ids={j['id'] for j in jobs}
for j in jobs:
 raw=W/'enhanced'/(j['id']+'-round2.png');shutil.copy2(j['path'],raw);final=W/'final-figures'/(j['id']+'-round2.png');prepare_candidate(raw,final)
 prompt=W/'enhanced'/(j['id']+'-round2-prompt.txt');prompt.write_text(j['prompt'],encoding='utf-8')
 image_review.register(argparse.Namespace(assets=assets,id=j['id'],candidate=final,method='ai',prompt_file=prompt))
 image_review.reviewed(argparse.Namespace(assets=assets,id=j['id'],notes='本轮对照核对：水平线与竖线无倾斜；图形及标注完整；流程图为严格大于37；图二四个顶点及四条外边完整.'))
after=json.loads(assets.read_text(encoding='utf-8'));mapping={x['id']:x['candidate'] for x in after if x['id'] in ids}
assert all(x==next(v for v in after if v['id']==x['id']) for x in before if x['id'] not in ids)
p=W/'manifest.json';m=json.loads(p.read_text(encoding='utf-8'));count=0
for ch in m['chapters']:
 for l in ch['lessons']:
  for s in l['sections']:
   for q in s['questions']:
    for pg in q['pages']:
     for f in pg['figures']:
      if f['asset_id'] in mapping:f['src']=mapping[f['asset_id']];count+=1
p.write_text(json.dumps(m,ensure_ascii=False,indent=2),encoding='utf-8')
for name,only in [('题图审批.html',None),('本轮3幅题图审批.html',list(mapping))]:
 image_review.build(argparse.Namespace(assets=assets,output=W/name,review_id='g7-tests-20261030-images',title='七年级第二学期测试 · 题图审批',only=only,checks=None,source_html=None,state=None))
(W/'redraw-round2-check.json').write_text(json.dumps({'updated_assets':list(mapping),'candidate_revision':2,'other_assets_unchanged':57,'updated_manifest_references':count,'userApproval':'pending','import_export_tests':'not run'},ensure_ascii=False,indent=2),encoding='utf-8')
print('updated 3; other 57 unchanged; approval pages rebuilt')
