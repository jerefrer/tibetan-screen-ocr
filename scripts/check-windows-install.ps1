# Install the app from its NSIS installer as a user would, then check that the installed server and
# its DLLs run side by side, and that the app is still running 20 s after it starts, with no model
# (first-run window) and with one (tray only). Placeholder model files are enough: the engine only
# starts on the first capture. Run scripts/check-windows-server.ps1 first: it leaves the tiny model.
#
# Usage: scripts/check-windows-install.ps1 -Installer <setup.exe> [-Dir C:\tso]
param(
  [Parameter(Mandatory)] [string] $Installer,
  [string] $Dir = "C:\tso"
)
$ErrorActionPreference = "Stop"
$check = Join-Path $PSScriptRoot "check-llama-server.ps1"

Start-Process -FilePath (Resolve-Path $Installer).Path -ArgumentList "/S", "/D=$Dir" -Wait
Get-ChildItem $Dir | Format-Table Name, Length
& $check -Server "$Dir\llama-server.exe" -Model "$env:RUNNER_TEMP\tiny.gguf" -Port 8094
if ($LASTEXITCODE) { exit 1 }

$exe = "$Dir\tibetan-screen-ocr.exe"
$models = "$env:LOCALAPPDATA\tibetan-screen-ocr\models"
$log = "$env:LOCALAPPDATA\tibetan-screen-ocr\app.log"
$out = Join-Path $env:RUNNER_TEMP "smoke-out.txt"
$err = Join-Path $env:RUNNER_TEMP "smoke-err.txt"
$failed = $false
foreach ($case in "no model", "model") {
  if ($case -eq "model") {
    New-Item -ItemType Directory -Force $models | Out-Null
    Set-Content "$models\placeholder-Q4_K_M.gguf" "x"
    Set-Content "$models\placeholder-mmproj-f16.gguf" "x"
  }
  $p = Start-Process -FilePath $exe -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
  Start-Sleep -Seconds 20
  if ($p.HasExited) {
    "::error::$case`: the app exited with code 0x{0:X8}" -f $p.ExitCode
    $failed = $true
  } else {
    "$case`: still running after 20 s"
    Stop-Process -Id $p.Id -Force
    Start-Sleep -Seconds 2
  }
  "--- stderr"; Get-Content $err -ErrorAction SilentlyContinue
}
"--- app.log"; Get-Content $log -ErrorAction SilentlyContinue
Get-WinEvent -FilterHashtable @{LogName = "Application"; Level = 2; StartTime = (Get-Date).AddMinutes(-5)} `
  -ErrorAction SilentlyContinue | Format-List TimeCreated, ProviderName, Message
if ($failed) { exit 1 }
