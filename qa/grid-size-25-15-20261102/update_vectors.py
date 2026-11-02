"""Update only automatic short-grid reference vectors for the explicit policy.
Ordinary figures, manual widths, solution grids and all inputs stay unchanged.
"""
from pathlib import Path
from copy import deepcopy
import json,shutil
Q=Path(__file__).resolve().parent;R=Q.parents[1]
p=R/'crates/core/src/print_rules/fixtures/legacy_rules.json'
assert not (Q/'legacy_rules.before.json').exists()
shutil.copy2(p,Q/'legacy_rules.before.json')
data=json.loads(p.read_text('utf-8'));before=deepcopy(data);changes=[]
references={'simple':37.5,'standard':42.5,'complex':47.5}
for i,c in enumerate(data['sizes']):
    if c['role']!='grid' or c.get('width_mm')is not None or c['kind']not in ['选择题','填空题']:continue
    w,h=c['pixels'];reference=references[c.get('complexity')or'complex']
    expected=[round(reference*w/max(w,h),6),round(reference*h/max(w,h),6)]
    changes.append({'index':i,'before':c['expected'],'after':expected})
    c['expected']=expected
assert len(changes)==9
check=deepcopy(data)
for change in changes:check['sizes'][change['index']]['expected']=change['before']
assert check==before
p.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n','utf-8')
(Q/'vector-changes.json').write_text(json.dumps(changes,ensure_ascii=False,indent=2),'utf-8')
for path,old,new in [
    (R/'数据包协议.md','选择/填空乘1.30，大题乘1.15，最长边分别为39/44.2/49.4mm','选择/填空乘1.25，大题乘1.15，最长边分别为37.5/42.5/47.5mm'),
    (Path('C:/Users/MSI-NB/.codex/skills/create-math-data-package/references/workflow.md'),'选择/填空等比放大30%（39/44.2/49.4mm）','选择/填空等比放大25%（37.5/42.5/47.5mm）')]:
    content=path.read_bytes();assert content.count(old.encode())==1,path
    path.write_bytes(content.replace(old.encode(),new.encode()))
print('Updated 9 automatic short-grid vectors; all other vectors and inputs unchanged')
