// Shows one window's live picture on every other screen.
//
//   mirror.exe <title of the window> <the player's pipe> [small [WxH+X+Y]]
//
// The windows here hold no video. Each is a black surface with DWM thumbnails
// on it - the thing behind taskbar previews - so Windows composes the player's
// current frame onto every screen itself. One decode, one player, and nothing
// that could be out of step. Leaves when the player's window does.
//
// One thumbnail is the video without the black bars the player's own screen
// needs, as large as this screen allows. The other is the player's controls,
// while they are up; see Fit for where they go. The mouse here is passed on to the
// player, so the controls come up and work on every screen.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO.Pipes;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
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
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref Point p);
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

// The player, over its pipe: where in its window the video is, and the mouse.
class Player {
    // The height of the controls: 55 of mpv's 720 lines, at any size.
    public const double Bar = 55 / 720.0;
    readonly NamedPipeClientStream pipe;
    readonly object gate = new object();
    Rectangle video;
    Size window;

    public Player(string name) {
        pipe = new NamedPipeClientStream(".", name, PipeDirection.InOut, PipeOptions.Asynchronous);
        new Thread(Read) { IsBackground = true }.Start();
    }
    void Read() {
        try {
            pipe.Connect(15000);
            Send("\"observe_property\",1,\"osd-dimensions\"");
            var lines = new System.IO.StreamReader(pipe, new UTF8Encoding(false));
            string line;
            while ((line = lines.ReadLine()) != null) {
                if (line.IndexOf("\"osd-dimensions\"", StringComparison.Ordinal) < 0) continue;
                var v = new Dictionary<string, int>();
                foreach (Match m in Regex.Matches(line, "\"(w|h|ml|mt|mr|mb)\":(-?[0-9]+)")) v[m.Groups[1].Value] = int.Parse(m.Groups[2].Value);
                if (v.Count < 6) continue;
                int l = Math.Max(0, v["ml"]), t = Math.Max(0, v["mt"]), r = v["w"] - Math.Max(0, v["mr"]), b = v["h"] - Math.Max(0, v["mb"]);
                lock (gate) {
                    window = new Size(v["w"], v["h"]);
                    video = r - l < 16 || b - t < 16 ? Rectangle.Empty : Rectangle.FromLTRB(l, t, r, b);
                }
            }
        } catch (Exception) { }   // without it: the whole window, and no mouse
    }
    public void Send(string command) {
        var b = Encoding.UTF8.GetBytes("{\"command\":[" + command + "]}\n");
        try { if (pipe.IsConnected) pipe.BeginWrite(b, 0, b.Length, delegate(IAsyncResult a) { try { pipe.EndWrite(a); } catch (Exception) { } }, null); } catch (Exception) { }
    }
    public void Mouse(Point p) { Send("\"mouse\"," + p.X + "," + p.Y); }

    // The part of the window to show. All of it if the player has not said, or
    // spoke of a size the window no longer has.
    public Rectangle Part(int w, int h) {
        lock (gate) return video.IsEmpty || window.Width != w || window.Height != h ? new Rectangle(0, 0, w, h) : video;
    }
}

class Pane : Form {
    // When the mouse last moved over any of the screens, and whether it is on the
    // controls or holding one of them: all that keeps them up.
    public static readonly Stopwatch Moved = new Stopwatch();
    public static Pane Over;
    public static bool Held;
    readonly Player player;
    Rectangle part, shown, barAt;
    Size size;
    bool up;
    IntPtr bar;
    bool send;
    static readonly Cursor Blank = new Cursor(new Bitmap(1, 1).GetHicon());
    readonly System.Windows.Forms.Timer idle = new System.Windows.Forms.Timer { Interval = 1000 };
    Point mouse = new Point(-1, -1);
    readonly IntPtr source;
    readonly Rectangle at;
    IntPtr thumb;

