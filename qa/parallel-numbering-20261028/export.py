from pathlib import Path
import subprocess,json
r=Path.cwd();q=r/'qa/parallel-numbering-20261028';new=r/'.build/cargo-gnu/debug/feichang-math.exe';old=r/'.build/cargo-gnu/release/feichang-math.exe';dest=r/'成果/平行符号与题号修正-20261028';package=q/'selected.zip'
def run(exe,*args):
 p=subprocess.run([str(exe),*map(str,args)],capture_output=True,encoding='utf-8',timeout=60)
 print(' '.join(map(str,args[:2])),p.returncode,p.stderr[-1600:],flush=True)
 if p.returncode:raise RuntimeError(p.stderr)
run(new,'course','export-library','--data-dir',q/'selected-workspace','--output',package,'--report',q/'library-export.json')
run(old,'course','preview',package,'--output',q/'before','--formats','docx','pdf','--report',q/'before-export.json')
run(new,'course','preview',package,'--output',dest,'--formats','docx','pdf','--report',q/'after-export.json')
print('completed',dest,flush=True)
