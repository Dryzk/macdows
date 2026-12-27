param([string]$OutputDirectory = 'dist')
$ErrorActionPreference='Stop'
$oldFlags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
Push-Location (Join-Path $PSScriptRoot '..')
try {
    # Keep the preview portable on machines without the VC++ redistributable.
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="$oldFlags -C target-feature=+crt-static"
    cargo build --locked --release -p macdows --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Failed to build Macdows' }
    $folder=New-Item -ItemType Directory -Force -Path $OutputDirectory
    $destination=Join-Path $folder.FullName 'Macdows.exe'
    Copy-Item -LiteralPath target\x86_64-pc-windows-msvc\release\macdows.exe -Destination $destination
    Write-Host "Built $destination"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$oldFlags
    Pop-Location
}
