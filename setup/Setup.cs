// Installs the Windows half of the extension for the current user, without
// administrator rights. What it does not carry - Node, mpv and yt-dlp - it
// fetches from where their own projects publish them, and checks.
//
//   setup.exe [/S] [/dir <folder>] [/noregister]      /uninstall [/S]
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("mpv-bridge setup")]
[assembly: AssemblyProduct("mpv-bridge")]
[assembly: AssemblyVersion("2.2.1.0")]

static class Setup {
    const string Name = "mpv-bridge", Host = "ai.nemut.mpv_bridge", Version = "2.2.1";
    static readonly string[] Browsers = { @"Google\Chrome", @"Microsoft\Edge", @"BraveSoftware\Brave-Browser", @"Vivaldi", @"Chromium" };
    const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\" + Name;
    static string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", Name);
    static bool silent, register = true;
    static Action<string, int> tell = delegate { };

    class Item { public string Label, Url, Sha, To; }

    static List<Item> Downloads() {
        bool arm = (Environment.GetEnvironmentVariable("PROCESSOR_ARCHITEW6432") ?? Environment.GetEnvironmentVariable("PROCESSOR_ARCHITECTURE") ?? "").ToUpperInvariant() == "ARM64";
        string from = Environment.GetEnvironmentVariable("MPVB_SETUP_FROM");   // a folder standing in for the network, for tests
        var list = new List<Item>();
        foreach (var line in Text("downloads.txt").Split('\n')) {
            var p = line.Trim().Split('|');
            if (p.Length != 5 || p[0] != (arm ? "arm64" : "x64")) continue;
            var it = new Item { Label = p[1], Url = p[2], Sha = p[3], To = p[4] };
            if (from != null) { it.Url = new Uri(Path.Combine(from, Path.GetFileName(new Uri(p[2]).LocalPath))).AbsoluteUri; it.Sha = "none"; }
            list.Add(it);
        }
        return list;
    }

    static Stream Resource(string n) { return Assembly.GetExecutingAssembly().GetManifestResourceStream(n); }
    static string Text(string n) { using (var r = new StreamReader(Resource(n))) return r.ReadToEnd(); }

    static byte[] Get(Item it, int from, int to) {
        var req = WebRequest.Create(it.Url);
        if (req is HttpWebRequest) ((HttpWebRequest)req).UserAgent = "mpv-bridge-setup";
        using (var res = req.GetResponse())
        using (var s = res.GetResponseStream())
        using (var m = new MemoryStream()) {
            var buf = new byte[1 << 16]; int n;
            while ((n = s.Read(buf, 0, buf.Length)) > 0) {
                m.Write(buf, 0, n);
                if (res.ContentLength > 0) tell("Downloading " + it.Label, from + (int)((to - from) * m.Length / res.ContentLength));
            }
            return m.ToArray();
        }
    }

    // "sums:<url>" is a published list of checksums, for what is always taken new.
    static void Check(Item it, byte[] data) {
        if (it.Sha == "none") return;
        string want = it.Sha;
        if (want.StartsWith("sums:")) {
            string name = it.Url.Substring(it.Url.LastIndexOf('/') + 1);
            string sums = Encoding.ASCII.GetString(Get(new Item { Label = it.Label, Url = want.Substring(5) }, 0, 0));
            want = sums.Split('\n').Select(l => l.Trim().Split(new[] { ' ', '*' }, StringSplitOptions.RemoveEmptyEntries)).Where(p => p.Length == 2 && p[1] == name).Select(p => p[0]).FirstOrDefault();
        }
        string got;
        using (var h = SHA256.Create()) got = BitConverter.ToString(h.ComputeHash(data)).Replace("-", "").ToLowerInvariant();
        if (want == null || got != want.ToLowerInvariant()) throw new Exception(it.Label + " did not match its published checksum, so it was not installed.");
    }

    static void StopRunning() {
        foreach (var p in Process.GetProcesses()) {
            try { if (p.MainModule.FileName.StartsWith(dir + "\\", StringComparison.OrdinalIgnoreCase) && p.Id != Process.GetCurrentProcess().Id) { p.Kill(); p.WaitForExit(3000); } } catch { }
        }
    }

    static void Unzip(Stream zip, string to) {
        string root = Path.GetFullPath(to) + "\\";
        using (var z = new ZipArchive(zip)) foreach (var e in z.Entries) {
            if (e.FullName.EndsWith("/") || e.FullName.EndsWith("\\")) continue;
            string f = Path.GetFullPath(Path.Combine(to, e.FullName));
            if (!f.StartsWith(root, StringComparison.OrdinalIgnoreCase)) throw new Exception("Bad archive");
            Directory.CreateDirectory(Path.GetDirectoryName(f));
            using (var i = e.Open()) using (var o = File.Create(f)) i.CopyTo(o);
        }
    }

