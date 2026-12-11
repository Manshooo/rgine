# Build the Windows SDK and regression game from one committed tree.
# Run with PowerShell 7.4 or newer.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $OutputDirectory,
    [string] $Revision = 'HEAD'
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$triple = 'x86_64-pc-windows-msvc'
$platform = 'windows-x64'
if (!$IsWindows -or [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'The Windows candidate requires a Windows x64 build host.'
}

$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$commit = git -C $repo rev-parse --verify --end-of-options "$Revision^{commit}"
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $output) {
    throw "Candidate output already exists: $output"
}
$parent = Split-Path -Parent $output
$null = New-Item -Path $parent -ItemType Directory -Force
$staging = Join-Path $parent ".candidate-$([guid]::NewGuid().ToString('N'))"
$scratch = [System.IO.Directory]::CreateTempSubdirectory('rgine-rc-').FullName
$originalTarget = $env:CARGO_TARGET_DIR
$originalState = $env:RGINE_LAUNCHER_HOME

try {
    $sdk = Join-Path $scratch 'sdk'
    $source = Join-Path $scratch 'source.tar'
    $null = New-Item -Path $sdk, $staging -ItemType Directory
    git -C $repo archive --format=tar --output=$source $commit -- `
        .cargo Cargo.toml Cargo.lock rust-toolchain.toml deny.toml `
        README.md CHANGELOG.md LICENSE-APACHE LICENSE-MIT apps crates docs templates xtask
    tar.exe -xf $source -C $sdk

    $env:CARGO_TARGET_DIR = if ($originalTarget) {
        $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($originalTarget)
    } else {
        Join-Path $repo 'target'
    }
    $env:RGINE_LAUNCHER_HOME = Join-Path $scratch 'launcher-state'
    Push-Location -LiteralPath $sdk
    try {
        $rust = rustc --version
        cargo build --locked --release --target $triple `
            -p engine-cli -p engine-editor -p engine-launcher
    } finally {
        Pop-Location
    }

    $bin = Join-Path $sdk 'bin'
    $null = New-Item -Path $bin -ItemType Directory
    foreach ($tool in 'engine-cli', 'engine-editor', 'engine-launcher') {
        Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR "$triple/release/$tool.exe") -Destination $bin
    }
    $cli = Join-Path $bin 'engine-cli.exe'
    # Use the same toolchain for lockfile resolution and the packaged game.
    Push-Location -LiteralPath $sdk
    try {
        & $cli prepare-sdk $sdk $commit
        $version = (& $cli --version --format=plain).Split(' ')[1]
        $id = "$version-$platform-$($commit.Substring(0, 12))"

        $project = Join-Path $scratch 'Candidate Platformer'
        $game = Join-Path $scratch 'game'
        & $cli new platformer-3d $project
        $lock = Join-Path $project 'Cargo.lock'
        $lockedHash = (Get-FileHash -LiteralPath $lock).Hash
        & $cli package $project --target $platform --out $game
        if ((Get-FileHash -LiteralPath $lock).Hash -ne $lockedHash) {
            throw 'Packaging modified the SDK template lockfile.'
        }
    } finally {
        Pop-Location
    }

    $sdkName = "rgine-sdk-$id.zip"
    $gameName = "rgine-platformer-$id.zip"
    [System.IO.Compression.ZipFile]::CreateFromDirectory($sdk, (Join-Path $staging $sdkName))
    [System.IO.Compression.ZipFile]::CreateFromDirectory($game, (Join-Path $staging $gameName))
    [ordered]@{
        version = $version
        revision = $commit
        host = $triple
        rust = $rust
        sdk = $sdkName
        game = $gameName
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $staging 'candidate.json') -Encoding utf8
    $checksums = foreach ($name in $sdkName, $gameName, 'candidate.json') {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $staging $name)).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    Set-Content -LiteralPath (Join-Path $staging 'SHA256SUMS') -Value $checksums -Encoding utf8
    # Promote only the completed set. Directory.Move fails if the destination appeared meanwhile.
    [System.IO.Directory]::Move($staging, $output)
    Write-Host "Windows candidate $id in $output"
} finally {
    $env:CARGO_TARGET_DIR = $originalTarget
    $env:RGINE_LAUNCHER_HOME = $originalState
    # Both cleanup paths were allocated above under their respective parent directories.
    if (Test-Path -LiteralPath $staging) {
        Remove-Item -Recurse -Force -LiteralPath $staging
    }
    Remove-Item -Recurse -Force -LiteralPath $scratch
}
