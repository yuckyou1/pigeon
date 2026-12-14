param([string] $CandidateDirectory = 'test-results/professional-beta/candidate')

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$workspace = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
$originalTarget = $env:CARGO_TARGET_DIR

Push-Location -LiteralPath $workspace
try {
    # Rust remapping is textual. Preserve a neutral source path for each separator convention.
    $roots = [ordered]@{}
    $roots[$env:USERPROFILE] = '/pigeon-build/user'
    $roots[$workspace] = '/pigeon-src'
    if ($env:CARGO_HOME) { $roots[(Resolve-Path -LiteralPath $env:CARGO_HOME).Path] = '/pigeon-dependencies/cargo' }
    if ($env:RUSTUP_HOME) { $roots[(Resolve-Path -LiteralPath $env:RUSTUP_HOME).Path] = '/pigeon-dependencies/rustup' }
    if ($env:CARGO_TARGET_DIR) {
        $env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
        $roots[$env:CARGO_TARGET_DIR] = '/pigeon-build/target'
    }
    $flags = @(foreach ($prefix in $roots.Keys | Sort-Object Length) {
        foreach ($variant in @($prefix, $prefix.Replace('\', '/')) | Select-Object -Unique) {
            '--remap-path-prefix=' + $variant + '=' + $roots[$prefix]
        }
    })
    $flags += '-C', 'link-arg=/PDBALTPATH:%_PDB%'
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f

    $target = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) } else { Join-Path $workspace 'src-tauri/target' }
    $version = (Get-Content -LiteralPath 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
    $tauri = @('build', '--bundles', 'nsis', '--ci', '--no-sign', '--no-binary-patching', '--', '--locked')
    node node_modules/@tauri-apps/cli/tauri.js @tauri

    $binary = Join-Path $target 'release/pigeon.exe'
    $setup = Join-Path $target "release/bundle/nsis/Pigeon_${version}_x64-setup.exe"
    foreach ($path in @($binary, $setup)) {
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw 'A requested Windows artifact is missing.' }
    }

    $destination = New-Item -ItemType Directory -Path $CandidateDirectory -Force
    $artifacts = @($binary, $setup) | ForEach-Object {
        Copy-Item -LiteralPath $_ -Destination $destination.FullName -Force -PassThru
    }
    $scanPaths = @($artifacts.FullName)
    node scripts/check-windows-artifacts.mjs @scanPaths | Tee-Object -FilePath (Join-Path $destination.FullName 'artifact-scan.jsonl')
    if ($LASTEXITCODE -ne 0) { throw 'Artifact scan failed. Resolve the listed markers before distribution.' }

    $artifacts | ForEach-Object {
        (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant() + '  ' + $_.Name
    } | Set-Content -LiteralPath (Join-Path $destination.FullName 'SHA256SUMS.txt') -Encoding utf8NoBOM
    foreach ($notice in @('LICENSE', 'THIRD_PARTY_NOTICES.md', 'THIRD_PARTY_NOTICES.txt')) {
        Copy-Item -LiteralPath $notice -Destination $destination.FullName -Force
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    $env:CARGO_TARGET_DIR = $originalTarget
    Pop-Location
}
