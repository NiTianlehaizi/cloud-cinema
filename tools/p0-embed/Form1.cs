using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.WinForms;

namespace P0Embed
{
    /// <summary>
    /// P0-A 验证：WebView2 以透明背景覆盖在"已嵌入 PotPlayer 的原生视频区"之上，
    /// 检查下层视频像素能否透出（播放页控制条要浮在画面上，依赖这一点）。
    ///
    /// 判定方法：
    ///   · 截图中央出现彩条视频 → 透明覆盖成功（走全屏浮层方案）
    ///   · 截图中央是 Form 背景色（洋红）→ 透明未透到兄弟窗口（必须退回分区布局）
    /// </summary>
    public class Form1 : Form
    {
        [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetParent(IntPtr c, IntPtr p);
        [DllImport("user32.dll", SetLastError = true)] static extern IntPtr GetParent(IntPtr h);
        [DllImport("user32.dll", SetLastError = true)] static extern int GetWindowLong(IntPtr h, int i);
        [DllImport("user32.dll", SetLastError = true)] static extern int SetWindowLong(IntPtr h, int i, int v);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
        [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
        [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool r);
        [DllImport("user32.dll")] static extern bool EnumWindows(EnumWindowsProc cb, IntPtr l);
        [DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
        [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
        delegate bool EnumWindowsProc(IntPtr h, IntPtr l);
        [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }

        const int GWL_STYLE = -16;
        const int WS_CHILD = 0x40000000, WS_VISIBLE = 0x10000000;
        const int WS_POPUP = unchecked((int)0x80000000);
        const int WS_CAPTION = 0x00C00000, WS_THICKFRAME = 0x00040000;
        const int WS_SYSMENU = 0x00080000, WS_MINIMIZEBOX = 0x00020000, WS_MAXIMIZEBOX = 0x00010000;
        const uint SWP_FRAMECHANGED = 0x0020, SWP_NOACTIVATE = 0x0010, SWP_SHOWWINDOW = 0x0040;

        const string PotExe = @"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe";
        static string ResolveDemoMp4()
        {
            var fromEnv = Environment.GetEnvironmentVariable("CLOUD_CINEMA_DEMO_MP4");
            if (!string.IsNullOrWhiteSpace(fromEnv) && File.Exists(fromEnv))
                return fromEnv;

            var dir = new DirectoryInfo(AppDomain.CurrentDomain.BaseDirectory);
            while (dir != null)
            {
                var candidate = Path.Combine(dir.FullName, "deploy", "cloud-bridge-data", "demo-media", "Demo.S01E01.2160p.REMUX.DV.Atmos.mp4");
                if (File.Exists(candidate))
                    return candidate;
                dir = dir.Parent;
            }
            return Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Demo.S01E01.2160p.REMUX.DV.Atmos.mp4");
        }

        readonly Panel videoHost;
        readonly Label status;
        readonly WebView2 web;
        readonly StringBuilder log = new StringBuilder();
        readonly string outDir;
        IntPtr potHwnd = IntPtr.Zero;

        public Form1()
        {
            Text = "P0-A: WebView2 透明覆盖原生视频";
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(1000, 660);
            BackColor = Color.Magenta;   // 哨兵色：若画面里出现洋红，说明没透到下层视频

            videoHost = new Panel { Bounds = new Rectangle(0, 0, 1000, 600), BackColor = Color.Black };
            status = new Label
            {
                Bounds = new Rectangle(8, 604, 985, 52),
                ForeColor = Color.Gainsboro,
                BackColor = Color.FromArgb(20, 20, 24),
                Font = new Font("Consolas", 8f)
            };
            web = new WebView2 { Bounds = new Rectangle(0, 0, 1000, 600), DefaultBackgroundColor = Color.Transparent };

            // 顺序重要：先视频区，再 WebView2，后者在上层
            Controls.Add(videoHost);
            Controls.Add(web);
            Controls.Add(status);

            outDir = AppDomain.CurrentDomain.BaseDirectory;
            Shown += async (s, e) => await RunAsync();
        }

        void L(string m) { log.AppendLine(m); status.Text = log.ToString(); status.Refresh(); }

        async Task RunAsync()
        {
            try
            {
                L("[1] 启动并嵌入 PotPlayer");
                var demoMp4 = ResolveDemoMp4();
                if (!File.Exists(demoMp4)) { L("    ✗ 未找到演示视频: " + demoMp4); await Finish(); return; }
                Process.Start(PotExe, $"\"{demoMp4}\" /current");
                potHwnd = await Task.Run(() => WaitForWindow(15000));
                if (potHwnd == IntPtr.Zero) { L("    ✗ 未找到窗口"); await Finish(); return; }

                RECT r0; GetWindowRect(potHwnd, out r0);
                L("    初始尺寸 = " + (r0.R - r0.L) + "x" + (r0.B - r0.T) + "（屏幕 2560x1440，疑似全屏）");

                // 先让它退出全屏：全屏窗口 SetParent 后会守护自己的尺寸，塞不进视频区
                PostMessage(potHwnd, 0x0100, (IntPtr)0x1B, IntPtr.Zero);  // WM_KEYDOWN VK_ESCAPE
                PostMessage(potHwnd, 0x0101, (IntPtr)0x1B, IntPtr.Zero);  // WM_KEYUP
                await Task.Delay(900);
                RECT r1; GetWindowRect(potHwnd, out r1);
                L("    ESC 之后尺寸 = " + (r1.R - r1.L) + "x" + (r1.B - r1.T));

                IntPtr oldP = SetParent(potHwnd, videoHost.Handle);
                int style = GetWindowLong(potHwnd, GWL_STYLE);
                SetWindowLong(potHwnd, GWL_STYLE,
                    (style & ~(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_CHILD | WS_VISIBLE);
                SetWindowPos(potHwnd, IntPtr.Zero, 0, 0, videoHost.Width, videoHost.Height,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                MoveWindow(potHwnd, 0, 0, videoHost.Width, videoHost.Height, true);
                ShowWindow(potHwnd, 5);
                await Task.Delay(600);
                RECT r2; GetWindowRect(potHwnd, out r2);
                L("    嵌入后尺寸 = " + (r2.R - r2.L) + "x" + (r2.B - r2.T) + "  期望 " + videoHost.Width + "x" + videoHost.Height);
                L("    SetParent 旧父=0x" + oldP.ToString("X") + "  新父=0x" + GetParent(potHwnd).ToString("X"));

                L("[2] 初始化 WebView2（透明背景）");
                await web.EnsureCoreWebView2Async();
                web.CoreWebView2.Settings.AreDefaultContextMenusEnabled = false;

                L("[3] 加载覆盖层 HTML");
                web.BringToFront();   // WebView2 必须压在已嵌入的原生窗口之上
                const string html = @"<!doctype html><html><head><meta charset='utf-8'>
<style>
 html,body{margin:0;height:100%;background:transparent;}
 .bar{position:fixed;left:0;right:0;bottom:0;height:86px;background:rgba(10,10,12,.82);
      color:#fff;font:14px/86px system-ui,sans-serif;display:flex;align-items:center;gap:16px;padding:0 24px;
      border-top:1px solid rgba(255,255,255,.15);}
 .dot{width:34px;height:34px;border-radius:50%;background:#5bc2ff;color:#001;text-align:center;line-height:34px;font-weight:700;}
 .tag{position:fixed;left:24px;top:22px;color:#5bc2ff;font:600 13px monospace;
      background:rgba(0,0,0,.6);padding:6px 12px;border-radius:8px;}
</style></head><body>
 <div class='tag'>WebView2 覆盖层（应当浮在视频之上）</div>
 <div class='bar'><div class='dot'>▶</div><span>控制条由网页绘制 · 中间区域应为透出的视频画面</span></div>
</body></html>";
                web.NavigateToString(html);

                L("[4] 等待渲染与首帧");
                await Task.Delay(4000);

                L("[5] 截图");
                CaptureForm(Path.Combine(outDir, "p0a-shot.png"));
                L("    已保存 p0a-shot.png");

                L("");
                L("=== 判读方法 ===");
                L("中央是彩条视频 + 底部控制条可见 → 透明覆盖可行");
                L("中央是洋红(Form 背景色)          → 透明没透到兄弟窗口，改用分区布局");

                await Finish();
            }
            catch (Exception ex)
            {
                L("异常: " + ex.Message);
                await Finish();
            }
        }

        IntPtr WaitForWindow(int timeoutMs)
        {
            var sw = Stopwatch.StartNew();
            while (sw.ElapsedMilliseconds < timeoutMs)
            {
                IntPtr found = IntPtr.Zero;
                EnumWindows((h, l) =>
                {
                    var sb = new StringBuilder(256);
                    GetClassName(h, sb, 256);
                    var cls = sb.ToString();
                    if (cls == "PotPlayer64" || cls == "PotPlayer")
                    {
                        if (IsWindowVisible(h))
                        {
                            RECT r; GetWindowRect(h, out r);
                            if (r.R - r.L > 200 && r.B - r.T > 150) { found = h; return false; }
                        }
                    }
                    return true;
                }, IntPtr.Zero);
                if (found != IntPtr.Zero) return found;
                Thread.Sleep(250);
            }
            return IntPtr.Zero;
        }

        void CaptureForm(string path)
        {
            try
            {
                var b = Bounds;
                using (var bmp = new Bitmap(b.Width, b.Height))
                using (var g = Graphics.FromImage(bmp))
                {
                    g.CopyFromScreen(b.Left, b.Top, 0, 0, b.Size);
                    bmp.Save(path, ImageFormat.Png);
                }
            }
            catch (Exception ex) { L("    截图失败: " + ex.Message); }
        }

        async Task Finish()
        {
            try { File.WriteAllText(Path.Combine(outDir, "p0a-result.txt"), log.ToString(), Encoding.UTF8); } catch { }
            await Task.Delay(500);
            Application.Exit();
        }
    }
}