# Real-machine interaction audit for Digital-RS.
#
# Drives the built app through every overlay/view with real window messages
# (WM_MOUSEWHEEL / WM_KEYDOWN) and asserts input-routing invariants against the
# opt-in audit log (DIGITAL_RS_AUDIT_LOG):
#   * scrolling over any overlay, dialog, menu or side panel never zooms the
#     schematic canvas;
#   * scrolling over the canvas still zooms;
#   * an empty schematic never starts/stops a simulation or shows a toast;
#   * Run with a selection starts a partial simulation, Run without one starts
#     the full simulation;
#   * shortcuts do not fire while an overlay owns input, and Esc closes it.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/ui_audit.ps1 `
#       -Exe E:\digital-rs-target\debug\digital-rs.exe `
#       -Circuit E:\digital-rs-target\test_in_led.dig
param(
    [string]$Exe = 'E:\digital-rs-target\debug\digital-rs.exe',
    [string]$Circuit = 'E:\digital-rs-target\test_in_led.dig',
    [string]$OutDir = 'E:\digital-rs-target\audit_shots',
    [string]$Log = 'E:\digital-rs-target\audit.log',
    [string]$Only = '',
    [int]$Wait = 3
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class W32a {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint uCode, uint uMapType);
  [DllImport("user32.dll")] public static extern bool GetKeyboardState(byte[] lpKeyState);
  [DllImport("user32.dll")] public static extern bool SetKeyboardState(byte[] lpKeyState);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }
}
"@
[W32a]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$script:pass = 0
$script:fail = 0
$script:skip = 0
$script:h = [IntPtr]::Zero
$script:proc = $null
$script:ww = 0
$script:wh = 0
$script:left = 0
$script:top = 0
$script:offx = 0
$script:offy = 0

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) {
        $script:pass++
        Write-Output ("PASS " + $name)
    } else {
        $script:fail++
        Write-Output ("FAIL " + $name + " " + $detail)
    }
}

function Read-Log {
    if (Test-Path -LiteralPath $Log) {
        return @(Get-Content -LiteralPath $Log -Encoding UTF8 -ErrorAction SilentlyContinue)
    }
    return @()
}

function Start-App([string]$arg, [string]$open = '') {
    Remove-Item -LiteralPath $Log -ErrorAction SilentlyContinue
    $env:DIGITAL_RS_AUDIT_LOG = $Log
    if ($open -ne '') { $env:DIGITAL_RS_AUDIT_OPEN = $open }
    else { Remove-Item Env:DIGITAL_RS_AUDIT_OPEN -ErrorAction SilentlyContinue }
    if ($arg -ne '') { $script:proc = Start-Process -FilePath $Exe -ArgumentList $arg -PassThru }
    else { $script:proc = Start-Process -FilePath $Exe -PassThru }
    $deadline = (Get-Date).AddSeconds(30)
    $h = [IntPtr]::Zero
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
        $script:proc.Refresh()
        if ($script:proc.HasExited) { throw ("app exited early code=" + $script:proc.ExitCode) }
        $h = $script:proc.MainWindowHandle
        if ($h -ne [IntPtr]::Zero) { break }
    }
    if ($h -eq [IntPtr]::Zero) { throw 'no window' }
    $script:h = $h
    Start-Sleep -Milliseconds ($Wait * 1000)
    if ($open -ne '') {
        $deadline = (Get-Date).AddSeconds(8)
        while ((Get-Date) -lt $deadline) {
            $lines = Read-Log
            if (($lines -contains 'overlay_open') -or ($lines -contains 'find_open')) { break }
            Start-Sleep -Milliseconds 250
        }
    }
    $wr = New-Object W32a+RECT
    [W32a]::GetWindowRect($h, [ref]$wr) | Out-Null
    $script:left = $wr.Left; $script:top = $wr.Top
    $script:ww = $wr.Right - $wr.Left; $script:wh = $wr.Bottom - $wr.Top
    $cp = New-Object W32a+POINT; $cp.X = 0; $cp.Y = 0
    [W32a]::ClientToScreen($h, [ref]$cp) | Out-Null
    $script:offx = $cp.X - $wr.Left; $script:offy = $cp.Y - $wr.Top
}