    static void Install() {
        ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
        StopRunning();
        Directory.CreateDirectory(dir);
        var items = Downloads();
        int step = 90 / Math.Max(1, items.Count), at = 0;
        foreach (var it in items) {
            string to = Path.Combine(dir, it.To);
            // The label says which version, so an update only fetches what changed.
            string mark = Path.Combine(dir, "bin", it.Label.Split(' ')[0] + ".version");
            bool pinned = !it.Sha.StartsWith("sums:");
            if (!(pinned && File.Exists(mark) && File.ReadAllText(mark) == it.Label)) {
                tell("Downloading " + it.Label, at);
                var data = Get(it, at, at + step);
                Check(it, data);
                if (it.Url.EndsWith(".zip")) {
                    if (Directory.Exists(to)) Directory.Delete(to, true);
                    Unzip(new MemoryStream(data), to);
                } else { Directory.CreateDirectory(Path.GetDirectoryName(to)); File.WriteAllBytes(to, data); }
                File.WriteAllText(mark, it.Label);
            }
            at += step;
        }
        tell("Installing", 92);
        if (Directory.Exists(Path.Combine(dir, "host"))) Directory.Delete(Path.Combine(dir, "host"), true);
        Unzip(Resource("payload.zip"), dir);
        var ids = File.ReadAllText(Path.Combine(dir, "host", "extension_id.txt")).Split(new[] { '\r', '\n', ' ' }, StringSplitOptions.RemoveEmptyEntries);
        string man = Path.Combine(dir, "host", Host + ".json");
        File.WriteAllText(man, "{\n  \"name\": \"" + Host + "\",\n  \"description\": \"" + Name + "\",\n  \"path\": \"" + Path.Combine(dir, "host", "mpv_bridge.bat").Replace("\\", "\\\\") +
            "\",\n  \"type\": \"stdio\",\n  \"allowed_origins\": [" + string.Join(", ", ids.Select(i => "\"chrome-extension://" + i + "/\"")) + "]\n}\n", new UTF8Encoding(false));
        string self = Path.Combine(dir, "uninstall.exe");
        if (!string.Equals(self, Application.ExecutablePath, StringComparison.OrdinalIgnoreCase)) File.Copy(Application.ExecutablePath, self, true);
        if (register) {
            foreach (var b in Browsers) using (var k = Registry.CurrentUser.CreateSubKey(@"Software\" + b + @"\NativeMessagingHosts\" + Host)) k.SetValue("", man);
            using (var k = Registry.CurrentUser.CreateSubKey(UninstallKey)) {
                k.SetValue("DisplayName", Name); k.SetValue("DisplayVersion", Version); k.SetValue("Publisher", "nemut.ai");
                k.SetValue("InstallLocation", dir); k.SetValue("DisplayIcon", self);
                k.SetValue("UninstallString", "\"" + self + "\" /uninstall"); k.SetValue("QuietUninstallString", "\"" + self + "\" /uninstall /S");
                k.SetValue("NoModify", 1); k.SetValue("NoRepair", 1);
            }
        }
        tell("Installed. Go back to the browser.", 100);
    }

    static void Uninstall() {
        dir = Path.GetDirectoryName(Application.ExecutablePath);
        if (!File.Exists(Path.Combine(dir, "host", "server.js"))) throw new Exception("Nothing installed here.");
        StopRunning();
        foreach (var b in Browsers) {
            string key = @"Software\" + b + @"\NativeMessagingHosts\" + Host;
            using (var k = Registry.CurrentUser.OpenSubKey(key)) if (k == null || !((k.GetValue("") as string) ?? "").StartsWith(dir + "\\", StringComparison.OrdinalIgnoreCase)) continue;
            Registry.CurrentUser.DeleteSubKeyTree(key, false);
        }
        Registry.CurrentUser.DeleteSubKeyTree(UninstallKey, false);
        foreach (var d in new[] { "host", "scripts", "bin" }) if (Directory.Exists(Path.Combine(dir, d))) Directory.Delete(Path.Combine(dir, d), true);
        File.Delete(Path.Combine(dir, "LICENSE"));
        // This file is still running, so it goes a moment after it has finished.
        Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 3 127.0.0.1 >nul & del /q \"" + Application.ExecutablePath + "\" & rmdir \"" + dir + "\"") { CreateNoWindow = true, UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
        tell("Removed.", 100);
    }

    [STAThread]
    static int Main(string[] a) {
        silent = a.Contains("/S"); register = !a.Contains("/noregister");
        int i = Array.IndexOf(a, "/dir"); if (i >= 0 && i + 1 < a.Length) dir = Path.GetFullPath(a[i + 1]);
        bool remove = a.Contains("/uninstall");
        Action work = remove ? (Action)Uninstall : Install;
        if (silent) { try { work(); return 0; } catch (Exception e) { try { File.WriteAllText(Path.Combine(Path.GetTempPath(), "mpv-bridge-setup.log"), e.ToString()); } catch { } return 1; } }
        Application.EnableVisualStyles();
        var f = new Form { Text = Name, ClientSize = new Size(420, 130), FormBorderStyle = FormBorderStyle.FixedDialog, MaximizeBox = false, MinimizeBox = false, StartPosition = FormStartPosition.CenterScreen, Font = new Font("Segoe UI", 10), AutoScaleMode = AutoScaleMode.Dpi };
        var l = new Label { Left = 20, Top = 18, Width = 380, Height = 42, Text = remove ? "Removing" : "Starting" };
        var b1 = new ProgressBar { Left = 20, Top = 60, Width = 380, Height = 14 };
        var c = new Button { Left = 310, Top = 88, Width = 90, Height = 30, Text = "Close", Enabled = false };
        c.Click += delegate { f.Close(); };
        f.Controls.AddRange(new Control[] { l, b1, c });
        int code = 0;
        tell = (t, n) => { try { f.BeginInvoke((Action)(() => { l.Text = t; b1.Value = Math.Max(0, Math.Min(100, n)); })); } catch { } };
        f.Shown += delegate {
            new Thread(() => {
                try { work(); } catch (Exception e) { code = 1; tell(e.Message, 0); }
                try { f.BeginInvoke((Action)(() => { c.Enabled = true; c.Focus(); })); } catch { }
            }) { IsBackground = true }.Start();
        };
        Application.Run(f);
        return code;
    }
}
