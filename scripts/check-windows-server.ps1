# Check a freshly built Windows llama-server before it is bundled: list the DLLs each file needs, run
# it on a tiny public model natively (with a cdb trace if it dies), then under Intel SDE as a Sandy
# Bridge (AVX, no AVX2) and a Nehalem (no AVX), each of which must load its own CPU backend. The OCR
# model stays private: the tiny model runs the whole path. Leaves the model at $env:RUNNER_TEMP\tiny.gguf
# for later checks.
#
# Usage: scripts/check-windows-server.ps1 [-Server <llama-server.exe>]
param(
  [string] $Server = "src-tauri\binaries\llama-server-x86_64-pc-windows-msvc.exe"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$tmp = $env:RUNNER_TEMP
$check = Join-Path $PSScriptRoot "check-llama-server.ps1"

Invoke-WebRequest "https://huggingface.co/ggml-org/models/resolve/main/tinyllamas/stories260K.gguf" `
  -OutFile "$tmp\tiny.gguf"
$sdeVersion = "10.13.1-2026-07-28"
Invoke-WebRequest "https://downloadmirror.intel.com/924984/sde-external-$sdeVersion-win.tar.xz" `
  -OutFile "$tmp\sde.tar.xz"
7z x "-o$tmp" "$tmp\sde.tar.xz" | Out-Null
7z x "-o$tmp" "$tmp\sde.tar" | Out-Null
$sde = "$tmp\sde-external-$sdeVersion-win\sde.exe"

$dir = Split-Path $Server
Get-ChildItem $dir | Format-Table Name, Length
# The DLLs each file needs, from the MSVC tools.
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
$dumpbin = Get-ChildItem "$vs\VC\Tools\MSVC" -Recurse -Filter dumpbin.exe |
  Where-Object { $_.FullName -like "*Hostx64\x64*" } | Select-Object -First 1
foreach ($f in Get-ChildItem "$dir\*.exe", "$dir\*.dll") {
  $needs = & $dumpbin.FullName /nologo /dependents $f.FullName | Select-String "^\s+\S+\.dll$" |
    ForEach-Object { $_.Line.Trim() }
  "$($f.Name): $($needs -join ', ')"
}

$failed = $false
& $check -Server $Server -Model "$tmp\tiny.gguf" -Port 8091
if ($LASTEXITCODE) {
  $failed = $true
  # Where it stopped, from the Windows debugger.
  $cdb = "${env:ProgramFiles(x86)}\Windows Kits\10\Debuggers\x64\cdb.exe"
  $job = Start-Job -ScriptBlock {
    param($cdb, $server, $model)
    ".lastevent`nkn 60`n!analyze -v`nq`n" | & $cdb -g -G $server -m $model --port 8099 -c 256 -t 2 2>&1
  } -ArgumentList $cdb, (Resolve-Path $Server).Path, "$tmp\tiny.gguf"
  if (-not (Wait-Job $job -Timeout 120)) { "--- no crash under cdb within 120 s"; Stop-Job $job }
  "--- cdb"; Receive-Job $job | Select-Object -Last 150
  Get-Process | Where-Object { $_.Path -eq (Resolve-Path $Server).Path } | Stop-Process -Force
}
& $check -Server $Server -Model "$tmp\tiny.gguf" -Port 8092 -Sde $sde -Cpu "-snb" -Backend "ggml-cpu-sandybridge"
if ($LASTEXITCODE) { $failed = $true }
& $check -Server $Server -Model "$tmp\tiny.gguf" -Port 8093 -Sde $sde -Cpu "-nhm" -Backend "ggml-cpu-sse42"
if ($LASTEXITCODE) { $failed = $true }
if ($failed) { exit 1 }
