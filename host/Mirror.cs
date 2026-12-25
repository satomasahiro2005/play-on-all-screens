// Shows one window's live picture on every other screen.
//
//   mirror.exe <title of the window> [small]
//
// The windows here hold no video. Each is a black surface with a DWM thumbnail
// on it - the thing behind taskbar previews - so Windows composes the player's
// current frame onto every screen itself. One decode, one player, and nothing
// that could be out of step. Leaves when the player's window does.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Native {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct SIZE { public int W, H; }
    [StructLayout(LayoutKind.Sequential)] public struct PROPS {
        public int flags; public RECT dst; public RECT src; public byte opacity;
        [MarshalAs(UnmanagedType.Bool)] public bool visible;
        [MarshalAs(UnmanagedType.Bool)] public bool clientOnly;
    }
    [DllImport("dwmapi.dll")] public static extern int DwmRegisterThumbnail(IntPtr dst, IntPtr src, out IntPtr id);
    [DllImport("dwmapi.dll")] public static extern int DwmUnregisterThumbnail(IntPtr id);
    [DllImport("dwmapi.dll")] public static extern int DwmUpdateThumbnailProperties(IntPtr id, ref PROPS p);
    [DllImport("dwmapi.dll")] public static extern int DwmQueryThumbnailSourceSize(IntPtr id, out SIZE s);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int how);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out Point p);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint what);
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
    public delegate void EventProc(IntPtr hook, uint e, IntPtr h, int o, int c, uint thread, uint time);
    [DllImport("user32.dll")] public static extern IntPtr SetWinEventHook(uint from, uint to, IntPtr mod, EventProc f, uint pid, uint thread, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool on);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    public delegate bool WinProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] public static extern bool EnumWindows(WinProc f, IntPtr p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint f);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int t, uint f);
    public delegate bool MonProc(IntPtr m, IntPtr dc, ref RECT r, IntPtr p);
    [DllImport("user32.dll")] public static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonProc f, IntPtr p);
}

class Pane : Form {
    static readonly Cursor Blank = new Cursor(new Bitmap(1, 1).GetHicon());
    readonly Timer idle = new Timer { Interval = 1000 };
    Point mouse = new Point(-1, -1);
    readonly IntPtr source;
    readonly Rectangle at;
    IntPtr thumb;
    Native.SIZE last;

    public Pane(IntPtr source, Rectangle at, string title) {
        this.source = source; this.at = at;
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.None;
        ShowInTaskbar = false;
        BackColor = Color.Black;
        Text = title;
        // As over the player itself: there while it moves, gone a second later.
        Cursor = Blank;
        idle.Tick += delegate { idle.Stop(); Cursor = Blank; };
        MouseDown += delegate { Native.SetForegroundWindow(source); };
    }
    protected override void OnMouseMove(MouseEventArgs e) {
        base.OnMouseMove(e);
        // Windows also sends this when something else moved, not the mouse.
        if (e.Location == mouse) return;
        bool first = mouse.X < 0;
        mouse = e.Location;
        if (first) return;
        Cursor = Cursors.Default;
        idle.Stop(); idle.Start();
    }
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get { var p = base.CreateParams; p.ExStyle |= 0x08000000 | 0x80; return p; } // no-activate, tool window
    }
    protected override void OnShown(EventArgs e) {
        base.OnShown(e);
        Native.SetWindowPos(Handle, IntPtr.Zero, at.X, at.Y, at.Width, at.Height, 0x14);
        Program.Raise(Handle);
        Native.DwmRegisterThumbnail(Handle, source, out thumb);
        Fit();
    }
    // As large as fits with its shape kept. Checked again on a timer because
    // the player's window can change size under it.
    public void Fit() {
        Native.SIZE s;
        if (thumb == IntPtr.Zero || Native.DwmQueryThumbnailSourceSize(thumb, out s) != 0 || s.W == 0 || s.H == 0) return;
        if (s.W == last.W && s.H == last.H) return;
        last = s;
        double k = Math.Min((double)at.Width / s.W, (double)at.Height / s.H);
        int w = (int)Math.Round(s.W * k), h = (int)Math.Round(s.H * k);
        int x = (at.Width - w) / 2, y = (at.Height - h) / 2;
        var p = new Native.PROPS();
        p.flags = 1 | 4 | 8 | 16;
        p.dst = new Native.RECT { L = x, T = y, R = x + w, B = y + h };
        p.opacity = 255; p.visible = true; p.clientOnly = true;
        Native.DwmUpdateThumbnailProperties(thumb, ref p);
    }
    protected override void OnFormClosed(FormClosedEventArgs e) {
        if (thumb != IntPtr.Zero) Native.DwmUnregisterThumbnail(thumb);
        base.OnFormClosed(e);
    }
}

