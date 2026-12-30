# Test a packaged candidate on a disposable Windows desktop. UI Automation
# locates the button only. Invoking it would bypass Windows hit testing.
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('window','pinned')][string]$Mode = 'window'
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class MikaInput {
    private delegate bool Visit(IntPtr w, IntPtr arg);
    [DllImport("user32")] private static extern bool EnumWindows(Visit cb, IntPtr arg);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32")] private static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr w, StringBuilder text, int max);
    public static IntPtr ForProcess(uint expected) {
        IntPtr result = IntPtr.Zero;
        EnumWindows(delegate(IntPtr w, IntPtr arg) {
            uint owner;
            GetWindowThreadProcessId(w, out owner);
            if (owner != expected || !IsWindowVisible(w)) return true;
            Rect r;
            if (!GetWindowRect(w, out r) || r.Right-r.Left<350 || r.Bottom-r.Top<250) return true;
            StringBuilder name = new StringBuilder(64);
            GetWindowText(w, name, name.Capacity);
            string title = name.ToString();
            if (title != "Mika" && title != "Мика" && title != "Mika Dev") return true;
            result = w;
            return false;
        }, IntPtr.Zero);
        return result;
    }
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32")] public static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flag);
    [DllImport("user32")] public static extern int GetWindowLong(IntPtr hwnd, int index);
    [DllImport("user32")] public static extern bool GetCursorPos(out Point point);
    [DllImport("user32")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32")] public static extern bool ScreenToClient(IntPtr hwnd, ref Point point);
    [DllImport("user32")] public static extern bool PostMessage(IntPtr hwnd, int msg, int key, int pos);
    [DllImport("user32", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);
    [DllImport("user32")] public static extern void mouse_event(int flags, int x, int y, int data, UIntPtr extra);
}
'@
function Find-MikaButton([string[]]$Labels) {
    $scope = [System.Windows.Automation.TreeScope]::Descendants
    $elem = [System.Windows.Automation.AutomationElement]
    $button = [System.Windows.Automation.PropertyCondition]::new(
        $elem::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
    $until = [DateTime]::UtcNow.AddSeconds(40)
    $last = $null
    do {
        Start-Sleep -Milliseconds 300
        $app.Refresh()
        if ($app.HasExited) { throw "Mika exited with $($app.ExitCode)" }
        # WebView startup also creates small helper windows.
        $hwnd = [MikaInput]::ForProcess($app.Id)
        if ($hwnd -eq [IntPtr]::Zero) { continue }
        $root = $elem::FromHandle($hwnd)
        if ($root.Current.ProcessId -ne $app.Id) { throw 'Unexpected window owner' }
        foreach ($b in $root.FindAll($scope, $button)) {
            if ($b.Current.Name -in $Labels -and $b.Current.IsEnabled) {
                $r = $b.Current.BoundingRectangle
                if ($r.Width -gt 0 -and $r.Height -gt 0) {
                    # The island animates while the welcome panel opens.
                    $point = [MikaInput+Point]@{ X = $r.X + $r.Width/2; Y = $r.Y + $r.Height/2 }
                    if ($point.Equals($last)) { return $point }
                    $last = $point
                }
            }
        }
    } while ([DateTime]::UtcNow -lt $until)
    throw "No clickable button for $($Labels -join ' / ')"
}

function Test-MikaHit([MikaInput+Point]$Point) {
    $target = [MikaInput]::WindowFromPoint($Point)
    return ($target -ne [IntPtr]::Zero -and [MikaInput]::GetAncestor($target, 2) -eq [MikaInput]::ForProcess($app.Id))
}

function Invoke-MikaButton([string[]]$Labels) {
    $Point = Find-MikaButton $Labels
    $cursor = [MikaInput+Point]::new()
    $interactive = [MikaInput]::GetCursorPos([ref]$cursor)
    if ($interactive -and $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Real mouse input requires a disposable runner'
    }
    if ($Mode -eq 'pinned') {
        $rect = [MikaInput+Rect]::new()
        if (![MikaInput]::GetWindowRect([MikaInput]::ForProcess($app.Id), [ref]$rect)) { throw 'Missing island bounds' }
        $margin = [MikaInput+Point]@{ X = ($rect.Left + $rect.Right)/2; Y = $rect.Top + 3 }
        if ($interactive -and ![MikaInput]::SetCursorPos($margin.X, $margin.Y)) {
            throw 'Cannot move cursor outside the island'
        }
        Start-Sleep -Milliseconds 300
        if (Test-MikaHit $margin) { throw 'Transparent margin intercepts the desktop' }
    }
    if ($interactive) {
        if (![MikaInput]::SetCursorPos($Point.X, $Point.Y)) { throw 'Cannot move cursor to the button' }
    }
    Start-Sleep -Milliseconds 750
    $style = [MikaInput]::GetWindowLong([MikaInput]::ForProcess($app.Id), -20)
    if (($style -band 0x20) -or !(Test-MikaHit $Point)) {
        throw ('Windows passed the click through Mika ({0}, style 0x{1:x})' -f $Mode,$style)
    }
    if ($interactive) {
        $center = Find-MikaButton $Labels
        if (!$center.Equals($Point)) {
            $Point = $center
            if (![MikaInput]::SetCursorPos($Point.X, $Point.Y)) { throw 'Button moved' }
            Start-Sleep -Milliseconds 450
        }
        if (!(Test-MikaHit $Point)) { throw 'Window changed before the click' }
        if (![MikaInput]::GetCursorPos([ref]$cursor) -or !$cursor.Equals($Point)) { throw 'Cursor moved' }
        [MikaInput]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
        try { Start-Sleep -Milliseconds 80 } finally { [MikaInput]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
        Write-Host "$Mode mouse click through Windows input"
    } else {
        # Non-interactive desktops deny cursor reads. Verify the actual target
        # before sending the down/up messages directly to that renderer.
        $target = [MikaInput]::WindowFromPoint($Point)
        $name = [Text.StringBuilder]::new(128)
        [void][MikaInput]::GetClassName($target, $name, $name.Capacity)
        if ($name.ToString() -ne 'Chrome_RenderWidgetHostHWND' -or
            [MikaInput]::GetAncestor($target, 2) -ne [MikaInput]::ForProcess($app.Id) -or
            ![MikaInput]::ScreenToClient($target, [ref]$Point)) { throw 'Unexpected WebView target' }
        $pos = ($Point.Y -shl 16) -bor ($Point.X -band 0xffff)
        foreach ($msg in 0x200,0x201,0x202) {
            if (![MikaInput]::PostMessage($target, $msg, [int]($msg -eq 0x201), $pos)) { throw 'Mouse message failed' }
            Start-Sleep -Milliseconds 80
        }
        Write-Host "$Mode Windows hit test and mouse messages (cursor unavailable)"
    }
}

$profileDir = Join-Path ([IO.Path]::GetTempPath()) ("mika-input-" + [Guid]::NewGuid())
$env:MIKA_DEV_DATA_DIR = Join-Path $profileDir 'data'
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $profileDir 'web'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility'
$env:APPDATA = Join-Path $profileDir 'roaming'
$env:LOCALAPPDATA = Join-Path $profileDir 'local'
New-Item -ItemType Directory -Path $env:MIKA_DEV_DATA_DIR,$env:APPDATA,$env:LOCALAPPDATA | Out-Null
$config = Join-Path $env:MIKA_DEV_DATA_DIR 'config.toml'
if ($Mode -eq 'pinned') { @('[window]', 'mode = "pinned"') | Set-Content -Encoding utf8NoBOM $config }
[void][MikaInput]::SetThreadDpiAwarenessContext([IntPtr](-4))
$app = Start-Process -FilePath $Exe -WorkingDirectory (Split-Path $Exe) -WindowStyle Hidden -PassThru
try {
    Invoke-MikaButton @('Начать без ключа','Start without a key')
    for ($i=0; $i -lt 60; $i++) {
        try {
            $ready = (Test-Path $config) -and ([IO.File]::ReadAllText($config) -match '(?m)^onboarded = true\r?$')
        } catch [IO.IOException] {
            Start-Sleep -Milliseconds 100
            continue
        }
        if ($ready) {
            Write-Host "Passed $Mode onboarding"
            Start-Sleep -Milliseconds 900
            Invoke-MikaButton @('Закрыть Мику','Quit Mika')
            if (!$app.WaitForExit(20000)) { throw "The $Mode close button left Mika running" }
            if ($app.ExitCode -ne 0) { throw "Mika quit with code $($app.ExitCode)" }
            Write-Host "Passed $Mode quit by X, process exit 0"
            return
        }
        Start-Sleep -Milliseconds 100
    }
    throw 'The click did not complete onboarding'
} finally {
    for ($i=0; $i -lt 2 -and !$app.HasExited; $i++) {
        $app.Refresh()
        [void]$app.CloseMainWindow()
        [void]$app.WaitForExit(2500)
    }
    if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
}
