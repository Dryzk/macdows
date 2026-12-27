$ErrorActionPreference='Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo build --locked --release -p macdows
    if ($LASTEXITCODE -ne 0) { throw 'Failed to build Macdows' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    Copy-Item -LiteralPath target\release\macdows.exe -Destination dist\Macdows.exe
    Write-Host "Built $PWD\dist\Macdows.exe"
} finally {
    Pop-Location
}
