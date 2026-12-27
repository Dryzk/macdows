$ErrorActionPreference='Stop'
$oldFlags=$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
Push-Location (Join-Path $PSScriptRoot '..')
try {
    # Keep the preview portable on machines without the VC++ redistributable.
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="$oldFlags -C target-feature=+crt-static"
    cargo build --locked --release -p macdows --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Failed to build Macdows' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    Copy-Item -LiteralPath target\x86_64-pc-windows-msvc\release\macdows.exe -Destination dist\Macdows.exe
    Write-Host "Built $PWD\dist\Macdows.exe"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$oldFlags
    Pop-Location
}
