# Disposable Windows hosts only. No model clients, user profiles or credentials required.
param([Parameter(Mandatory)][ValidateSet('clean','serial','parallel','crash')] [string]$Scenario)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or !$IsWindows) { throw 'Use a hosted Windows runner' }
$root = Join-Path $env:RUNNER_TEMP 'agent smoke'
$install = Join-Path $root '安装 目录'
$exe = Join-Path $install 'agent-group.exe'
$data = Join-Path $env:APPDATA 'agent-group'
if ((Test-Path $root) -or (Test-Path $data) -or (Get-Process agent-group -ErrorAction SilentlyContinue)) {
    throw 'Expected a clean runner'
}
$env:AG_TEST_DIR = $root
$env:AG_TEST_SCENARIO = $Scenario
$env:AG_PYTHON = (Get-Command python.exe).Source
$env:AG_FIXTURE = Join-Path $PSScriptRoot 'installer-fixture.py'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility'
New-Item -ItemType Directory -Path $root | Out-Null
Set-Content "$root/state.txt" 'AG_DSH_STATUS=credential-stored' -Encoding ascii
& $env:AG_PYTHON -I $env:AG_FIXTURE seed
if ($LASTEXITCODE) { throw 'Cannot prepare isolated profile' }
$env:PATH = "$root\测试 工具;$env:PATH"

function Install-Build([string]$File, [string]$Digest, [string]$Version) {
    if ((Get-FileHash -LiteralPath $File).Hash -ne $Digest) { throw "Wrong installer for $Version" }
    Write-Host "Installing $Version ($Digest)"
    $setup = Start-Process -FilePath $File -ArgumentList "/S /D=$install" -Wait -PassThru
    if ($setup.ExitCode -ne 0 -or !(Test-Path $exe)) { throw "Installation failed: $($setup.ExitCode)" }
    if (((Get-Item $exe).VersionInfo.ProductVersion -split '[+-]')[0] -notin $Version,"$Version.0") {
        throw 'Unexpected installed version'
    }
}

function Check-Archive([string]$Stage) {
    & $env:AG_PYTHON -I $env:AG_FIXTURE check $Stage
    if ($LASTEXITCODE) { throw "Archive check failed at $Stage" }
}

function Test-Startup([string]$Stage) {
    foreach ($name in 'codex.ok','Right.version','status.ok') {
        Remove-Item -LiteralPath (Join-Path $root $name) -ErrorAction SilentlyContinue
    }
    $app = Start-Process $exe -PassThru
    try {
        $expected = @("$root/codex.ok", "$root/Right.version")
        if ($Stage -ne 'before') { $expected += "$root/status.ok" }
        for ($n=0; $n -lt 60; $n++) {
            if ($app.HasExited) { throw 'App exited on startup' }
            $missing = @($expected | Where-Object { !(Test-Path $_) })
            if (!$missing.Count) { break }
            Start-Sleep 1
        }
        if ($missing.Count) { throw "Startup missing: $missing" }
        powershell.exe -NoProfile -NonInteractive -File "$PSScriptRoot/check-installer-ui.ps1" -AppId $app.Id -Stage $Stage
        if ($LASTEXITCODE) { throw "UI checks failed at $Stage" }
        if ($Scenario -eq 'crash' -and $Stage -eq 'before') {
            # This process was launched above with a fresh profile on a disposable runner.
            if ($app.HasExited) { throw 'App ended before the crash checkpoint' }
            $app.Kill($true)
            if (!$app.WaitForExit(10000)) { throw 'Test process still running' }
        }
    } finally {
        if (!$app.HasExited) {
            $null = $app.CloseMainWindow()
            if (!$app.WaitForExit(10000)) { $app.Kill($true); throw 'App failed to close' }
        }
    }
    Check-Archive $Stage
}
if ($Scenario -in 'serial','parallel') {
    Install-Build "$env:RUNNER_TEMP/releases/agent-group_0.1.3_x64-setup.exe" '4d40642f8e9ed6932bad7e1a3f994cd0902f36ca5490fc680443cc8caf59f0f0' '0.1.3'
    Test-Startup before
    # Exclude re-import of the seed as an explanation for restored settings.
    Move-Item "$data/config.json" "$root/seed.json"
}
$dir = "$env:RUNNER_TEMP/candidate"
$name = 'agent-group_0.1.4_x64-setup.exe'
$line = Get-Content "$dir/SHA256SUMS.txt" | Where-Object { $_.EndsWith("  $name") }
if ($line -notmatch '^([0-9a-f]{64})  ') { throw 'Missing candidate checksum' }
Install-Build "$dir/$name" $Matches[1] '0.1.4'
if ($Scenario -eq 'clean') {
    Test-Startup clean
} else {
    if ($Scenario -eq 'crash') { Test-Startup before }
    Test-Startup resume
    Test-Startup reopened
}
$remove = Start-Process (Join-Path $install 'uninstall.exe') -ArgumentList '/S' -Wait -PassThru
if ($remove.ExitCode -ne 0 -or (Test-Path $exe)) { throw 'Removal failed' }
Check-Archive removed
Write-Host "Uninstall passed and data retained ($Scenario)"
