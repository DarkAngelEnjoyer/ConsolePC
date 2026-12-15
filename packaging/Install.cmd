@echo off
rem Installs ConsolePC. Approve the Windows admin prompt when it appears.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup\install.ps1"
