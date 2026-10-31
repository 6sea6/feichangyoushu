"""Independent print acceptance inputs; never opens a user workspace database."""
from pathlib import Path
import copy, hashlib, json, sys

ROOT = Path(__file__).resolve().parents[2]
QA = Path(__file__).resolve().parent
WORK = ROOT / '制作/测试-20261030'
MODE = sys.argv[1] if len(sys.argv) > 1 else 'before'

manifest = json.loads((WORK/'manifest.json').read_text('utf-8-sig'))
if MODE == 'before':
    (QA/'source-before.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2), 'utf-8')
    state = {str(p): hashlib.sha256(p.read_bytes()).hexdigest()
             for directory in [Path('D:/实验/wen/样例'), Path('D:/实验/wen/目前')]
             for p in directory.iterdir() if p.is_file()}
    state.update({str(Path(a['candidate'])): hashlib.sha256(Path(a['candidate']).read_bytes()).hexdigest()
                  for a in json.loads((WORK/'assets.json').read_text('utf-8-sig'))})
    (QA/'protected-sha256.json').write_text(json.dumps(state, ensure_ascii=False, indent=2), 'utf-8')

if MODE=='release':
    previous=json.loads((ROOT/'qa/word-q10-20261030/build-manifest-v5.json').read_text('utf-8-sig'))
    originals={o['id']:o['src'] for o in previous['originals']}
    for original in manifest['originals']:
        original['src']=originals[original['id']]
        assert Path(original['src']).is_file()
else:
    selected = {'第14周周末作业', '初一年级数学学科期末模拟集中练习', '月考02试卷'}
    for chapter in manifest['chapters']:
        chapter['lessons'] = [l for l in chapter['lessons'] if l['title'] in selected]
    manifest['originals'] = []
sections = {s['id'] for c in manifest['chapters'] for l in c['lessons'] for s in l['sections']}
manifest['catalog']['paths'] = {k:v for k,v in manifest['catalog']['paths'].items() if k in sections}
(QA/f'{MODE}-manifest.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2), 'utf-8')
print(MODE, sum(len(s['questions']) for c in manifest['chapters'] for l in c['lessons'] for s in l['sections']))
