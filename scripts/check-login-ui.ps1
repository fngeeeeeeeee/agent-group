param([Parameter(Mandatory)][int]$AppId)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Hosted test runner required' }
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

function Assert-LoginView([string]$State, [string]$Label, [string]$Hint, [switch]$Initial) {
    if (!$Initial) {
        Set-Content "$root/state.txt" "AG_DSH_STATUS=$State" -Encoding ascii
        Remove-Item -LiteralPath "$root/status.ok"
        $rescan = $window.FindAll($scope, $all) | Where-Object {
            $_.Current.ControlType -eq $button -and $_.Current.Name.Trim() -eq '重新检测'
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
