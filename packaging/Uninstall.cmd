@echo off
rem Removes ConsolePC. Approve the Windows admin prompt when it appears.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup\uninstall.ps1"
