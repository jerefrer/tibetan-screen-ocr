# Start a Windows llama-server on a tiny model, ask it for a few tokens, and check which CPU backend it
# loaded. With -Sde, the server runs under Intel's Software Development Emulator, which hides the CPU
# features the emulated processor lacks: that is how CI checks the builds for older PCs. Only llama.cpp's
# own files are checked: the Visual C++ runtime picks its fast paths from what Windows reports about the
# real processor, which SDE does not change, so it would be flagged although it is right on a real PC.
#
# Usage: scripts/check-llama-server.ps1 -Server <llama-server.exe> -Model <tiny.gguf> -Port <n>
#          [-Sde <sde.exe> -Cpu <sde cpu flag, e.g. -snb>] [-Backend <expected DLL name, e.g. ggml-cpu-sandybridge>]
param(
  [Parameter(Mandatory)] [string] $Server,
  [Parameter(Mandatory)] [string] $Model,
  [Parameter(Mandatory)] [int] $Port,
  [string] $Sde,
  [string] $Cpu,
  [string] $Backend,
  [int] $TimeoutSeconds = 600
)
$ErrorActionPreference = "Stop"
$Server = (Resolve-Path $Server).Path

$log = Join-Path $env:RUNNER_TEMP "llama-server-$Port.log"
$serverArgs = @("-m", $Model, "--host", "127.0.0.1", "--port", "$Port", "-c", "256", "-t", "2")
if ($Sde) {
  $checked = @($Server) + (Get-ChildItem (Split-Path $Server) -Filter *.dll |
    Where-Object { $_.Name -match '^(ggml|llama|mtmd)' } | ForEach-Object { $_.FullName })
  $sdeArgs = @($Cpu) + ($checked | ForEach-Object { "-chip_check_image", $_ })
  $p = Start-Process -FilePath $Sde -ArgumentList ($sdeArgs + @("--", $Server) + $serverArgs) -PassThru `
    -RedirectStandardError $log -RedirectStandardOutput "$log.out"
} else {
  $p = Start-Process -FilePath $Server -ArgumentList $serverArgs -PassThru `
    -RedirectStandardError $log -RedirectStandardOutput "$log.out"
}

$null = $p.Handle # keeps the exit code readable once the process is gone
$ok = $false
$text = ""
try {
  $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
  while ((Get-Date) -lt $deadline -and -not $p.HasExited) {
    try {
      Invoke-RestMethod "http://127.0.0.1:$Port/health" -TimeoutSec 5 | Out-Null
      $ok = $true
      break
    } catch {
      Start-Sleep -Seconds 2
    }
  }
  if ($ok) {
    $body = @{ prompt = "Once upon a time"; n_predict = 8 } | ConvertTo-Json
    $answer = Invoke-RestMethod "http://127.0.0.1:$Port/completion" -Method Post -Body $body `
      -ContentType "application/json" -TimeoutSec $TimeoutSeconds
    $text = $answer.content
  }
} finally {
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
  # Under SDE the server is a child of sde.exe and outlives it.
  Get-Process | Where-Object { $_.Path -eq $Server } | Stop-Process -Force
  Start-Sleep -Seconds 1
}

"--- server log"
Get-Content $log, "$log.out" -ErrorAction SilentlyContinue
$loaded = Select-String -Path $log, "$log.out" -Pattern "loaded CPU backend from (.*)$" -ErrorAction SilentlyContinue |
  Select-Object -First 1
if (-not $ok) {
  if ($p.HasExited) { "::error::the server exited with code 0x{0:X8}" -f $p.ExitCode } else { "::error::the server never became ready" }
  # What Windows recorded about the crash: the faulting module and the exception code.
  Get-WinEvent -FilterHashtable @{ LogName = "Application"; StartTime = (Get-Date).AddMinutes(-5) } `
    -ErrorAction SilentlyContinue | Where-Object { $_.ProviderName -in "Application Error", "Windows Error Reporting" } |
    Select-Object -First 3 | Format-List TimeCreated, ProviderName, Message
  exit 1
}
if (-not $text) { "::error::the server answered with no text"; exit 1 }
# The server does not always log its choice; when it does, it must be the expected one.
if ($loaded) {
  $dll = [IO.Path]::GetFileNameWithoutExtension($loaded.Matches[0].Groups[1].Value.Trim())
  "answered `"$text`" with $dll"
  if ($Backend -and $dll -ne $Backend) { "::error::expected $Backend, loaded $dll"; exit 1 }
} else {
  "answered `"$text`""
}
