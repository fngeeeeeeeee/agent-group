# Read installation locations only. Never follow shortcut arguments or start the app.
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
function Write-DesktopDirectory([string]$dir) {
    if ($dir -match '^[A-Za-z]:[\\/]' -and $dir -notmatch '[\r\n]') {
        "AG_DIR=$dir"
    }
}
Get-Process -Name 'Codex','DeepSeek Harness' | ForEach-Object {
    if ($_.Path) { Write-DesktopDirectory ([IO.Path]::GetDirectoryName($_.Path)) }
}
Get-AppxPackage | Where-Object { $_.Name -match 'Codex|DeepSeek' } | ForEach-Object {
    if ($_.InstallLocation) {
        Write-DesktopDirectory $_.InstallLocation
        Write-DesktopDirectory (Join-Path $_.InstallLocation 'app')
    }
}
$shell = New-Object -ComObject WScript.Shell
foreach ($folder in 'DesktopDirectory','CommonDesktopDirectory','Programs','CommonPrograms') {
    $root = [Environment]::GetFolderPath($folder)
    if ($root -notmatch '^[A-Za-z]:[\\/]') { continue }
    $depth = if ($folder -like '*Programs') { 2 } else { 0 }
    Get-ChildItem -LiteralPath $root -Filter '*.lnk' -File -Depth $depth |
        Where-Object { $_.BaseName -match 'Codex|DeepSeek' } |
        ForEach-Object {
            $target = $shell.CreateShortcut($_.FullName).TargetPath
            if ([IO.Path]::GetFileName($target) -in 'Codex.exe','DeepSeek Harness.exe') {
                Write-DesktopDirectory ([IO.Path]::GetDirectoryName($target))
            }
        }
}
