# Every screen on the desktop, in the order mpv's --fs-screen counts them, with
# the GPU each one hangs off. One line of JSON. Changes nothing.
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Dev {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DD {
        public int cb;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string text;
        public int flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string id;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string key;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplayDevicesW(string d, uint i, ref DD dd, uint f);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    public static string Gpu(string dev) {
        for (uint i = 0; ; i++) {
            DD d = new DD(); d.cb = Marshal.SizeOf(typeof(DD));
            if (!EnumDisplayDevicesW(null, i, ref d, 0)) return "";
            if (d.name == dev) return d.text;
        }
    }
}
'@
# real pixels on every screen, whatever scaling each one has
[void][Dev]::SetProcessDpiAwarenessContext([IntPtr](-4))
$out = @()
$i = 0
foreach ($s in [System.Windows.Forms.Screen]::AllScreens) {
    $out += [pscustomobject]@{
        index = $i; name = $s.DeviceName; gpu = [Dev]::Gpu($s.DeviceName); primary = [bool]$s.Primary
        x = $s.Bounds.X; y = $s.Bounds.Y; w = $s.Bounds.Width; h = $s.Bounds.Height
    }
    $i++
}
ConvertTo-Json -Compress -InputObject @($out)
