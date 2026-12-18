# Package an existing release build without stamping the original executable.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'src-tauri/target'
$source = Join-Path $target 'release/agent-group.exe'
$output = Join-Path $target 'windows-artifacts'
$previousTarget = $env:CARGO_TARGET_DIR

function Assert-WindowsX64([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw "Invalid executable: $Path" }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "Expected Windows x64 PE: $Path"
        }
    } finally {
        $reader.Dispose()
    }
}

Assert-WindowsX64 $source
# Bundle in an empty directory so an old installer can never pass this run.
$stage = Join-Path $target ("nsis-" + [guid]::NewGuid().ToString('N'))
$release = New-Item -ItemType Directory -Path (Join-Path $stage 'release')
Push-Location $root
try {
    Copy-Item -LiteralPath $source -Destination $release.FullName
    $env:CARGO_TARGET_DIR = $stage
    npm.cmd run tauri -- bundle --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw 'Tauri bundle failed' }
    $installers = @(Get-ChildItem -LiteralPath (Join-Path $release.FullName 'bundle/nsis') -File -Filter 'agent-group_*_x64-setup.exe')
    if ($installers.Count -ne 1) { throw 'Expected exactly one x64 NSIS installer' }
    $installer = $installers[0]
    7z.exe t $installer.FullName
    if ($LASTEXITCODE -ne 0) { throw 'Installer integrity check failed' }
    $check = Join-Path $stage 'check'
    7z.exe e $installer.FullName "-o$check" agent-group.exe -y
    if ($LASTEXITCODE -ne 0) { throw 'Cannot extract installer payload' }
    $payload = Join-Path $check 'agent-group.exe'
    Assert-WindowsX64 $payload
    # Tauri stamps the installer payload, then restores the staged executable.
    $verify = @'
const fs = require('node:fs');
const [expected, actual] = process.argv.slice(1).map(path => fs.readFileSync(path));
const marker = '__TAURI_BUNDLE_TYPE_VAR_UNK';
const offset = expected.indexOf(marker);
if (offset < 0 || offset !== expected.lastIndexOf(marker)) throw Error('Expected one Tauri bundle marker');
expected.write('NSS', offset + marker.length - 3, 'ascii');
if (!expected.equals(actual)) throw Error('Unexpected NSIS payload');
'@
    node -e $verify $source $payload
    if ($LASTEXITCODE -ne 0) { throw 'Installer payload verification failed' }

    $files = @((Get-Item -LiteralPath $source), $installer)
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    foreach ($file in $files) {
        Copy-Item -LiteralPath $file.FullName -Destination $output -Force
    }
    $hashes = foreach ($file in $files) {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $output $file.Name)).Hash
        "$($hash.ToLowerInvariant())  $($file.Name)"
    }
    $hashes | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding ascii
    $hashes
} finally {
    Pop-Location
    $env:CARGO_TARGET_DIR = $previousTarget
    if ((Resolve-Path -LiteralPath $stage).Path -eq $stage -and
        (Split-Path -Parent $stage) -eq $target -and (Split-Path -Leaf $stage) -match '^nsis-[0-9a-f]{32}$') {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
