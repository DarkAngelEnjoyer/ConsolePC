<#
ConsolePC installer. Double-click Install.cmd rather than running this
directly; it starts PowerShell with the right options.

What it does:
  1. Checks this PC has what ConsolePC needs.
  2. Copies ConsolePC to C:\Program Files\ConsolePC.
  3. Registers the controller service (consolepc-daemon) to start at sign-in,
     with admin rights, so it can control and close games that run as admin.
  4. Adds ConsolePC to the Start menu, and to sign-in if you want.
#>
[CmdletBinding()]
param(
    # Set by ConsolePC's "Check for updates": no questions, keeps your
    # current choices, closes by itself.
    [switch]$Update
)

$ErrorActionPreference = "Stop"

# This script lives in setup\; the exes are one folder up.
$here       = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:ProgramFiles "ConsolePC"
$taskName   = "ConsolePC Daemon"
$taskFolder = "\ConsolePC\"
$daemonExe  = "consolepc-daemon.exe"
$shellExe   = "ConsolePC.exe"
$runKey     = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$shortcut   = Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs\ConsolePC.lnk"

function Test-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    (New-Object Security.Principal.WindowsPrincipal($id)).IsInRole(
        [Security.Principal.WindowsBuiltInRole]::Administrator)
}

# ---- Ask for admin rights (one Windows prompt) -------------------------------
if (-not (Test-Admin)) {
    Write-Host "ConsolePC needs administrator rights to install. Approve the Windows prompt to continue."
    try {
        $arguments = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
        if ($Update) { $arguments += "-Update" }
        Start-Process powershell.exe -Verb RunAs -ArgumentList $arguments
        exit 0
    } catch {
        Write-Host "Install cancelled: administrator rights weren't granted." -ForegroundColor Yellow
        exit 1
    }
}

try {
    Write-Host ""
    Write-Host "Installing ConsolePC" -ForegroundColor Cyan
    Write-Host ""

    # ---- 1. Checks ----------------------------------------------------------
    if (-not [Environment]::Is64BitOperatingSystem) {
        throw "ConsolePC needs 64-bit Windows 10 or 11."
    }
    foreach ($file in $daemonExe, $shellExe) {
        if (-not (Test-Path (Join-Path $here $file))) {
            throw "$file is missing. Extract the whole zip to a folder first, then run Install.cmd from that folder."
        }
    }
    if (-not (Test-Path (Join-Path $env:WINDIR "System32\vcruntime140.dll"))) {
        throw ("The Microsoft Visual C++ Redistributable (x64) isn't installed. Install it from " +
               "https://aka.ms/vs/17/release/vc_redist.x64.exe and run Install.cmd again.")
    }

    $warnings = @()
    $webview = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    $webviewKeys = @(
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$webview",
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$webview",
        "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$webview")
    $hasWebView = $false
    foreach ($key in $webviewKeys) {
        $pv = (Get-ItemProperty -Path $key -Name pv -ErrorAction SilentlyContinue).pv
        if ($pv -and $pv -ne "0.0.0.0") { $hasWebView = $true }
    }
    if (-not $hasWebView) {
        $warnings += ("Microsoft Edge WebView2 Runtime wasn't found, and ConsolePC's screen needs it. " +
                      "Install it from https://go.microsoft.com/fwlink/p/?LinkId=2124703")
    }
    if (-not (Get-ItemProperty -Path "HKCU:\Software\Valve\Steam" -Name SteamPath -ErrorAction SilentlyContinue)) {
        $warnings += "Steam isn't installed for this Windows account. ConsolePC lists Steam and Ubisoft Connect games."
    }

    # ---- 2. Stop any running copy (reinstall / update) ----------------------
    $existing = Get-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -ErrorAction SilentlyContinue
    if ($existing) {
        Write-Host "Stopping the running copy..."
        Stop-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -ErrorAction SilentlyContinue
    }
    Get-Process -Name "consolepc-daemon", "ConsolePC" -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    # ---- 3. Copy the files --------------------------------------------------
    Write-Host "Copying files to $installDir"
    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    foreach ($file in $daemonExe, $shellExe, "README.txt", "Uninstall.cmd") {
        $source = Join-Path $here $file
        if (Test-Path $source) { Copy-Item -Path $source -Destination $installDir -Force }
    }
    $setupDir = Join-Path $installDir "setup"
    New-Item -ItemType Directory -Force -Path $setupDir | Out-Null
    Copy-Item -Path (Join-Path $PSScriptRoot "uninstall.ps1") -Destination $setupDir -Force
    # Files from a downloaded zip are marked "from the internet"; clear that so
    # Windows doesn't block or warn about them every time they start.
    Get-ChildItem -Path $installDir -File -Recurse | Unblock-File

    # ---- 4. Controller service ----------------------------------------------
    Write-Host "Setting up the controller service"
    $user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $action = New-ScheduledTaskAction -Execute (Join-Path $installDir $daemonExe) -WorkingDirectory $installDir
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
    $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
    $settings = New-ScheduledTaskSettingsSet `
        -ExecutionTimeLimit ([TimeSpan]::Zero) `
        -AllowStartIfOnBatteries `
        -DontStopIfGoingOnBatteries `
        -StartWhenAvailable `
        -RestartCount 999 `
        -RestartInterval (New-TimeSpan -Minutes 1) `
        -MultipleInstances IgnoreNew `
        -Priority 4
    $task = New-ScheduledTask -Action $action -Trigger $trigger -Principal $principal -Settings $settings `
        -Description "ConsolePC controller service. Runs with admin rights so it can control and close games that run as admin."
    Register-ScheduledTask -TaskName $taskName -TaskPath $taskFolder -InputObject $task -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName -TaskPath $taskFolder

    # ---- 5. Start menu ------------------------------------------------------
    $wsh = New-Object -ComObject WScript.Shell
    $link = $wsh.CreateShortcut($shortcut)
    $link.TargetPath = Join-Path $installDir $shellExe
    $link.WorkingDirectory = $installDir
    $link.Description = "ConsolePC: your games, with just a controller"
    $link.Save()

    # ---- 6. Open at sign-in (optional; updates keep the earlier choice) ----
    if (-not $Update) {
        Write-Host ""
        $answer = Read-Host "Open ConsolePC automatically when you sign in to Windows? (Y/N)"
        if ($answer -match "^[Yy]") {
            Set-ItemProperty -Path $runKey -Name "ConsolePC" -Value "`"$(Join-Path $installDir $shellExe)`""
            Write-Host "ConsolePC will open when you sign in."
        } else {
            Remove-ItemProperty -Path $runKey -Name "ConsolePC" -ErrorAction SilentlyContinue
            Write-Host "OK. Open it from the Start menu: ConsolePC."
        }
    }

    # ---- 7. Open it now -----------------------------------------------------
    # Started through Explorer so it runs WITHOUT admin rights; games it
    # launches must not inherit admin rights.
    Start-Process -FilePath "explorer.exe" -ArgumentList "`"$(Join-Path $installDir $shellExe)`""

    Write-Host ""
    Write-Host "ConsolePC is installed." -ForegroundColor Green
    foreach ($warning in $warnings) {
        Write-Host ""
        Write-Host "Note: $warning" -ForegroundColor Yellow
    }
    Write-Host ""
    Write-Host "Before you play, change two Steam settings (see README.txt, 'Set up Steam')."
} catch {
    Write-Host ""
    Write-Host "Install failed: $($_.Exception.Message)" -ForegroundColor Red
}

Write-Host ""
if ($Update) {
    Start-Sleep -Seconds 4
} else {
    Read-Host "Press Enter to close this window"
}
