# Use an x64 Developer PowerShell with the Windows SDK and cl.exe.
# The automated tests replace interactive APIs with in-memory models.
# The optional visible fixture is compiled only. Open it manually when needed.
param([switch]$BuildManualWindow)
$ErrorActionPreference = 'Stop'
$compiler = (Get-Command -CommandType Application cl.exe -ErrorAction Stop).Source
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..\..')).Path
$dest = (New-Item -ItemType Directory -Force -Path (Join-Path $root 'target')).FullName

function Build-MacdowsTest([string] $Source, [string] $Name, [string[]] $Options) {
    $exe = Join-Path $dest "$Name.exe"
    $obj = Join-Path $dest "$Name.obj"
    $file = Join-Path $PSScriptRoot $Source
    & $compiler /nologo /W4 /EHsc /MT /std:c++20 /utf-8 /DNOMINMAX /DUNICODE /D_UNICODE /O2 "/Fe:$exe" "/Fo:$obj" $file user32.lib @Options
    if ($LASTEXITCODE -ne 0) { throw "Build failed for $Name" }
    if ($Source -eq 'interactive.cpp') {
        Write-Host "Manual test window built at $exe"
        return
    }
    & $exe
    if ($LASTEXITCODE -ne 0) { throw "Test failed for $Name" }
}

Build-MacdowsTest 'display_model.cpp' 'Macdows-DisplayModel' @('ole32.lib')
Build-MacdowsTest 'placement_model.cpp' 'Macdows-PlacementModel' @()
Build-MacdowsTest 'pointer_model.cpp' 'Macdows-PointerModel' @()
Build-MacdowsTest 'wheel_model.cpp' 'Macdows-WheelModel' @()
Build-MacdowsTest 'clipboard_model.cpp' 'Macdows-ClipboardModel' @()
Build-MacdowsTest 'surface_model.cpp' 'Macdows-SurfaceModel' @('gdi32.lib','imm32.lib','d2d1.lib','dwmapi.lib','winmm.lib')
if ($BuildManualWindow) {
    Build-MacdowsTest 'interactive.cpp' 'Macdows-WindowTest' @('gdi32.lib', '/link', '/subsystem:windows')
}
