# Builds mirror.exe with the C# compiler that comes with Windows.
param([string]$Out)
$root = Split-Path $PSScriptRoot -Parent
if (-not $Out) { $Out = "$root\host\mirror.exe" }
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" -nologo -target:winexe -optimize+ `
    "-out:$Out" -r:System.Windows.Forms.dll -r:System.Drawing.dll "$root\host\Mirror.cs"
if ($LASTEXITCODE) { throw "mirror.exe did not build" }
