<#
.SYNOPSIS
    Registers consolepc-daemon as an elevated Scheduled Task that starts at logon.

.DESCRIPTION
    Running the daemon at high integrity lets SendInput reach elevated windows
    and lets the kill chord terminate elevated games (UIPI would block both
    from a normal process). Using "Run with highest privileges" means the
    daemon starts elevated at every logon with no UAC prompt; you approve UAC
    once, when running this installer.

    The task:
      - starts at logon of the current user, in their interactive session
        (needed to see the desktop, controllers and foreground windows)
      - runs with highest privileges
      - has no execution time limit and survives battery/AC changes
      - restarts automatically if the daemon crashes
      - never runs a second copy

.PARAMETER ExePath
    Path to the compiled consolepc-daemon.exe. Defaults to the release build
    next to this script.

.PARAMETER Uninstall
    Stops and removes the task instead of creating it.

.EXAMPLE
    .\install_daemon_task.ps1
    .\install_daemon_task.ps1 -ExePath "C:\Program Files\ConsolePC\consolepc-daemon.exe"
    .\install_daemon_task.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [string]$ExePath = (Join-Path $PSScriptRoot "target\release\consolepc-daemon.exe"),
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$TaskName   = "ConsolePC Daemon"
$TaskFolder = "\ConsolePC\"

# --- Self-elevate: registering a highest-privilege task requires admin --------
$principal = New-Object Security.Principal.WindowsPrincipal(
    [Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host "Requesting administrator rights..."
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
    if ($Uninstall) { $argList += "-Uninstall" }
    else            { $argList += @("-ExePath", "`"$ExePath`"") }
    Start-Process -FilePath "powershell.exe" -ArgumentList $argList -Verb RunAs -Wait
    exit
}

# --- Uninstall -----------------------------------------------------------------
if ($Uninstall) {
    $existing = Get-ScheduledTask -TaskName $TaskName -TaskPath $TaskFolder -ErrorAction SilentlyContinue
    if ($existing) {
        Stop-ScheduledTask -TaskName $TaskName -TaskPath $TaskFolder -ErrorAction SilentlyContinue
        Unregister-ScheduledTask -TaskName $TaskName -TaskPath $TaskFolder -Confirm:$false
        Write-Host "Removed scheduled task '$TaskFolder$TaskName'."
    } else {
        Write-Host "Task '$TaskFolder$TaskName' is not installed."
    }
    exit
}

# --- Validate the executable ---------------------------------------------------
if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    throw "Daemon executable not found at '$ExePath'. Build it with 'cargo build --release' or pass -ExePath."
}
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path

# An elevated, auto-starting exe in a user-writable folder means any process
# running as this user could replace it and get admin at next logon.
$userWritable = $ExePath -like "$env:USERPROFILE*" -or $ExePath -like "$env:LOCALAPPDATA*"
if ($userWritable) {
    Write-Warning ("'$ExePath' is in a user-writable folder. That is fine for development, " +
        "but for real installs put the exe under Program Files.")
}

# --- Build the task ------------------------------------------------------------
$currentUser = [Security.Principal.WindowsIdentity]::GetCurrent().Name

$action = New-ScheduledTaskAction `
    -Execute $ExePath `
    -WorkingDirectory (Split-Path -Parent $ExePath)

$trigger = New-ScheduledTaskTrigger -AtLogOn -User $currentUser

$taskPrincipal = New-ScheduledTaskPrincipal `
    -UserId $currentUser `
    -LogonType Interactive `
    -RunLevel Highest

$settings = New-ScheduledTaskSettingsSet `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -StartWhenAvailable `
    -RestartCount 999 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -MultipleInstances IgnoreNew `
    -Priority 4   # normal; the Task Scheduler default (7) is below-normal, too low under game load

$task = New-ScheduledTask `
    -Action $action `
    -Trigger $trigger `
    -Principal $taskPrincipal `
    -Settings $settings `
    -Description "Controller input daemon for ConsolePC. Runs elevated so it can control and close elevated game windows."

# Replace any previous registration so re-running the script updates the path.
Register-ScheduledTask -TaskName $TaskName -TaskPath $TaskFolder -InputObject $task -Force | Out-Null
Write-Host "Registered '$TaskFolder$TaskName' for $currentUser -> $ExePath"

# Start it now so you don't have to log out and back in.
Start-ScheduledTask -TaskName $TaskName -TaskPath $TaskFolder
Write-Host "Daemon started."
