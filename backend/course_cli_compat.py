"""Development compatibility launcher for the installed Rust course CLI only."""
from __future__ import annotations
import os
from pathlib import Path
import subprocess
import sys

def main(argv=None):
    arguments=list(sys.argv[1:] if argv is None else argv)
    requested=os.environ.get('MATH_BANK_DESKTOP_EXE')
    development=Path(__file__).resolve().parents[1]/'dev-runtime'/'feichang-math.exe'
    executable=Path(requested) if requested else development if development.is_file() else Path(os.environ.get('LOCALAPPDATA',''))/'Programs'/'斐常有数'/'feichang-math.exe'
    if not executable.is_absolute() or not executable.is_file():
        raise SystemExit('请将 MATH_BANK_DESKTOP_EXE 设为 Rust 应用 EXE 的绝对路径，或安装个人版。兼容包装不再调用 Python 排版。')
    paths={'--manifest','--assets','--output','--data-dir','--report','--require-layout-review'}
    if arguments and arguments[0] in {'validate','import','preview'} and len(arguments)>1 and not arguments[1].startswith('-'):
        arguments[1]=str(Path(arguments[1]).resolve())
    for index in range(1,len(arguments)):
        if arguments[index-1] in paths:
            arguments[index]=str(Path(arguments[index]).resolve())
    return subprocess.call([str(executable),'course',*(arguments or ['--help'])])

if __name__=='__main__':
    raise SystemExit(main())
