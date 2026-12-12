param([int]$TargetPid = 0)
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class ZProbe {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int idx);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    public static int N = 0;
    public static void Run(uint pid) {
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            var sb = new StringBuilder(64);
            GetWindowTextW(h, sb, 64);
            if (sb.Length == 0) return true;
            long ex = GetWindowLongW(h, -20);
            bool topmost = (ex & 0x8) != 0;
            uint p; GetWindowThreadProcessId(h, out p);
            N++;
            if (N <= 14 || p == pid)
                Console.WriteLine("#{0} hwnd={1} pid={2} topmost={3} title='{4}'", N, h.ToInt64(), p, topmost, sb.ToString());
            return true;
        }, IntPtr.Zero);
    }
}
"@
[ZProbe]::SetProcessDPIAware() | Out-Null
Write-Output "=== z-order (top first, visible+titled windows) ==="
[ZProbe]::Run([uint32]$TargetPid)
