@echo off
setlocal
if "%~1"=="" (
  echo Usage: drag one DOCX onto this file, or run with a DOCX path.
  exit /b 2
)
if "%~2"=="" (
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0migration\convert-word-to-pdf.ps1" -DocumentPath "%~1"
) else (
  powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0migration\convert-word-to-pdf.ps1" -DocumentPath "%~1" -OutputDirectory "%~2"
)
exit /b %errorlevel%
