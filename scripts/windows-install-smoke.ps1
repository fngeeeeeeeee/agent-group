# Run only on a disposable GitHub-hosted Windows runner, with the pinned fixtures.
param([Parameter(Mandatory)][ValidateSet('clean','upgrade')] [string]$Scenario)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or !$IsWindows) { throw 'Use a hosted Windows runner' }
$root = Join-Path $env:RUNNER_TEMP 'agent smoke'
$install = Join-Path $root '安装 目录'
$exe = Join-Path $install 'agent-group.exe'
$data = Join-Path $env:APPDATA 'agent-group'
$db = Join-Path $data 'sessions/agent-group.sqlite3'
$marker = Join-Path $data 'smoke.txt'
$tools = Join-Path $root '测试 工具'
if ((Test-Path $root) -or (Test-Path $data) -or (Get-Process agent-group -ErrorAction SilentlyContinue)) {
    throw 'Expected a clean runner'
}
New-Item -ItemType Directory -Path $tools | Out-Null
$env:PATH = "$tools;$env:PATH"
$env:AG_TEST_DIR = $root
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility'
Set-Content "$root/state.txt" 'AG_DSH_STATUS=credential-stored' -Encoding ascii
@'
@echo off
if "%~1"=="--version" (echo codex-cli 1.0.0& exit /b 0)
if "%~1 %~2"=="login status" (echo Not logged in& echo check>"%AG_TEST_DIR%\codex.ok"& exit /b 1)
echo unexpected>"%AG_TEST_DIR%\unexpected"
exit /b 1
'@ | Set-Content -Encoding ascii (Join-Path $tools 'codex.cmd')
@'
@echo off
if "%~1"=="--version" (echo dsh 0.3.0& echo check>"%AG_TEST_DIR%\version.ok"& exit /b 0)
if "%~1 %~2 %~3"=="--profile headless --patch" if exist "%~4" (
  type "%AG_TEST_DIR%\state.txt"
  echo check>"%AG_TEST_DIR%\status.ok"
  exit /b 0
)
echo unexpected>"%AG_TEST_DIR%\unexpected"
exit /b 1
'@ | Set-Content -Encoding ascii (Join-Path $tools 'dsh.cmd')

function Install-Build([string]$File, [string]$Digest, [string]$Version, [bool]$Fix) {
    if ((Get-FileHash -LiteralPath $File).Hash -ne $Digest) { throw "Wrong installer for $Version" }
    Write-Host "Installing $Version (login fix: $Fix)"
    $setup = Start-Process -FilePath $File -ArgumentList "/S /D=$install" -Wait -PassThru
    if ($setup.ExitCode -ne 0 -or !(Test-Path $exe)) { throw "Installation failed: $($setup.ExitCode)" }
    if (!(Get-Item $exe).VersionInfo.ProductVersion.StartsWith($Version)) { throw 'Unexpected installed version' }
    if (Test-Path $marker) {
        if ((Get-Content $marker) -ne 'preserve') { throw 'User file changed' }
    } elseif ($script:started) { throw 'User data lost' }
    foreach ($name in 'codex.ok','version.ok','status.ok') {
        Remove-Item -LiteralPath (Join-Path $root $name) -ErrorAction SilentlyContinue
    }
    $app = Start-Process $exe -PassThru
    try {
        $expected = @($db, "$root/codex.ok", "$root/version.ok")
        if ($Fix) { $expected += "$root/status.ok" }
        for ($n=0; $n -lt 60; $n++) {
            if ($app.HasExited) { throw 'App exited on startup' }
            $missing = @($expected | Where-Object { !(Test-Path $_) })
            if (!$missing.Count) { break }
            Start-Sleep 1
        }
        if ($missing.Count) { throw "Startup missing: $missing" }
        if ($Fix) {
            # Windows PowerShell provides the desktop UIAutomationClient assemblies.
            powershell.exe -NoProfile -NonInteractive -File "$PSScriptRoot/check-login-ui.ps1" -AppId $app.Id
            if ($LASTEXITCODE) { throw 'DeepSeek login UI checks failed' }
        }
        if (Test-Path "$root/unexpected") { throw 'Unexpected CLI invocation' }
        Write-Host "Startup and mock CLI probes passed for $Version (login fix: $Fix)"
        Set-Content $marker 'preserve'
        $script:started = $true
    } finally {
        if (!$app.HasExited) {
            $null = $app.CloseMainWindow()
            if (!$app.WaitForExit(8000)) { $app.Kill($true); $app.WaitForExit() }
        }
    }
    python -c "import sqlite3,sys; assert sqlite3.connect(sys.argv[1]).execute('pragma integrity_check').fetchone()==('ok',)" $db
    if ($LASTEXITCODE) { throw 'Database integrity check failed' }
}
if ($Scenario -eq 'upgrade') {
    $versions = [ordered]@{
        '0.1.1' = '6c49e1727b0f9d4dfaf0d1261e2fc36acc7fa31ffc2bee5635b909bddab15c7b'
        '0.1.2' = '2904eb84c5a028aa9de88101d0632e6240c80956f232fa63e3ce83b5372a1260'
        '0.1.3' = '4d40642f8e9ed6932bad7e1a3f994cd0902f36ca5490fc680443cc8caf59f0f0'
    }
    foreach ($v in $versions.Keys) {
        Install-Build "$env:RUNNER_TEMP/releases/agent-group_${v}_x64-setup.exe" $versions[$v] $v $false
    }
}
Install-Build "$env:RUNNER_TEMP/fix/agent-group_0.1.3_x64-setup.exe" '38893966d4d333daeffa5c396a05b7705dbb721c86141e2c354bf6edfaaad36d' '0.1.3' $true
$remove = Start-Process (Join-Path $install 'uninstall.exe') -ArgumentList '/S' -Wait -PassThru
if ($remove.ExitCode -ne 0 -or (Test-Path $exe)) { throw 'Removal failed' }
if (!(Test-Path $db) -or (Get-Content $marker) -ne 'preserve') { throw 'Uninstall removed user data' }
Write-Host 'Uninstall passed and user data retained'
