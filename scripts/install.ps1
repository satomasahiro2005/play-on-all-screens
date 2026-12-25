# Runs mpv-bridge from this folder: builds the mirror and points the browsers'
# native messaging at it. mpv, yt-dlp and Node.js have to be installed already.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$name = 'ai.nemut.mpv_bridge'
& "$PSScriptRoot\build.ps1"
$ids = [regex]::Matches((Get-Content "$root\host\extension_id.txt" -Raw), '[a-p]{32}') | ForEach-Object { "chrome-extension://$($_.Value)/" }
[IO.File]::WriteAllText("$root\host\$name.json", (@{
    name = $name; description = 'mpv-bridge'; path = "$root\host\mpv_bridge.bat"
    type = 'stdio'; allowed_origins = @($ids)
} | ConvertTo-Json -Depth 4), (New-Object Text.UTF8Encoding($false)))
foreach ($b in 'Google\Chrome', 'Microsoft\Edge', 'BraveSoftware\Brave-Browser', 'Vivaldi', 'Chromium') {
    $key = "HKCU:\Software\$b\NativeMessagingHosts\$name"
    New-Item -Path $key -Force | Out-Null
    Set-ItemProperty -Path $key -Name '(Default)' -Value "$root\host\$name.json"
}
"Load $root\extension at chrome://extensions"
