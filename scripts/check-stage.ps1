# Checks the RSO stage window against what the stage must be: topmost, click-through,
# non-activating, covering the primary monitor, and not in the foreground.
# Read-only Win32 queries only. Prints PASS or FAIL per check and exits 1 on any FAIL.
# Usage: powershell -NoProfile -File scripts/check-stage.ps1
$ErrorActionPreference = "Stop"

if (-not ("RsoStageProbe" -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RsoStageProbe {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }

    [StructLayout(LayoutKind.Sequential)]
    public struct MONITORINFO { public int cbSize; public RECT rcMonitor; public RECT rcWork; public uint dwFlags; }

    [DllImport("user32.dll", SetLastError = true)] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string className, string windowName);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr hWnd, int index);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromPoint(POINT point, uint flags);
    [DllImport("user32.dll")] public static extern bool GetMonitorInfo(IntPtr monitor, ref MONITORINFO info);
}
"@
}

$GWL_EXSTYLE = -20
$MONITOR_DEFAULTTOPRIMARY = 1
$exFlags = [ordered]@{
    WS_EX_TRANSPARENT = 0x00000020
    WS_EX_TOPMOST     = 0x00000008
    WS_EX_NOACTIVATE  = 0x08000000
    WS_EX_LAYERED     = 0x00080000
}

# Without this, Windows reports scaled coordinates and the rectangles would not compare.
[void][RsoStageProbe]::SetProcessDpiAwarenessContext([IntPtr]-4)

$failures = 0
function Report([bool]$ok, [string]$name, [string]$detail) {
    $verdict = if ($ok) { "PASS" } else { "FAIL" }
    Write-Output ("{0}  {1}  {2}" -f $verdict, $name, $detail)
    if (-not $ok) { $script:failures += 1 }
}

$stage = [RsoStageProbe]::FindWindow([NullString]::Value, "RSO Stage")
if ($stage -eq [IntPtr]::Zero) {
    Report $false "stage window exists" "no top-level window titled 'RSO Stage'"
    exit 1
}
Report $true "stage window exists" ("hwnd 0x{0:X}" -f $stage.ToInt64())

Report ([RsoStageProbe]::IsWindowVisible($stage)) "stage window is visible" ""

$rect = New-Object RsoStageProbe+RECT
[void][RsoStageProbe]::GetWindowRect($stage, [ref]$rect)
$origin = New-Object RsoStageProbe+POINT
$monitor = [RsoStageProbe]::MonitorFromPoint($origin, $MONITOR_DEFAULTTOPRIMARY)
$info = New-Object RsoStageProbe+MONITORINFO
$info.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf([type][RsoStageProbe+MONITORINFO])
[void][RsoStageProbe]::GetMonitorInfo($monitor, [ref]$info)
$m = $info.rcMonitor
$windowText = "({0},{1}) to ({2},{3}) = {4}x{5}" -f $rect.Left, $rect.Top, $rect.Right, $rect.Bottom, ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
$monitorText = "({0},{1}) to ({2},{3}) = {4}x{5}" -f $m.Left, $m.Top, $m.Right, $m.Bottom, ($m.Right - $m.Left), ($m.Bottom - $m.Top)
$sameRect = ($rect.Left -eq $m.Left) -and ($rect.Top -eq $m.Top) -and ($rect.Right -eq $m.Right) -and ($rect.Bottom -eq $m.Bottom)
Report $sameRect "rectangle equals primary monitor" ("window $windowText, monitor $monitorText")

$exStyle = [RsoStageProbe]::GetWindowLongPtr($stage, $GWL_EXSTYLE).ToInt64()
foreach ($flag in $exFlags.GetEnumerator()) {
    $set = ($exStyle -band $flag.Value) -eq $flag.Value
    Report $set ("{0} (0x{1:X})" -f $flag.Key, $flag.Value) ("ex-style 0x{0:X}" -f $exStyle)
}

$foreground = [RsoStageProbe]::GetForegroundWindow()
$title = New-Object System.Text.StringBuilder 256
[void][RsoStageProbe]::GetWindowText($foreground, $title, $title.Capacity)
Report ($foreground -ne $stage) "stage is not the foreground window" ("foreground is hwnd 0x{0:X} '{1}'" -f $foreground.ToInt64(), $title.ToString())

if ($failures -gt 0) { exit 1 }
