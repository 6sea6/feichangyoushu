@echo off
setlocal
chcp 65001 >nul
title Feichang Math - Source Development
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0migration\run-dev.ps1" %*
set "MATH_BANK_DEV_EXIT_CODE=%errorlevel%"
if not "%MATH_BANK_DEV_EXIT_CODE%"=="0" pause
exit /b %MATH_BANK_DEV_EXIT_CODE%
