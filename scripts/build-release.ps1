$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$separator = [char]0x1f
try {
    # Rust embeds source locations in panic messages. Remove local user paths.
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build/user${separator}--remap-path-prefix=$workspace=/build/cloudvault"
    Push-Location $workspace
    try {
        npm run tauri -- build
        if ($LASTEXITCODE -ne 0) { throw "Tauri build failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $workspace 'src-tauri/target' }
    $binary = Join-Path $target 'release/cloudvault.exe'
    $bytes = [IO.File]::ReadAllBytes($binary)
    $ascii = [Text.Encoding]::Latin1.GetString($bytes)
    if ($ascii.Contains($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -or
        $ascii.Contains($env:USERPROFILE.Replace('\', '/'), [StringComparison]::OrdinalIgnoreCase)) {
        throw 'The release executable contains a local user path'
    }
} finally { $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags }
