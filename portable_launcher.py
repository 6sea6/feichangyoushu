"""Compatibility launcher for the current source application."""
from pathlib import Path
import subprocess

def main():
    raise SystemExit(subprocess.call(['powershell.exe','-NoProfile','-ExecutionPolicy','Bypass','-File',str(Path(__file__).resolve().with_name('start.ps1'))]))

if __name__ == '__main__':
    main()
