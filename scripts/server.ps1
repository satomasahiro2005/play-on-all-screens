# The player's server: status, and the address to open on a phone.
#   scripts\server.ps1            status
#   scripts\server.ps1 -Start     start it, or restart it
#   scripts\server.ps1 -Stop
# The extension starts it by itself; this is for after editing host\.
param([switch]$Start, [switch]$Stop)
$entry = Join-Path (Split-Path $PSScriptRoot -Parent) "host\server.js"
function Get-Server {
    Get-CimInstance Win32_Process -Filter "Name='node.exe'" | Where-Object { $_.CommandLine -like "*mpv-bridge*server.js*" }
}
if ($Start -or $Stop) {
    Get-Server | ForEach-Object { Stop-Process -Id $_.ProcessId -Force; "stopped $($_.ProcessId)" }
}
if ($Start) {
    $node = (Get-Command node.exe).Source
    (New-Object -ComObject WScript.Shell).Run("""$node"" ""$entry""", 0, $false) | Out-Null
    Start-Sleep -Milliseconds 1200
}
$up = @(Get-Server)
if (-not $up.Count) { "not running"; return }
"running: pid $($up.ProcessId -join ', ')"
Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike "127.*" -and $_.PrefixOrigin -ne "WellKnown" } |
    ForEach-Object { "  http://$($_.IPAddress):8777/" }