    public Pane(IntPtr source, Rectangle at, string title, Player player) {
        this.source = source; this.at = at; this.player = player;
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.None;
        ShowInTaskbar = false;
        BackColor = Color.Black;
        Text = title;
        // As over the player itself: there while it moves, gone a second later.
        Cursor = Blank;
        idle.Tick += delegate { idle.Stop(); Cursor = Blank; };
    }
    protected override void OnMouseMove(MouseEventArgs e) {
        base.OnMouseMove(e);
        // Windows also sends this when something else moved, not the mouse.
        if (e.Location == mouse) return;
        bool first = mouse.X < 0;
        mouse = e.Location;
        if (first) return;
        Over = this; send = true;
        Moved.Restart();
        Cursor = Cursors.Default;
        idle.Stop(); idle.Start();
    }
    public bool OnBar { get { return barAt.Contains(mouse); } }

    // From here to the same spot in the player's window.
    Point There(Point p) {
        double line = size.Height * (1 - Player.Bar);
        if (barAt.Contains(p)) return new Point((p.X - barAt.X) * size.Width / barAt.Width, (int)Math.Min(size.Height - 1, line + (p.Y - barAt.Y) * size.Height * Player.Bar / barAt.Height));
        if (shown.Width < 1 || shown.Height < 1) return p;
        double x = part.X + (double)(p.X - shown.X) * part.Width / shown.Width, y = part.Y + (double)(p.Y - shown.Y) * part.Height / shown.Height;
        return new Point((int)Math.Max(0, Math.Min(size.Width - 1, x)), (int)Math.Max(0, Math.Min(line - 2, y)));
    }
    // A mouse can move a thousand times a second; the player hears of it with
    // the timer.
    public void Tell() {
        if (!send) return;
        send = false;
        player.Mouse(There(mouse));
    }
    protected override void OnMouseDown(MouseEventArgs e) {
        base.OnMouseDown(e);
        Native.SetForegroundWindow(source);
        if (e.Button == MouseButtons.XButton1) player.Send("\"keypress\",\"MBTN_BACK\"");
        if (e.Button == MouseButtons.XButton2) player.Send("\"keypress\",\"MBTN_FORWARD\"");
        if (e.Button != MouseButtons.Left || !up || !barAt.Contains(e.Location)) return;
        mouse = e.Location; send = true; Tell();
        Held = true;
        player.Send("\"keydown\",\"MBTN_LEFT\"");
    }
    protected override void OnMouseUp(MouseEventArgs e) {
        base.OnMouseUp(e);
        if (e.Button != MouseButtons.Left || !Held) return;
        mouse = e.Location; send = true; Tell();
        Held = false;
        player.Send("\"keyup\",\"MBTN_LEFT\"");
    }
    protected override void OnMouseWheel(MouseEventArgs e) {
        base.OnMouseWheel(e);
        player.Send("\"keypress\",\"" + (e.Delta > 0 ? "WHEEL_UP" : "WHEEL_DOWN") + "\"");
    }
    // Left on the controls, the mouse would keep them up for good.
    protected override void OnMouseLeave(EventArgs e) {
        base.OnMouseLeave(e);
        if (Over != this) return;
        Over = null; send = false; mouse = new Point(-1, -1);
        player.Mouse(new Point(size.Width / 2, size.Height / 3));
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
        Native.DwmRegisterThumbnail(Handle, source, out bar);   // the later one is on top
        Fit(false);
    }
    // As large as fits with its shape kept. Checked again on a timer because
    // the video and the player's window can change size under it.
    public void Fit(bool controls) {
        Native.RECT c;
        if (thumb == IntPtr.Zero || !Native.GetClientRect(source, out c) || c.R < 1 || c.B < 1) return;
        var now = new Size(c.R, c.B);
        var p = player.Part(now.Width, now.Height);
        if (now == size && p == part && controls == up) return;
        size = now; part = p; up = controls;
        double k = Math.Min((double)at.Width / p.Width, (double)at.Height / p.Height);
        int w = (int)Math.Round(p.Width * k), h = (int)Math.Round(p.Height * k);
        shown = new Rectangle((at.Width - w) / 2, (at.Height - h) / 2, w, h);

        // The controls. Below the video, they go to the bottom edge. Over it, they
        // are in the picture here too, and must not be there twice: laid exactly
        // on themselves if the video is as wide as the window, and otherwise, as
        // they are wider than the video, cut out of it.
        int line = (int)Math.Round(size.Height * (1 - Player.Bar)), over = Math.Max(0, p.Bottom - line);
        bool wide = p.Width >= size.Width - 2;
        double scale = over > 0 && wide ? k : (double)at.Width / size.Width;
        int high = (int)Math.Round((size.Height - line) * scale), across = (int)Math.Round(size.Width * scale);
        int top = over == 0 ? at.Height - high : wide ? shown.Bottom - (int)Math.Round(over * k) : shown.Bottom - high;
        barAt = new Rectangle((at.Width - across) / 2, Math.Min(top, at.Height - high), across, high);
        var from = p;
        var to = shown;
        if (up && over > 0 && !wide) { from.Height -= over; to.Height -= (int)Math.Round(over * k); }
        Lay(thumb, from, to, true);
        Lay(bar, Rectangle.FromLTRB(0, line, size.Width, size.Height), barAt, up);
    }
    static void Lay(IntPtr id, Rectangle from, Rectangle to, bool visible) {
        var p = new Native.PROPS();
        p.flags = 1 | 2 | 4 | 8 | 16;
        p.dst = new Native.RECT { L = to.Left, T = to.Top, R = to.Right, B = to.Bottom };
        p.src = new Native.RECT { L = from.Left, T = from.Top, R = from.Right, B = from.Bottom };
        p.opacity = 255; p.visible = visible; p.clientOnly = true;
        Native.DwmUpdateThumbnailProperties(id, ref p);
    }
    protected override void OnFormClosed(FormClosedEventArgs e) {
        if (thumb != IntPtr.Zero) Native.DwmUnregisterThumbnail(thumb);
        if (bar != IntPtr.Zero) Native.DwmUnregisterThumbnail(bar);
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
        bool small = a.Length > 2 && a[2] == "small";
        IntPtr src = IntPtr.Zero;
        var t = Stopwatch.StartNew();
        while (src == IntPtr.Zero) {
            src = Native.FindWindowW(null, a[0]);
            if (src != IntPtr.Zero) break;
            if (t.ElapsedMilliseconds > 15000) return 1;
            Thread.Sleep(30);
        }
        // Where the player ends up, not where its window is first created.
        Thread.Sleep(250);
        if (!small) Front(src);
        IntPtr home = Native.MonitorFromWindow(src, 2);
        var player = new Player(a[1]);
        var panes = new List<Pane>();
        Native.EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, delegate(IntPtr m, IntPtr dc, ref Native.RECT r, IntPtr p) {
            if (m != home && !(small && panes.Count > 0)) {
                var at = new Rectangle(r.L, r.T, r.R - r.L, r.B - r.T);
                if (small) {
                    var g = Regex.Match(a.Length > 3 ? a[3] : "320x200+40+40", "([0-9]+)x([0-9]+)\\+([0-9]+)\\+([0-9]+)").Groups;
                    at = new Rectangle(r.L + int.Parse(g[3].Value), r.T + int.Parse(g[4].Value), int.Parse(g[1].Value), int.Parse(g[2].Value));
                }
                panes.Add(new Pane(src, at, a[0] + " mirror", player));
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
        // The player takes its controls away half a second after the mouse stops,
        // over a fifth of one - unless the mouse rests on them.
        Point was;
        Native.GetCursorPos(out was);
        var timer = new System.Windows.Forms.Timer { Interval = 30 };
        timer.Tick += delegate {
            if (!Native.IsWindow(src)) { Application.Exit(); return; }
            Point at;
            Native.GetCursorPos(out at);
            bool onPlayer = Native.GetAncestor(Native.WindowFromPoint(at), 2) == src, onBar = false;
            if (onPlayer) {
                if (at != was) Pane.Moved.Restart();
                Native.RECT c;
                Point p = at;
                Native.GetClientRect(src, out c);
                Native.ScreenToClient(src, ref p);
                onBar = p.Y >= c.B * (1 - Player.Bar);
            } else if (Pane.Over != null) onBar = Pane.Over.OnBar;
            was = at;
            bool controls = Pane.Moved.IsRunning && (Pane.Held || onBar || Pane.Moved.ElapsedMilliseconds < 720);
            if (Pane.Over != null) Pane.Over.Tell();
            foreach (var p in panes) p.Fit(controls);
        };
        timer.Start();
        Application.Run();
        GC.KeepAlive(came);
        return 0;
    }
}
