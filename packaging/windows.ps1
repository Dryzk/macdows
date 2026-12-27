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
    $plist=[xml](Get-Content -LiteralPath packaging/Info.plist -Raw)
    $version=$plist.SelectSingleNode('//key[.="CFBundleShortVersionString"]/following-sibling::string[1]').InnerText
    $build=$plist.SelectSingleNode('//key[.="CFBundleVersion"]/following-sibling::string[1]').InnerText
    $metadata=(Get-Item -LiteralPath $destination).VersionInfo
    if ($metadata.FileVersion -ne "$version.$build" -or $metadata.ProductVersion -ne $version) {
        throw 'Windows and Macdows.app version information differs'
    }
    Write-Host "Built $destination"
} finally {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS=$oldFlags
    Pop-Location
}
