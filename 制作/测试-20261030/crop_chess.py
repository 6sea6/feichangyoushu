from pathlib import Path
from PIL import Image
import json
W=Path('制作/测试-20261030');r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'));x=next(x for x in r if x['id']=='test6-p1-q6')
src=Path(x['original']);target=src.with_stem(src.stem+'-region');Image.open(src).crop((10,13,236,126)).save(target);x['original']=str(target.resolve());x['candidate_input']=str((W/'enhanced'/'test6-p1-q6-region.png').resolve())
Image.open(W/'enhanced'/'test6-p1-q6.png').crop((76,114,1432,770)).save(x['candidate_input'])
(W/'figure-inputs.json').write_text(json.dumps(r,ensure_ascii=False,indent=2),encoding='utf-8')
a=json.loads((W/'assets.json').read_text(encoding='utf-8'));next(z for z in a if z['id']==x['id']).update(original=x['original'],candidate_input=x['candidate_input']);(W/'assets.json').write_text(json.dumps(a,ensure_ascii=False,indent=2),encoding='utf-8')
