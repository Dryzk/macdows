# Build a portable ZIP and an offline, bilingual Windows setup executable.
# Run in PowerShell 7 with Node.js, MSVC x64 and Inno Setup 6.5+ installed.
param([string]$Compiler, [string]$OutputDirectory = 'dist')

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $root 'target\setup-x64'
$cache = Join-Path $root 'target\setup-downloads'
if (![IO.Path]::IsPathRooted($OutputDirectory)) { $OutputDirectory = Join-Path $root $OutputDirectory }
foreach ($dir in $work,$cache,$OutputDirectory) {
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
}
if (!$Compiler) {
    $Compiler = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (!$Compiler) { throw 'Provide -Compiler with the path to ISCC.exe.' }

function Get-VerifiedSource([string]$Name, [string]$Url, [string]$Digest) {
    $dest = Join-Path $cache $Name
    if (!(Test-Path -LiteralPath $dest)) {
        Invoke-WebRequest -Uri $Url -OutFile $dest -TimeoutSec 90
    }
    if ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $Digest) {
        throw "Source checksum mismatch for $Name"
    }
}

function Invoke-DisplayCheck([string]$Mode) {
    $process = Start-Process -FilePath $helper -ArgumentList $Mode -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Display helper $Mode failed ($($process.ExitCode))" }
}

Get-VerifiedSource 'zakovdd.zip' 'https://github.com/qiin2333/zako-vdd/releases/download/v0.18.4/zakovdd.zip' '02ed52608f285453bf8f779762b8233f17a09c908ae01222d3a234dd8e97bb41'
Get-VerifiedSource 'ZakoVDD-LICENSE.txt' 'https://raw.githubusercontent.com/qiin2333/zako-vdd/v0.18.4/LICENSE' 'c2285c867ddc9b88f43b4f8fa2c77a9eec66207166c1217b37353a2ccd62ac03'
Get-VerifiedSource 'ChineseSimplified.isl' 'https://raw.githubusercontent.com/jrsoftware/issrc/6ef32198ef1f7b7b375cd4b6b90896c2a58eb4c2/Files/Languages/ChineseSimplified.isl' 'e0b0b350e2245f3c5e65586dfe43d574f6e7f06f2261149aba284954b3fc9a8d'
Copy-Item -LiteralPath "$cache\ChineseSimplified.isl","$cache\ZakoVDD-LICENSE.txt" -Destination $work
$bundle = [IO.Compression.ZipFile]::OpenRead("$cache\zakovdd.zip")
try {
    foreach ($name in 'ZakoVDD.inf','ZakoVDD.dll','zakovdd.cat','ZakoVDD.cer') {
        [IO.Compression.ZipFileExtensions]::ExtractToFile($bundle.GetEntry($name), "$work\$name", $true)
    }
} finally {
    $bundle.Dispose()
}

$vswhere=Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$vs){throw 'Install Visual Studio C++ x64 build tools.'}
Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64 -no_logo' | Out-Null
$helper=Join-Path $work 'DriverSetup.exe'
& cl.exe /nologo /MT /O2 /std:c++20 /W4 /utf-8 /EHsc /guard:cf /DUNICODE /D_UNICODE "/Fe:$helper" "/Fo:$work\driver.obj" "$root\packaging\setup\driver.cpp" /link /SUBSYSTEM:WINDOWS /DYNAMICBASE /NXCOMPAT /guard:cf setupapi.lib newdev.lib crypt32.lib cryptui.lib uuid.lib
if ($LASTEXITCODE) {throw 'Driver helper build failed.'}

Invoke-DisplayCheck '--test'
Invoke-DisplayCheck '--verify'

& "$PSScriptRoot\windows.ps1" -OutputDirectory $work
& node "$PSScriptRoot\notices.cjs" "$work\THIRD-PARTY.txt"
if ($LASTEXITCODE) { throw 'Notice generation failed.' }
$version = (Get-Item -LiteralPath "$work\Macdows.exe").VersionInfo.ProductVersion
Copy-Item -LiteralPath "$root\LICENSE" -Destination "$work\LICENSE.txt"
$portable = Join-Path $OutputDirectory "Macdows-$version-Windows-x64-Portable.zip"
Compress-Archive -LiteralPath "$work\Macdows.exe","$work\LICENSE.txt","$work\THIRD-PARTY.txt" -DestinationPath $portable -Force
& $Compiler /Qp "/DStage=$work" "/DDestination=$OutputDirectory" "$PSScriptRoot\setup\Macdows.iss"
if ($LASTEXITCODE) { throw 'Setup compilation failed.' }
Write-Host "Built Windows x64 packages in $OutputDirectory"
