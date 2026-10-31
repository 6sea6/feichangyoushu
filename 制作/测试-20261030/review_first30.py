from pathlib import Path
import json,subprocess,sys
W=Path('制作/测试-20261030');r=json.loads((W/'figure-inputs.json').read_text(encoding='utf-8'))
subprocess.run([sys.executable,str(W/'prepare_review.py'),*[x['id'] for x in r[:30]]],check=True,stdout=open(W/'review-build.log','w',encoding='utf-8'))