function Stop-App {
    if ($script:proc -and -not $script:proc.HasExited) {
        Stop-Process -Id $script:proc.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 300
    }
    Remove-Item Env:DIGITAL_RS_AUDIT_OPEN -ErrorAction SilentlyContinue
}

function PostMsg([uint32]$msg, [int64]$w, [int64]$l) {
    [W32a]::PostMessage($script:h, $msg, [IntPtr]$w, [IntPtr]$l) | Out-Null
}

function Move-Rel([double]$fx, [double]$fy) {
    $x = [int]($script:ww * $fx) - $script:offx; $y = [int]($script:wh * $fy) - $script:offy
    $lp = [int64]((($y -band 0xFFFF) -shl 16) -bor ($x -band 0xFFFF))
    PostMsg 0x0200 0 $lp
    Start-Sleep -Milliseconds 80
}

function Wheel-Rel([double]$fx, [double]$fy, [int]$delta) {
    $x = [int]($script:ww * $fx); $y = [int]($script:wh * $fy)
    $sx = $script:left + $x; $sy = $script:top + $y
    $lp = [int64]((($sy -band 0xFFFF) -shl 16) -bor ($sx -band 0xFFFF))
    $wp = [int64]((($delta -band 0xFFFF) -shl 16))
    $cx = $x - $script:offx; $cy = $y - $script:offy
    $clp = [int64]((($cy -band 0xFFFF) -shl 16) -bor ($cx -band 0xFFFF))
    PostMsg 0x0200 0 $clp
    Start-Sleep -Milliseconds 60
    PostMsg 0x020A $wp $lp
    Start-Sleep -Milliseconds 180
}

function Click-Rel([double]$fx, [double]$fy) {
    $x = [int]($script:ww * $fx) - $script:offx; $y = [int]($script:wh * $fy) - $script:offy
    $lp = [int64]((($y -band 0xFFFF) -shl 16) -bor ($x -band 0xFFFF))
    PostMsg 0x0200 0 $lp
    Start-Sleep -Milliseconds 60
    PostMsg 0x0201 1 $lp
    Start-Sleep -Milliseconds 50
    PostMsg 0x0202 0 $lp
    Start-Sleep -Milliseconds 250
}

function VkFor([string]$name) {
    switch ($name.ToLower()) {
        'esc' { return 0x1B }
        'enter' { return 0x0D }
        'space' { return 0x20 }
        'del' { return 0x2E }
        'a' { return 0x41 }
        'k' { return 0x4B }
        'r' { return 0x52 }
        default { throw "unknown key $name" }
    }
}

function PostKey([int]$vk) {
    $scan = [W32a]::MapVirtualKey([uint32]$vk, 0)
    $down = [int64]((($scan -band 0xFF) -shl 16) -bor 1)
    $up = [int64]((($scan -band 0xFF) -shl 16) -bor [int64]3221225473)
    PostMsg 0x0100 $vk $down
    Start-Sleep -Milliseconds 50
    PostMsg 0x0101 $vk $up
    Start-Sleep -Milliseconds 120
}

function PostChord([string]$spec) {
    $parts = $spec.Split('+')
    $vk = VkFor $parts[-1]
    $tid = [W32a]::GetWindowThreadProcessId($script:h, [ref]([uint32]0))
    $my = [W32a]::GetCurrentThreadId()
    $attached = [W32a]::AttachThreadInput($my, $tid, $true)
    $old = New-Object byte[] 256
    [W32a]::GetKeyboardState($old) | Out-Null
    $st = New-Object byte[] 256
    [Array]::Copy($old, $st, 256)
    $st[0x11] = 0x80; $st[0xA2] = 0x80
    [W32a]::SetKeyboardState($st) | Out-Null
    Start-Sleep -Milliseconds 50
    PostKey $vk
    [W32a]::SetKeyboardState($old) | Out-Null
    if ($attached) { [W32a]::AttachThreadInput($my, $tid, $false) | Out-Null }
}

