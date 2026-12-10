# Lifecycle for verify-openpood: launch | doctor | cleanup.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File .agents/skills/verify-openpood/openpood-verify.ps1 <action>
param([Parameter(Mandatory)][ValidateSet('launch', 'doctor', 'cleanup')][string]$Action)
$ErrorActionPreference = 'Stop'

$Repo = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$Port = if ($env:OPENPOOD_CDP_PORT) { $env:OPENPOOD_CDP_PORT } else { '9333' }
$Cdp = Join-Path $PSScriptRoot 'cdp.mjs'
# Data dir comes from dirs::data_dir() (Known Folder API), so %APPDATA% overrides do not redirect it.
$DataDir = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'com.openpood.desktop'
$State = Join-Path $env:LOCALAPPDATA 'openpood-verify'
$Backup = Join-Path $State 'data-backup'
$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$RunSnap = Join-Path $State 'run-key.json'
$PidFile = Join-Path $State 'launcher.pid'
$Evidence = Join-Path $State 'evidence'

function Get-Listener([string]$p) {
  Get-NetTCPConnection -State Listen -LocalPort $p -ErrorAction SilentlyContinue | Select-Object -First 1
}

function Restore-UserData {
  if (Test-Path $Backup) {
    if (Test-Path $DataDir) { Remove-Item -Recurse -Force $DataDir }
    Move-Item $Backup $DataDir
    Write-Host "restored user data dir"
  }
  if (Test-Path $RunSnap) {
    Get-ItemProperty $RunKey | Get-Member -MemberType NoteProperty | Where-Object Name -like '*penPood*' |
      ForEach-Object { Remove-ItemProperty $RunKey -Name $_.Name }
    $snap = Get-Content $RunSnap -Raw | ConvertFrom-Json
    if ($snap) { $snap.PSObject.Properties | ForEach-Object { Set-ItemProperty $RunKey -Name $_.Name -Value $_.Value } }
    Remove-Item $RunSnap
    Write-Host "restored HKCU Run entries"
  }
}

function Invoke-Doctor {
  $ok = $true
  if (Test-Path $Backup) { Write-Host "FAIL stranded backup at $Backup (run cleanup to restore user data)"; $ok = $false }
  $running = Get-Process openpood -ErrorAction SilentlyContinue
  $ours = (Test-Path $PidFile)
  if ($running -and -not $ours) { Write-Host "FAIL openpood.exe already running and not started by us (single-instance: we cannot drive a second copy)"; $ok = $false }
  if ($ours) {
    if (-not $running) { Write-Host "FAIL launcher pid file exists but openpood.exe is not running"; $ok = $false }
    elseif (-not (Get-Listener $Port)) { Write-Host "FAIL CDP port $Port not listening"; $ok = $false }
    else {
      node $Cdp list
      $exe = $running | Select-Object -First 1 -ExpandProperty Path
      if ($exe -notlike "$Repo*") { Write-Host "FAIL openpood.exe is $exe, not this checkout's build"; $ok = $false }
      else { Write-Host "ok   openpood.exe = $exe" }
    }
  } else {
    foreach ($p in @('1420', $Port)) { if (Get-Listener $p) { Write-Host "FAIL port $p already taken"; $ok = $false } }
  }
  if ($ok) { Write-Host 'doctor: OK' } else { Write-Host 'doctor: NOT OK'; exit 1 }
}

switch ($Action) {
  'doctor' { Invoke-Doctor }

  'launch' {
    if (Test-Path $PidFile) { throw "already launched (pid file $PidFile); run cleanup first" }
    Invoke-Doctor
    New-Item -ItemType Directory -Force $State, $Evidence | Out-Null
    # Snapshot autostart entries: the app calls autostart enable/disable on boot.
    $run = Get-ItemProperty $RunKey -ErrorAction SilentlyContinue
    $snap = @{}
    if ($run) { $run.PSObject.Properties | Where-Object Name -like '*penPood*' | ForEach-Object { $snap[$_.Name] = $_.Value } }
    ($snap | ConvertTo-Json -Compress) | Set-Content -Encoding utf8 $RunSnap
    # Move the user's real data aside; run on a seeded, key-less profile.
    if (Test-Path $DataDir) { Move-Item $DataDir $Backup }
    New-Item -ItemType Directory -Force $DataDir | Out-Null
    Copy-Item (Join-Path $PSScriptRoot 'seed-config.json') (Join-Path $DataDir 'config.json')

    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$Port"
    $log = Join-Path $State 'tauri-dev.log'
    $p = Start-Process cmd.exe -ArgumentList '/c', "npm run tauri dev > `"$log`" 2>&1" -WorkingDirectory $Repo -WindowStyle Hidden -PassThru
    $p.Id | Set-Content $PidFile
    Write-Host "launcher pid $($p.Id); log $log"
    node $Cdp wait widget 600
    if ($LASTEXITCODE -ne 0) { Write-Host "widget never appeared; see $log"; exit 1 }
    Write-Host 'READY'
  }

  'cleanup' {
    if (Test-Path $PidFile) {
      $launcher = Get-Content $PidFile
      # /T kills the tree we started: cmd -> npm -> tauri cli -> cargo/vite -> openpood.exe.
      # Through cmd: the launcher is gone if the app quit itself, and taskkill's stderr would trip ErrorActionPreference=Stop.
      cmd /c "taskkill /T /F /PID $launcher >nul 2>&1"
      Start-Sleep 2
      # openpood.exe can outlive the tree (re-parented); only kill this checkout's build.
      Get-Process openpood -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Repo*" } | Stop-Process -Force
      foreach ($port in @('1420', $Port)) {
        $l = Get-Listener $port
        if ($l) {
          $cmdline = (Get-CimInstance Win32_Process -Filter "ProcessId=$($l.OwningProcess)").CommandLine
          if ($cmdline -like "*$Repo*" -or $cmdline -like '*vite*') { Stop-Process -Id $l.OwningProcess -Force }
        }
      }
      Remove-Item $PidFile
    }
    Start-Sleep 1
    Restore-UserData
    Write-Host "evidence kept in $Evidence"
  }
}
