# Richtet Compiler, Linker und das lokale Windows SDK (.sdk) fuer diese PowerShell ein.
# Aufruf vor dem Bauen:  . .\build-env.ps1
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$msvc = (Get-ChildItem "$vs\VC\Tools\MSVC" | Sort-Object Name | Select-Object -Last 1).FullName
$inc = (Get-ChildItem "$PSScriptRoot\.sdk\cpp\c\Include" | Sort-Object Name | Select-Object -Last 1).FullName
$bin = (Get-ChildItem "$PSScriptRoot\.sdk\cpp\c\bin" | Sort-Object Name | Select-Object -Last 1).FullName
$lib = "$PSScriptRoot\.sdk\x64\c"
$env:VCINSTALLDIR = "$vs\VC\"
$env:VCToolsInstallDir = "$msvc\"
$env:VSCMD_ARG_TGT_ARCH = 'x64'
$env:INCLUDE = "$msvc\include;$inc\ucrt;$inc\um;$inc\shared;$inc\winrt"
$env:LIB = "$msvc\lib\x64;$lib\ucrt\x64;$lib\um\x64"
$tools = "$msvc\bin\Hostx64\x64;$bin\x64;$env:USERPROFILE\.cargo\bin"
if (-not $env:PATH.StartsWith($tools)) { $env:PATH = "$tools;$env:PATH" }
