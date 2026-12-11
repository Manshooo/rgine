# Verify the retained archives after relocating them, with Rust off PATH.
# Run with PowerShell 7.4 or newer. Frame checks require a Windows desktop.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $CandidateDirectory,
    [Parameter(Mandatory)] [string] $EvidenceDirectory,
    [switch] $SkipGraphics
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows) {
    throw 'Candidate verification requires Windows.'
}
$candidate = (Resolve-Path -LiteralPath $CandidateDirectory).Path
$evidence = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($EvidenceDirectory)
if (Test-Path -LiteralPath $evidence) {
    throw "Evidence directory already exists: $evidence"
}

$verified = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $candidate 'SHA256SUMS')) {
    if ($line -cnotmatch '^([0-9a-f]{64})  (candidate\.json|rgine-(sdk|platformer)-[0-9A-Za-z.+-]+\.zip)$') {
        throw "Invalid checksum entry: $line"
    }
    $hash = $Matches[1]
    $name = $Matches[2]
    if ($verified.ContainsKey($name) -or
        (Get-FileHash -LiteralPath (Join-Path $candidate $name) -Algorithm SHA256).Hash -ne $hash) {
        throw "Duplicate or mismatched checksum for $name"
    }
    $verified[$name] = $true
}
if ($verified.Count -ne 3 -or !$verified.ContainsKey('candidate.json')) {
    throw 'Expected checksums for the candidate metadata and its two ZIPs.'
}
$metadata = Get-Content -LiteralPath (Join-Path $candidate 'candidate.json') -Raw | ConvertFrom-Json
if ($metadata.revision -cnotmatch '^[0-9a-f]{40}$' -or $metadata.host -ne 'x86_64-pc-windows-msvc') {
    throw 'Invalid revision or host in candidate metadata.'
}
$id = "$($metadata.version)-windows-x64-$($metadata.revision.Substring(0, 12))"
if ($metadata.sdk -cne "rgine-sdk-$id.zip" -or $metadata.game -cne "rgine-platformer-$id.zip" -or
    !$verified.ContainsKey($metadata.sdk) -or !$verified.ContainsKey($metadata.game)) {
    throw 'Candidate metadata does not name both verified archives.'
}

function Test-FirstFrame($Name, $Executable, $Arguments) {
    $stdout = Join-Path $evidence "$Name.stdout.log"
    $stderr = Join-Path $evidence "$Name.stderr.log"
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -WorkingDirectory $work `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr -WindowStyle Hidden -PassThru
    try {
        for ($attempt = 0; $attempt -lt 30; $attempt++) {
            if (Select-String -LiteralPath $stdout, $stderr -SimpleMatch 'presented frame' -Quiet) {
                Write-Host "$Name presented a frame."
                return
            }
            if ($process.HasExited) { break }
            Start-Sleep -Seconds 1
        }
        Get-Content -LiteralPath $stdout, $stderr -Tail 35
        throw "$Name did not present a frame. See $evidence."
    } finally {
        if (!$process.HasExited) {
            if (!$process.CloseMainWindow() -or !$process.WaitForExit(5000)) {
                Stop-Process -InputObject $process -Force
            }
        }
        $process.Dispose()
    }
}

$null = New-Item -Path $evidence -ItemType Directory
$scratch = [System.IO.Directory]::CreateTempSubdirectory('rgine-verify-').FullName
$savedPath = $env:Path
$savedState = $env:RGINE_LAUNCHER_HOME
$savedLog = $env:RUST_LOG
try {
    foreach ($name in 'candidate.json', 'SHA256SUMS') {
        Copy-Item -LiteralPath (Join-Path $candidate $name) -Destination $evidence
    }
    $sdk = Join-Path $scratch 'Relocated SDK'
    $game = Join-Path $scratch 'Relocated Game'
    $work = Join-Path $scratch 'Working Directory'
    [System.IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $candidate $metadata.sdk), $sdk)
    [System.IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $candidate $metadata.game), $game)
    $null = New-Item -Path $work -ItemType Directory
    foreach ($file in '.cargo/config.toml', 'LICENSE-MIT', 'LICENSE-APACHE', 'Cargo.lock',
        'templates/platformer-3d/Cargo.lock', 'templates/platformer-3d/assets/fonts/ABeeZee-OFL.txt') {
        if (!(Test-Path -LiteralPath (Join-Path $sdk $file) -PathType Leaf)) {
            throw "SDK is missing $file"
        }
    }
    $marker = Get-Content -LiteralPath (Join-Path $sdk 'sdk.ron') -Raw
    if (!$marker.Contains('revision: "' + $metadata.revision + '"') -or
        !$marker.Contains('version: "' + $metadata.version + '"')) {
        throw 'The SDK marker and candidate metadata disagree.'
    }
    foreach ($file in 'platformer-3d.exe', 'game.pak', 'licenses/triple_buffer.txt', 'licenses/ABeeZee-OFL.txt') {
        if (!(Test-Path -LiteralPath (Join-Path $game $file) -PathType Leaf)) {
            throw "Game package is missing $file"
        }
    }
    $env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
    $env:RGINE_LAUNCHER_HOME = Join-Path $scratch 'Empty Registry'
    $env:RUST_LOG = 'engine_render=debug'
    Push-Location -LiteralPath $work
    try {
        $quit = Join-Path $work 'quit.txt'
        Set-Content -LiteralPath $quit -Value 'q'
        $menuOutput = Join-Path $evidence 'launcher.stdout.log'
        $menu = Start-Process -FilePath (Join-Path $sdk 'bin/engine-launcher.exe') -WorkingDirectory $work `
            -RedirectStandardInput $quit -RedirectStandardOutput $menuOutput `
            -RedirectStandardError (Join-Path $evidence 'launcher.stderr.log') -WindowStyle Hidden -PassThru -Wait
        if ($menu.ExitCode -ne 0 -or !(Select-String -LiteralPath $menuOutput -SimpleMatch "rgine $($metadata.version)" -Quiet)) {
            throw 'The installed launcher did not open its SDK menu.'
        }
        if (!$SkipGraphics) {
            $project = Join-Path $work 'Empty Project'
            & (Join-Path $sdk 'bin/engine-cli.exe') new empty $project
            $manifest = Join-Path $project 'project.ron'
            if (!(Test-Path -LiteralPath (Join-Path $project 'assets/level.scene.ron') -PathType Leaf)) {
                throw 'The installed CLI did not instantiate Empty Project.'
            }
            Test-FirstFrame 'editor' (Join-Path $sdk 'bin/engine-editor.exe') @('"' + $manifest + '"')
            Test-FirstFrame 'game' (Join-Path $game 'platformer-3d.exe') @()
        }
    } finally {
        Pop-Location
    }
    if ($SkipGraphics) {
        Write-Host 'Verified checksums, both archive layouts and launcher startup without Rust on PATH.'
    } else {
        Write-Host 'Verified both archives and frame presentation without Rust on PATH.'
    }
} finally {
    $env:Path = $savedPath
    $env:RGINE_LAUNCHER_HOME = $savedState
    $env:RUST_LOG = $savedLog
    Remove-Item -Recurse -Force -LiteralPath $scratch
}