static class Program {
    // Windows keeps whatever is in use above anything another program raises, and
    // that is the browser the button was just pressed in. So the player has to
    // become the one in use - which is also what makes Esc reach it.
    public static void Front(IntPtr h) {
        Raise(h);
        uint me = Native.GetCurrentThreadId(), user = Native.GetWindowThreadProcessId(Native.GetForegroundWindow(), IntPtr.Zero);
        bool joined = user != 0 && user != me && Native.AttachThreadInput(me, user, true);
        Native.BringWindowToTop(h);
        Native.SetForegroundWindow(h);
        if (joined) Native.AttachThreadInput(me, user, false);
    }

    // To the top, but not kept there: other windows can still be brought up over it.
    public static void Raise(IntPtr h) {
        if (Native.IsIconic(h)) Native.ShowWindowAsync(h, 4);
        Native.SetWindowPos(h, new IntPtr(-1), 0, 0, 0, 0, 0x13);
        Native.SetWindowPos(h, new IntPtr(-2), 0, 0, 0, 0, 0x13);
    }

    static int RaiseAll(string title) {
        IntPtr player = Native.FindWindowW(null, title);
        if (player == IntPtr.Zero) return 1;
        Front(player);
        var s = new System.Text.StringBuilder(256);
        Native.EnumWindows(delegate(IntPtr h, IntPtr p) {
            s.Length = 0;
            Native.GetWindowTextW(h, s, 256);
            if (s.ToString() == title + " mirror") Raise(h);
            return true;
        }, IntPtr.Zero);
        return 0;
    }

    [STAThread]
    static int Main(string[] a) {
        Native.SetProcessDpiAwarenessContext(new IntPtr(-4));
        if (a.Length > 1 && a[1] == "raise") return RaiseAll(a[0]);
        bool small = a.Length > 1 && a[1] == "small";
        IntPtr src = IntPtr.Zero;
        var t = Stopwatch.StartNew();
        while (src == IntPtr.Zero) {
            src = Native.FindWindowW(null, a[0]);
            if (src != IntPtr.Zero) break;
            if (t.ElapsedMilliseconds > 15000) return 1;
            System.Threading.Thread.Sleep(30);
        }
        // Where the player ends up, not where its window is first created.
        System.Threading.Thread.Sleep(250);
        if (!small) Front(src);
        IntPtr home = Native.MonitorFromWindow(src, 2);
        var panes = new List<Pane>();
        Native.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr m, IntPtr dc, ref Native.RECT r, IntPtr p) {
            if (m != home) {
                var at = new Rectangle(r.L, r.T, r.R - r.L, r.B - r.T);
                if (small) at = new Rectangle(r.L + 40, r.T + 40, 320, 200);
                panes.Add(new Pane(src, at, a[0] + " mirror"));
            }
            return true;
        }, IntPtr.Zero);
        Console.WriteLine(panes.Count);
        Console.Out.Flush();
        if (panes.Count == 0) return 0;
        foreach (var p in panes) p.Show();
        // Called up from the taskbar or with Alt+Tab, the player brings the other
        // screens along. A click on the picture itself does not: there may be
        // windows in front of it elsewhere, and they are there on purpose.
        Native.EventProc came = delegate(IntPtr hook, uint e, IntPtr h, int o, int c, uint thread, uint time) {
            if (h != src) return;
            Point at;
            Native.GetCursorPos(out at);
            IntPtr under = Native.GetAncestor(Native.WindowFromPoint(at), 2);
            bool onPicture = under == src || panes.Exists(delegate(Pane p) { return p.Handle == under; });
            if (onPicture && Native.GetAsyncKeyState(1) < 0) return;
            foreach (var p in panes) Raise(p.Handle);
        };
        Native.SetWinEventHook(3, 3, IntPtr.Zero, came, 0, 0, 0);
        var timer = new Timer { Interval = 200 };
        timer.Tick += delegate {
            if (!Native.IsWindow(src)) { Application.Exit(); return; }
            foreach (var p in panes) p.Fit();
        };
        timer.Start();
        Application.Run();
        GC.KeepAlive(came);
        return 0;
    }
}
