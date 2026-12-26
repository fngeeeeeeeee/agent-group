param([Parameter(Mandatory)][int]$AppId, [string]$Stage)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Hosted test runner required' }
trap { Write-Host $_.ScriptStackTrace; break }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$deadline = (Get-Date).AddSeconds(20)
do {
    $handle = (Get-Process -Id $AppId).MainWindowHandle
    if ($handle -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 400
} while ((Get-Date) -lt $deadline)
if ($handle -eq [IntPtr]::Zero) { throw 'Missing app window' }
$window = [Windows.Automation.AutomationElement]::FromHandle($handle)
$scope = [Windows.Automation.TreeScope]::Descendants
$all = [Windows.Automation.Condition]::TrueCondition
$button = [Windows.Automation.ControlType]::Button
$root = $env:AG_TEST_DIR

function Wait-Control([string]$Name) {
    $until = (Get-Date).AddSeconds(40)
    do {
        try {
            foreach ($element in $window.FindAll($scope, $all)) {
                $control = $element.Current
                if (([string]$control.Name).Trim() -eq $Name -and $control.IsEnabled -and
                    ($control.ControlType -eq $button -or $Name -eq '输入')) {
                    Write-Host "Located control $Name ($Stage)"
                    return $element
                }
            }
        } catch [Windows.Automation.ElementNotAvailableException] {}
        Start-Sleep -Milliseconds 400
    } while ((Get-Date) -lt $until)
    $buttons = $window.FindAll($scope, $all) | Where-Object { $_.Current.ControlType -eq $button }
    throw "Missing $Name at $Stage. Controls: $($buttons.Current.Name -join ', ')"
}

function Press-Button([string]$Name) {
    (Wait-Control $Name).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

if ($Stage -ne 'clean') {
    $retry = if ($env:AG_TEST_SCENARIO -eq 'serial') { '重试' } else { '重试 Right' }
    if ($env:AG_TEST_SCENARIO -eq 'crash') { $retry = '已核对，重新执行' }
    if ($Stage -eq 'before') {
        (Wait-Control '输入').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('AG-recovery-014')
        Press-Button '发送'
        if ($env:AG_TEST_SCENARIO -eq 'crash') {
            & $env:AG_PYTHON -I $env:AG_FIXTURE wait
            if ($LASTEXITCODE) { throw 'No recoverable crash point' }
            return
        }
        $null = Wait-Control $retry
    } elseif ($Stage -eq 'resume') {
        $null = Wait-Control $retry
        Start-Sleep 2
        & $env:AG_PYTHON -I $env:AG_FIXTURE check restored
        if ($LASTEXITCODE) { throw 'Archive changed before retry' }
        Press-Button $retry
    }
    if ($Stage -ne 'before') {
        for ($i=0; $i -lt 80; $i++) {
            $text = $window.FindAll($scope, $all) | ForEach-Object { $_.Current.Name }
            if (($text -join ' ').Contains('AG-summary-ok')) { return }
            Start-Sleep -Milliseconds 500
        }
        throw "Missing summary at $Stage"
    }
    return
}

function Assert-LoginView([string]$State, [string]$Label, [string]$Hint, [switch]$Initial) {
    if (!$Initial) {
        Set-Content "$root/state.txt" "AG_DSH_STATUS=$State" -Encoding ascii
        Remove-Item -LiteralPath "$root/status.ok"
        $rescan = $window.FindAll($scope, $all) | Where-Object {
            $_.Current.ControlType -eq $button -and ([string]$_.Current.Name).Trim() -eq '重新检测'
        } | Select-Object -First 1
        if (!$rescan) { throw 'Rescan button unavailable' }
        $rescan.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
    $until = (Get-Date).AddSeconds(40)
    do {
        Start-Sleep -Milliseconds 500
        if (!(Test-Path "$root/status.ok")) { continue }
        try {
            $names = @($window.FindAll($scope, $all) | ForEach-Object { $_.Current.Name })
        } catch [Windows.Automation.ElementNotAvailableException] { continue }
        $visible = $names -join ' '
        if ($visible.Contains($Hint) -and $visible.Contains($Label)) {
            if ($names -contains '已验证') { throw 'Local discovery incorrectly reported model verification' }
            Write-Host "Login UI passed: $State -> $Label"
            return
        }
    } while ((Get-Date) -lt $until)
    throw "Login UI mismatch for $State. Expected $Label and hint. UI element count: $($names.Count)"
}
Assert-LoginView 'credential-stored' '已识别本地登录' '模型权限和额度尚未验证' -Initial
Assert-LoginView 'signed-out' '未登录' '当前 dsh 未找到登录'
Assert-LoginView 'unknown' '已检测' '暂时无法确认 Harness 登录状态'
Assert-LoginView 'credential-stored' '已识别本地登录' '模型权限和额度尚未验证'
