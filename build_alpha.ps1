<#
Builds release versions of the controller service and the ConsolePC screen,
and packages them as dist\ConsolePC-<version>.zip.

Run it from an ADMIN "Developer PowerShell for VS" (admin so it can stop the
running controller service, whose exe would otherwise be locked):

    cd <your clone>\ConsolePC
    powershell -ExecutionPolicy Bypass -File .\build_alpha.ps1

GitHub builds the same zip on every push (see .github/workflows/build.yml),
so you only need this to build on your own PC.
#>
[CmdletBinding()]
param(
    [string]$Version = "0.2.0",
    # Used by the GitHub build, where there's no running copy to stop.
    [switch]$NoStop
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot

$daemonDir = Join-Path $root "consolepc-daemon"
$shellDir  = Join-Path $root "consolepc-shell\src-tauri"
$packaging = Join-Path $root "packaging"

if (-not $NoStop) {
    # Stop running copies so their exes can be replaced.
    Stop-ScheduledTask -TaskPath "\ConsolePC\" -TaskName "ConsolePC Daemon" -ErrorAction SilentlyContinue
    Get-Process -Name "consolepc-daemon", "consolepc-shell", "ConsolePC" -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue
}

Write-Host "Building the controller service..." -ForegroundColor Cyan
& cargo build --release --manifest-path (Join-Path $daemonDir "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "The controller service didn't build (errors above)." }

Write-Host "Building the ConsolePC screen..." -ForegroundColor Cyan
& cargo build --release --manifest-path (Join-Path $shellDir "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "The ConsolePC screen didn't build (errors above)." }

$name = "ConsolePC-$Version"
$dist = Join-Path $root "dist"
$out  = Join-Path $dist $name
if (Test-Path $out) { Remove-Item -Path $out -Recurse -Force }
New-Item -ItemType Directory -Force -Path $out | Out-Null

Copy-Item -Path (Join-Path $daemonDir "target\release\consolepc-daemon.exe") -Destination $out
Copy-Item -Path (Join-Path $shellDir "target\release\consolepc-shell.exe") -Destination (Join-Path $out "ConsolePC.exe")
Copy-Item -Path (Join-Path $packaging "*") -Destination $out -Recurse

# Fingerprints, so a copied build can be checked.
Get-ChildItem -Path $out -Filter *.exe | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash -Algorithm SHA256 -Path $_.FullName).Hash.ToLower(), $_.Name
} | Set-Content -Path (Join-Path $out "SHA256SUMS.txt") -Encoding ascii

$zip = Join-Path $dist "$name.zip"
if (Test-Path $zip) { Remove-Item -Path $zip -Force }
Compress-Archive -Path (Join-Path $out "*") -DestinationPath $zip

Write-Host ""
Write-Host "Done:" -ForegroundColor Green
Get-ChildItem -Path $out | Format-Table Name, @{ Name = "Size (KB)"; Expression = { [math]::Ceiling($_.Length / 1KB) } } -AutoSize
Write-Host "Package: $zip"
if (-not $NoStop) {
    Write-Host ""
    Write-Host "Your own controller service was stopped for the build. Restart it with:"
    Write-Host "  Start-ScheduledTask -TaskPath `"\ConsolePC\`" -TaskName `"ConsolePC Daemon`""
}
