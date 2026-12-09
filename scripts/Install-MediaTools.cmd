@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Install-MediaTools.ps1"
exit /b %errorlevel%
