# Drives the real window on the desktop: caption buttons, title bar drag and
# double click, edge resize, close. Captures go to $Out.
#   window-windows.ps1 path\to\fatshame.exe OUT
param([string]$App, [string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W {
    [StructLayout(LayoutKind.Sequential)] public struct R { public int L, T, Rt, B; }
    [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
}
"@
[W]::SetProcessDPIAware() | Out-Null

function Shot($name) {
    $w = [W]::GetSystemMetrics(0); $h = [W]::GetSystemMetrics(1)
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
    $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}
function Fail($why) { Write-Host "FAIL: $why"; Shot 'failed'; exit 1 }
function Client {
    $r = New-Object W+R; [W]::GetClientRect($script:hwnd, [ref]$r) | Out-Null
    $p = New-Object W+P; [W]::ClientToScreen($script:hwnd, [ref]$p) | Out-Null
    [pscustomobject]@{ X = $p.X; Y = $p.Y; W = $r.Rt; H = $r.B }
}
# Caption buttons of the base theme, from the client's right edge: close,
# maximize, minimize, 46 px each over the bar's 44 px.
function Button($which) {
    $c = Client
    $x = switch ($which) { 'close' { $c.W - 23 } 'maximize' { $c.W - 69 } 'minimize' { $c.W - 115 } }
    @(($c.X + $x), ($c.Y + 22))
}
# A free place on the title bar: left of the gear, which the tabs leave clear.
function Bar { $c = Client; @(($c.X + $c.W - 138 - 58), ($c.Y + 22)) }
function PointAt([int]$x, [int]$y) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 150 }
function Down { [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero) }
function Up { [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
function Click($at) { PointAt $at[0] $at[1]; Down; Start-Sleep -Milliseconds 60; Up; Start-Sleep -Milliseconds 1500 }
function DoubleClick($x, $y) { PointAt $x $y; Down; Up; Start-Sleep -Milliseconds 80; Down; Up; Start-Sleep -Milliseconds 1500 }
function Drag([int]$x, [int]$y, [int]$dx, [int]$dy) {
    PointAt $x $y; Down; Start-Sleep -Milliseconds 300
    foreach ($i in 1..10) { PointAt ($x + $dx * $i / 10) ($y + $dy * $i / 10) }
    Start-Sleep -Milliseconds 300; Up; Start-Sleep -Milliseconds 1500
}

$proc = Start-Process -FilePath $App -ArgumentList '--demo', '300000', '--lang', 'en' -PassThru
$script:hwnd = [IntPtr]::Zero
foreach ($i in 1..100) {
    $proc.Refresh()
    if ($proc.MainWindowHandle -ne [IntPtr]::Zero) { $script:hwnd = $proc.MainWindowHandle; break }
    Start-Sleep -Milliseconds 100
}
if ($script:hwnd -eq [IntPtr]::Zero) { Fail 'no window' }
# A known place and size that fits the runner's screen (1024x768 by
# default, where the app opens maximized): restore it first.
[W]::ShowWindow($script:hwnd, 9) | Out-Null
Start-Sleep -Milliseconds 500
$sw = [W]::GetSystemMetrics(16); $sh = [W]::GetSystemMetrics(17)
[W]::SetWindowPos($script:hwnd, [IntPtr]::Zero, 40, 40, [Math]::Min(1000, $sw - 120), [Math]::Min(680, $sh - 140), 0x0004) | Out-Null
Start-Sleep -Milliseconds 500
if ([W]::IsZoomed($script:hwnd)) { Fail 'the window stayed maximized after a restore' }
[W]::SetForegroundWindow($script:hwnd) | Out-Null
Start-Sleep -Seconds 3
$c = Client
Write-Host "screen $([W]::GetSystemMetrics(0))x$([W]::GetSystemMetrics(1)), client $($c.W)x$($c.H) at $($c.X),$($c.Y)"
Shot 'start'

$b = Button 'maximize'; PointAt $b[0] $b[1]; Start-Sleep -Seconds 1; Shot 'hover-maximize'
$b = Button 'close'; PointAt $b[0] $b[1]; Start-Sleep -Seconds 1; Shot 'hover-close'

Click (Button 'maximize')
if (-not [W]::IsZoomed($script:hwnd)) { Fail 'the maximize button did not maximize' }
$c = Client; Write-Host "maximized: $($c.W)x$($c.H) at $($c.X),$($c.Y)"
Shot 'maximized'
Click (Button 'maximize')
if ([W]::IsZoomed($script:hwnd)) { Fail 'the restore button did not restore' }
Write-Host 'restored'

$c = Client
$g = Bar
Drag $g[0] $g[1] 120 80
$d = Client
if (($d.X - $c.X) -lt 100 -or ($d.Y - $c.Y) -lt 60) { Fail "the title bar drag moved the window from $($c.X),$($c.Y) to $($d.X),$($d.Y)" }
Write-Host "dragged: $($c.X),$($c.Y) -> $($d.X),$($d.Y)"

$g = Bar
DoubleClick $g[0] $g[1]
if (-not [W]::IsZoomed($script:hwnd)) { Fail 'a double click on the title bar did not maximize' }
Write-Host 'double click maximized'
$g = Bar
DoubleClick $g[0] $g[1]
if ([W]::IsZoomed($script:hwnd)) { Fail 'a second double click did not restore' }

# Back where it started, so the corner is on screen after the drag.
[W]::SetWindowPos($script:hwnd, [IntPtr]::Zero, 40, 40, 0, 0, 0x0005) | Out-Null
Start-Sleep -Milliseconds 500
# The bottom right corner: inside the client area, or in the invisible
# frame past it where Windows 11 draws the shadow.
$c = Client
$o = New-Object W+R; [W]::GetWindowRect($script:hwnd, [ref]$o) | Out-Null
$inset = if ($o.Rt -gt $c.X + $c.W + 2) { 3 } else { -2 }
Write-Host "frame right edge $($o.Rt - $c.X - $c.W) px past the client, corner grabbed at $inset"
Drag ($c.X + $c.W + $inset) ($c.Y + $c.H + $inset) -150 -60
$d = Client
if (($c.W - $d.W) -lt 100 -or ($c.H - $d.H) -lt 40) { Fail "the corner drag resized $($c.W)x$($c.H) to $($d.W)x$($d.H)" }
Write-Host "resized: $($c.W)x$($c.H) -> $($d.W)x$($d.H)"
Shot 'resized'

Click (Button 'minimize')
if (-not [W]::IsIconic($script:hwnd)) { Fail 'the minimize button did not minimize' }
Write-Host 'minimized'
[W]::ShowWindow($script:hwnd, 9) | Out-Null
[W]::SetForegroundWindow($script:hwnd) | Out-Null
Start-Sleep -Milliseconds 1500

Click (Button 'close')
if (-not $proc.WaitForExit(5000)) { Fail 'the close button left the app running' }
Write-Host 'closed'
