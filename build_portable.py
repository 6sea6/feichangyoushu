"""Build a personal portable workspace without modifying source data."""
import argparse,hashlib,json,shutil,sqlite3,subprocess,sys,zipfile
from datetime import datetime
from pathlib import Path
from contextlib import closing
ROOT=Path(__file__).resolve().parent

def prepare_seed(source_dir,seed):
    source_dir,seed=Path(source_dir).resolve(),Path(seed).resolve()
    if seed.exists():raise ValueError('Seed destination must be new')
    seed.mkdir(parents=True)
    with closing(sqlite3.connect((source_dir/'bank.sqlite3').as_uri()+'?mode=ro',uri=True)) as original,closing(sqlite3.connect(seed/'bank.sqlite3')) as target:
        original.backup(target)
        if target.execute('PRAGMA integrity_check').fetchone()[0]!='ok':raise ValueError('Database integrity failed')
        tables={r[0] for r in target.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        counts={t:target.execute('SELECT COUNT(*) FROM '+t).fetchone()[0] for t in ('questions','datasets','baskets','snapshots','mistakes','jobs','settings') if t in tables}
    shutil.copytree(source_dir/'assets',seed/'assets')
    if (source_dir/'originals').is_dir():shutil.copytree(source_dir/'originals',seed/'originals')
    return counts

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    source_options=parser.add_mutually_exclusive_group()
    source_options.add_argument('--data-dir',type=Path,default=ROOT/'data')
    source_options.add_argument('--empty',action='store_true',help='Build the program only; create an empty workspace on first launch')
    args=parser.parse_args()
    stamp=datetime.now().strftime('%Y%m%d-%H%M%S');out=ROOT/'dist-portable';work=out/('build-work-feichang-'+stamp);seed=work/'seed'
    source=args.data_dir.resolve()/'bank.sqlite3'
    before=hashlib.sha256(source.read_bytes()).hexdigest() if not args.empty else None
    counts=prepare_seed(args.data_dir,seed) if not args.empty else {}
    command=[sys.executable,'-m','PyInstaller','--noconfirm','--clean','--onedir','--console','--name','斐常有数','--distpath',str(work/'dist'),'--workpath',str(work/'pyinstaller'),'--specpath',str(work)]
    resources=[(ROOT/'frontend/dist','frontend/dist'),(ROOT/'backend/touch_runtime.js','backend'),(ROOT/'backend/print_bodies.json','backend'),(ROOT/'backend/source_layouts.json','backend'),(ROOT/'backend/course_template','backend/course_template'),(ROOT/'backend/legacy_catalog.json','backend')]
    if not args.empty:resources.append((seed,'seed'))
    for path,target in resources:
        command+=['--add-data',str(path)+';'+target]
    for module in ('docx','latex2mathml','uvicorn','reportlab','svglib','playwright'):command+=['--collect-all',module]
    command.append(str(ROOT/'portable_launcher.py'));subprocess.run(command,cwd=ROOT,check=True)
    package=out/('斐常有数便携版-'+stamp);shutil.copytree(work/'dist/斐常有数',package)
    guide='斐常有数 Windows 便携版\n\n完整解压到可写目录，再双击“斐常有数.exe”。无需安装Python或Node。\n首次启动复制本次预装完整工作区，后续数据保存在程序旁data目录；已有data时不会覆盖。\nPDF导出使用本机Edge或Chrome；DOCX可用WPS或Word打开。\n数据备份ZIP用于“设置与备份→从备份恢复”；课程ZIP用于“资料导入”。\n关闭服务窗口即可停止；迁移现用记录请恢复完整备份或停止后复制data目录。\n\n本包预装：'+json.dumps(counts,ensure_ascii=False)+'\n'
    (package/'使用说明.txt').write_text(guide,encoding='utf-8-sig')
    if args.empty:
        (package/'使用说明.txt').write_text('斐常有数：仅程序版（不含题库数据）\n\n完整解压后双击“斐常有数.exe”。首次启动为空题库。\n全部题库或其他课程数据包ZIP在“资料导入”中直接选择，预览后确认导入，不需要先解压题库ZIP。\n工作区备份ZIP才使用“设置与备份→从备份恢复”。\n已有data目录时不会覆盖，360高度和来源分层规则已包含在程序中。\n',encoding='utf-8-sig')
    archive_path=out/(package.name+'.zip')
    with zipfile.ZipFile(archive_path,'w',zipfile.ZIP_DEFLATED,compresslevel=6) as archive:
        for file in package.rglob('*'):
            if file.is_file() and 'data' not in file.relative_to(package).parts:archive.write(file,Path(package.name)/file.relative_to(package))
    if not args.empty:assert hashlib.sha256(source.read_bytes()).hexdigest()==before,'Build source changed'
    result={'zip':str(archive_path),'package':str(package),'work':str(work),'seed':str(seed) if not args.empty else None,'includes_data':not args.empty,'source_sha256':before,'counts':counts,'bytes':archive_path.stat().st_size,'sha256':hashlib.sha256(archive_path.read_bytes()).hexdigest()}
    (out/('build-result-'+stamp+'.json')).write_text(json.dumps(result,ensure_ascii=False,indent=2),'utf-8');print(json.dumps(result,ensure_ascii=False),flush=True)

if __name__=='__main__':main()
