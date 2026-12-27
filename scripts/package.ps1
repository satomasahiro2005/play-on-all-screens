# Builds what gets published, into dist\:
#   mpv-bridge-setup.exe       the Windows app
#   mpv-bridge-extension.zip   the upload for the Chrome Web Store
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dist = "$root\dist"; $tmp = "$dist\tmp"
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force "$tmp\app\host", "$tmp\app\scripts", "$tmp\ext" | Out-Null
& "$PSScriptRoot\build.ps1" -Out "$tmp\app\host\mirror.exe"
$files = 'server.js','store.js','media.js','player.js','lights.js','tools.js','qr.js','mpv_bridge.js','mpv_bridge.bat','mpv-input.conf','remote.html','remote.js','extension_id.txt'
foreach ($f in $files) { Copy-Item "$root\host\$f" "$tmp\app\host" }
Copy-Item "$root\scripts\screens.ps1" "$tmp\app\scripts"
Copy-Item "$root\LICENSE" "$tmp\app"
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
function Zip($from, $to) {
    # by hand: CreateFromDirectory writes backslashes here, which the store refuses
    $z = [IO.Compression.ZipFile]::Open($to, 'Create')
    Get-ChildItem $from -Recurse -File | ForEach-Object {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $_.FullName, $_.FullName.Substring($from.Length + 1).Replace('\', '/'))
    }
    $z.Dispose()
}
Zip "$tmp\app" "$tmp\payload.zip"
$icon = if (Test-Path "$root\setup\icon.ico") { "-win32icon:$root\setup\icon.ico" } else { "" }
$csc = @('-nologo', '-target:winexe', '-optimize+', "-out:$dist\mpv-bridge-setup.exe", "-win32manifest:$root\setup\setup.manifest", $icon,
    '-r:System.dll', '-r:System.Core.dll', '-r:System.Drawing.dll', '-r:System.Windows.Forms.dll', '-r:System.IO.Compression.dll',
    "-resource:$tmp\payload.zip,payload.zip", "-resource:$root\setup\downloads.txt,downloads.txt", "$root\setup\Setup.cs") | Where-Object { $_ }
if ($icon) { $csc = $csc | Where-Object { $_ -notlike '-win32manifest*' }; $csc += "-win32manifest:$root\setup\setup.manifest" }
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" @csc
if ($LASTEXITCODE) { throw "setup did not build" }
# The store gives the extension its own key and refuses one that brings a key.
Copy-Item "$root\extension\*" "$tmp\ext" -Recurse
$m = [IO.File]::ReadAllText("$tmp\ext\manifest.json") -replace '\s*"key":\s*"[^"]*",', ''
[IO.File]::WriteAllText("$tmp\ext\manifest.json", $m, (New-Object Text.UTF8Encoding($false)))
$null = ConvertFrom-Json $m
Zip "$tmp\ext" "$dist\mpv-bridge-extension.zip"
Remove-Item $tmp -Recurse -Force
Get-ChildItem $dist | ForEach-Object { "{0}  {1:n0} KB" -f $_.Name, ($_.Length / 1KB) }