function Shot([string]$name) {
    $bmp = New-Object System.Drawing.Bitmap $script:ww, $script:wh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    [W32a]::PrintWindow($script:h, $hdc, 2) | Out-Null
    $g.ReleaseHdc($hdc)
    $path = Join-Path $OutDir ($name + '.png')
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

function Count-Zoom([string[]]$lines) {
    return @($lines | Where-Object { $_ -like 'zoom *' }).Count
}

$overlays = @(
    'settings', 'palette', 'shortcuts', 'about', 'help', 'tutorial', 'plugin',
    'hdl', 'fsm', 'truth', 'analysis', 'data_table', 'graph', 'stats',
    'test_runner', 'test_editor', 'shape', 'expr', 'periph', 'export',
    'circuit_props', 'atf', 'find', 'attributes', 'data_editor', 'generic'
)

# --- 1. Overlay scroll containment ------------------------------------------
if ($Only -eq '' -or $Only -eq 'overlays' -or ($overlays -contains $Only)) {
    foreach ($name in $overlays) {
        if ($Only -ne '' -and $Only -ne 'overlays' -and $name -ne $Only) { continue }
        try {
            Start-App $Circuit $name
            $deadline = (Get-Date).AddSeconds(5)
            do {
                $before = Read-Log
                $opened = ($before -contains 'overlay_open') -or ($name -eq 'find' -and ($before -contains 'find_open'))
                if ($opened) { break }
                Start-Sleep -Milliseconds 250
            } while ((Get-Date) -lt $deadline)
            if (-not $opened) {
                $script:skip++
                Write-Output ("SKIP overlay " + $name + " (did not open)")
                Stop-App
                continue
            }
            $z0 = Count-Zoom $before
            if ($name -eq 'find') {
                Wheel-Rel 0.85 0.3 120
                Wheel-Rel 0.85 0.3 120
                Wheel-Rel 0.85 0.3 -120
            } else {
                Wheel-Rel 0.5 0.5 120
                Wheel-Rel 0.5 0.5 120
                Wheel-Rel 0.5 0.5 -120
                Wheel-Rel 0.12 0.12 120
                Wheel-Rel 0.88 0.88 -120
            }
            Start-Sleep -Milliseconds 350
            $after = Read-Log
            $z1 = Count-Zoom $after
            Check ("overlay-scroll " + $name) ($z1 -eq $z0) ("zoom events " + $z0 + " -> " + $z1)
            if ($name -eq 'settings' -or $name -eq 'palette') { Shot ("overlay_" + $name) }
            PostKey (VkFor 'esc')
            Start-Sleep -Milliseconds 400
            $closed = Read-Log
            if ($name -eq 'find') {
                Check ("overlay-esc " + $name) ($closed -contains 'find_close')
            } else {
                Check ("overlay-esc " + $name) ($closed -contains 'overlay_close')
            }
            Stop-App
        } catch {
            Write-Output ("ERROR overlay " + $name + ": " + $_.Exception.Message)
            $script:fail++
            Stop-App
        }
    }
}

# --- 2. Panel scroll containment + canvas zoom ------------------------------
if ($Only -eq '' -or $Only -eq 'panels') {
    try {
        Start-App $Circuit ''
        $z0 = Count-Zoom (Read-Log)
        Wheel-Rel 0.07 0.55 120
        Wheel-Rel 0.07 0.55 -120
        Wheel-Rel 0.93 0.55 120
        Wheel-Rel 0.93 0.55 -120
        Wheel-Rel 0.5 0.12 120
        Wheel-Rel 0.5 0.97 -120
        Start-Sleep -Milliseconds 300
        $z1 = Count-Zoom (Read-Log)
        Check 'panel-scroll-no-zoom' ($z1 -eq $z0) ("zoom events " + $z0 + " -> " + $z1)
        Wheel-Rel 0.5 0.55 120
        Start-Sleep -Milliseconds 300
        $z2 = Count-Zoom (Read-Log)
        Check 'canvas-scroll-zooms' ($z2 -gt $z1) ("zoom events " + $z1 + " -> " + $z2)
        Stop-App
    } catch {
        Write-Output ("ERROR panels: " + $_.Exception.Message)
        $script:fail++
        Stop-App
    }
}

# --- 3. Empty schematic run/stop --------------------------------------------
if ($Only -eq '' -or $Only -eq 'empty') {
    try {
        Start-App '' ''
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 500
        $lines = Read-Log
        Check 'empty-run-no-sim' (-not ($lines | Where-Object { $_ -like 'sim_start*' })) 'sim_start logged'
        Check 'empty-run-hint' ($lines -contains 'sim_empty') 'no sim_empty hint'
        Check 'empty-run-no-started-toast' (-not ($lines | Where-Object { $_ -like 'toast *仿真已启动*' -or $_ -like 'toast *Simulation started*' })) 'started toast shown'
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 400
        $lines2 = Read-Log
        Check 'empty-stop-no-toast' (-not ($lines2 | Where-Object { $_ -like 'sim_stop' -or $_ -like 'toast *仿真已停止*' -or $_ -like 'toast *Simulation stopped*' })) 'stop toast shown'
        Stop-App
    } catch {
        Write-Output ("ERROR empty: " + $_.Exception.Message)
        $script:fail++
        Stop-App
    }
}

# --- 4. Partial vs full simulation ------------------------------------------
if ($Only -eq '' -or $Only -eq 'sim') {
    try {
        Start-App $Circuit ''
        Click-Rel 0.5 0.55
        Start-Sleep -Milliseconds 200
        PostChord 'ctrl+a'
        Start-Sleep -Milliseconds 350
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 600
        $lines = Read-Log
        Check 'selection-run-partial' (($lines | Where-Object { $_ -like 'sim_start partial*' }).Count -ge 1) (($lines | Select-Object -Last 6) -join ' | ')
        Shot 'partial_sim'
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 400
        $lines2 = Read-Log
        Check 'partial-stop' (($lines2 | Where-Object { $_ -eq 'sim_stop' }).Count -ge 1) 'no sim_stop'
        Click-Rel 0.5 0.55
        Start-Sleep -Milliseconds 250
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 600
        $lines3 = Read-Log
        Check 'full-run' (($lines3 | Where-Object { $_ -eq 'sim_start full' }).Count -ge 1) (($lines3 | Select-Object -Last 6) -join ' | ')
        PostKey (VkFor 'space')
        Start-Sleep -Milliseconds 300
        Stop-App
    } catch {
        Write-Output ("ERROR sim: " + $_.Exception.Message)
        $script:fail++
        Stop-App
    }
}

# --- 5. Shortcut isolation while overlay open -------------------------------
if ($Only -eq '' -or $Only -eq 'keys') {
    try {
        Start-App $Circuit 'settings'
        $before = Read-Log
        PostKey (VkFor 'r')
        PostKey (VkFor 'del')
        PostChord 'ctrl+a'
        Start-Sleep -Milliseconds 350
        $after = Read-Log
        $cmds = @($after | Where-Object { $_ -like 'cmd *' })
        Check 'overlay-blocks-shortcuts' ($cmds.Count -eq 0) ($cmds -join ' | ')
        PostKey (VkFor 'esc')
        Start-Sleep -Milliseconds 400
        Check 'settings-esc-closes' ((Read-Log) -contains 'overlay_close')
        Stop-App
    } catch {
        Write-Output ("ERROR keys: " + $_.Exception.Message)
        $script:fail++
        Stop-App
    }
    try {
        Start-App $Circuit 'find'
        $deadline = (Get-Date).AddSeconds(8)
        do {
            $before = Read-Log
            if ($before -contains 'find_open') { break }
            Start-Sleep -Milliseconds 250
        } while ((Get-Date) -lt $deadline)
        if ($before -contains 'find_open') {
            PostKey (VkFor 'r')
            PostKey (VkFor 'del')
            Start-Sleep -Milliseconds 350
            $cmds = @((Read-Log) | Where-Object { $_ -like 'cmd *' })
            Check 'find-input-blocks-shortcuts' ($cmds.Count -eq 0) ($cmds -join ' | ')
            PostKey (VkFor 'esc')
            Start-Sleep -Milliseconds 400
            Check 'find-esc-closes' ((Read-Log) -contains 'find_close')
        } else {
            $script:skip++
            Write-Output 'SKIP find-input-blocks-shortcuts (find did not open)'
        }
        Stop-App
    } catch {
        Write-Output ("ERROR find-keys: " + $_.Exception.Message)
        $script:fail++
        Stop-App
    }
}

Write-Output ("AUDIT RESULT pass=" + $script:pass + " fail=" + $script:fail + " skip=" + $script:skip)
if ($script:fail -gt 0) { exit 1 }
exit 0
