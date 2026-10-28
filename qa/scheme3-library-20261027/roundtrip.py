from pathlib import Path
import subprocess,json,zipfile,hashlib
ROOT=Path(__file__).resolve().parent
EXE=ROOT.parents[1]/'dev-runtime/feichang-math.exe'
PACKAGE=Path('D:/实验/wen/全部题库-方案三-340至440px.zip')
DATA=ROOT/'isolated-final/workspace'
def run(name,*args):
 with (ROOT/(name+'.log')).open('wb') as f:
  r=subprocess.run([str(EXE),'course',*map(str,args)],stdout=f,stderr=subprocess.STDOUT)
 assert r.returncode==0,(name,(ROOT/(name+'.log')).read_text(encoding='utf-8')[-1200:])
 print(name,'PASS',flush=True)
assert not (DATA/'bank.sqlite3').exists(),'Fresh isolated workspace required'
run('import', 'import',PACKAGE,'--data-dir',DATA,'--report',ROOT/'import.json')
run('repeat','import',PACKAGE,'--data-dir',DATA,'--preview-only','--report',ROOT/'repeat.json')
counts=json.loads((ROOT/'repeat.json').read_text(encoding='utf-8'))['counts']
assert counts=={'new':0,'updated':0,'conflicts':0,'unchanged':1288},counts
run('reexport','export-library','--data-dir',DATA,'--output',ROOT/'roundtrip.zip','--overwrite')
with zipfile.ZipFile(PACKAGE) as a,zipfile.ZipFile(ROOT/'roundtrip.zip') as b:
 ma=json.loads(a.read('manifest.json'));mb=json.loads(b.read('manifest.json'))
 assert ma['questions']==mb['questions'],'Question/layout changed on import/export'
 assert ma['assets']==mb['assets'] and ma['originals']==mb['originals']
 assert all(a.read(n)==b.read(n) for n in a.namelist() if n!='manifest.json')
(ROOT/'roundtrip-proof.json').write_text(json.dumps({'repeat_counts':counts,'all_question_content_and_layout_preserved':True,'all_assets_and_originals_preserved':True},indent=2),encoding='utf-8')
print('Canonical import / repeat / reexport PASS',flush=True)
