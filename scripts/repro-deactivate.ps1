param([string]$ShotPath = "E:\WorkSpace\zai\edge-todo\scripts\out\repro.png",
      [string]$Shot2Path = "E:\WorkSpace\zai\edge-todo\scripts\out\repro2.png")
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Clicker {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, int d, UIntPtr e);
    public static void ClickAt(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(150);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(70);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
}
"@
[Clicker]::SetProcessDPIAware() | Out-Null
function Shot([string]$path) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $bmp = New-Object System.Drawing.Bitmap(1200, 120)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen(400, 0, 0, 0, (New-Object System.Drawing.Size(1200, 120)))
    $bmp.Save($path)
    $g.Dispose(); $bmp.Dispose()
}
# 1) 点它自己（顶条 → 激活+展开面板）
[Clicker]::ClickAt(715, 20)
Start-Sleep -Milliseconds 500
Shot $ShotPath
Write-Output "shot1 saved"
# 2) 点外面 → 边芽失活；2.6s 后自动收起成顶条（此时已失活）
[Clicker]::ClickAt(200, 600)
Start-Sleep -Milliseconds 2600
Shot $Shot2Path
Write-Output "shot2 saved"
