<#
ConsolePC uninstaller. Double-click Uninstall.cmd rather than running this
directly.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$installDir = Join-Path $env:ProgramFiles "ConsolePC"
$taskName   = "ConsolePC Daemon"
$taskFolder = "\ConsolePC\"
$runKey     = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$shortcut   = Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs\ConsolePC.lnk"

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    (New-Object Security.Principal.WindowsPrincipal($id)).IsInRole(
        [Security.Principal.WindowsBuiltInRole]::Administrator)
}

if (-not (Test-Admin)) {
    Write-Host "Removing ConsolePC needs administrator rights. Approve the Windows prompt to continue."
    try {
        Start-Process powershell.exe -Verb RunAs -ArgumentList @(
            "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
        exit 0
    } catch {
        Write-Host "Uninstall cancelled: administrator rights weren't granted." -ForegroundColor Yellow
        exit 1
    }
}

try {
    Write-Host ""
    Write-Host "Removing ConsolePC" -ForegroundColor Cyan
    Write-Host ""

    # Don't keep the install folder busy while deleting it.
    Set-Location -Path $env:TEMP

    if (Get-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -ErrorAction SilentlyContinue) {
        Stop-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -Confirm:$false
        Write-Host "Removed the controller service."
    }
    Get-Process -Name "consolepc-daemon", "ConsolePC" -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    Remove-ItemProperty -Path $runKey -Name "ConsolePC" -ErrorAction SilentlyContinue
    Remove-Item -Path $shortcut -Force -ErrorAction SilentlyContinue

    if (Test-Path $installDir) {
        # This script (and Uninstall.cmd) may be running from the install
        # folder, so delete everything else now and the folder itself a few
        # seconds after this window closes.
        Get-ChildItem -Path $installDir -File |
            Where-Object { $_.Name -ne "Uninstall.cmd" } |
            Remove-Item -Force -ErrorAction SilentlyContinue
        Start-Process -FilePath "cmd.exe" -WindowStyle Hidden -ArgumentList @(
            "/c", "ping -n 6 127.0.0.1 >nul & rmdir /s /q `"$installDir`"")
        Write-Host "Removed $installDir"
    }

    Write-Host ""
    $answer = Read-Host "Also delete your ConsolePC settings and logs? (Y/N)"
    if ($answer -match "^[Yy]") {
        foreach ($dir in @(
                (Join-Path $env:APPDATA "com.consolepc.shell"),
                (Join-Path $env:LOCALAPPDATA "com.consolepc.shell"),
                (Join-Path $env:LOCALAPPDATA "ConsolePC"))) {
            Remove-Item -Path $dir -Recurse -Force -ErrorAction SilentlyContinue
        }
        Write-Host "Settings and logs deleted."
    }

    Write-Host ""
    Write-Host "ConsolePC has been removed." -ForegroundColor Green
} catch {
    Write-Host ""
    Write-Host "Uninstall failed: $($_.Exception.Message)" -ForegroundColor Red
}

Write-Host ""
Read-Host "Press Enter to close this window"
