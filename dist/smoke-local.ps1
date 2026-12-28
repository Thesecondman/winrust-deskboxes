$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class DeskBoxesSmoke {
  public delegate bool EnumWindow(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumWindow cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr h,IntPtr after,string cls,string title);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr GetProp(IntPtr h,string s);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder name,int len);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder name,int len);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
  [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h,uint flags);
  public static uint Pid(IntPtr h) { uint pid; GetWindowThreadProcessId(h,out pid); return pid; }
  public static bool[] Boxes() {
    var primary = MonitorFromWindow(IntPtr.Zero,1);
    var result = new List<bool>();
    EnumWindows((h,l)=> {
      var cls=new StringBuilder(256);var title=new StringBuilder(256);
      GetClassName(h,cls,256);GetWindowText(h,title,256);
      if (cls.ToString()=="DeskBoxes.Rust" && title.ToString()=="DeskBoxes · 分区" && IsWindowVisible(h)) {
        var mon=MonitorFromWindow(h,0); result.Add(mon!=IntPtr.Zero && mon!=primary);
      }
      return true;
    },IntPtr.Zero);
    return result.ToArray();
  }
}
'@
function Invoke-DeskBoxesCommand([string]$Binary,[string]$Argument) {
  $p=Start-Process -FilePath $Binary -ArgumentList $Argument -WindowStyle Hidden -PassThru
  if (-not $p.WaitForExit(35000)) { throw "Timed out: $Argument" }
  if ($p.ExitCode -ne 0) {
    $log=Join-Path $env:TEMP 'DeskBoxes-cli.log'
    $detail=''
    if (Test-Path -LiteralPath $log) { $detail=(Get-Content -LiteralPath $log -Raw -Encoding UTF8).Trim() }
    throw "$Argument exited $($p.ExitCode): $detail"
  }
}
function Wait-DeskBoxesCondition([scriptblock]$Check,[string]$Description) {
  for ($i=0;$i -lt 50;$i++) { if (& $Check) { return }; Start-Sleep -Milliseconds 200 }
  throw "Timed out: $Description"
}
$source=Join-Path $PSScriptRoot 'DeskBoxes.exe'
$exe=Join-Path $env:LOCALAPPDATA 'WinRust/deskboxes/DeskBoxes.exe'
$config=Join-Path $env:APPDATA 'DeskBoxes/config.json'
$mods=Join-Path $env:APPDATA 'WinRust/mods'
$marker=Join-Path $env:APPDATA 'WinRust/desktop-icons-hidden.txt'
$pill=Join-Path $mods 'settings/deskboxes-bar.ini'
$configHash=(Get-FileHash -LiteralPath $config).Hash
$exeHash=(Get-FileHash -LiteralPath $exe).Hash
$cfg=Get-Content -LiteralPath $config -Raw -Encoding UTF8 | ConvertFrom-Json
$nullString=[NullString]::Value
$old=[DeskBoxesSmoke]::FindWindow($nullString,'DeskBoxes:IPC_Host')
$running=@(Get-Process DeskBoxes -ErrorAction SilentlyContinue)
if ($old -eq [IntPtr]::Zero) { throw "DeskBoxes window not found; processes=$($running.Count); shell session=$((Get-Process -Id $PID).SessionId); DeskBoxes sessions=$($running.SessionId -join ',')" }
if ((Get-Process -Id ([DeskBoxesSmoke]::Pid($old))).Path -ne $exe) { throw 'DeskBoxes host runs from a different path' }
$shellWindow=[DeskBoxesSmoke]::FindWindow('Progman','rs-desktop')
$icons=[DeskBoxesSmoke]::FindWindowEx($shellWindow,[IntPtr]::Zero,'SysListView32',$nullString)
Write-Output "Before upgrade: boxes=$($cfg.Boxes.Count); desktops=$($cfg.VirtualDesktops.Count); WinRust desktop host=$($shellWindow -ne [IntPtr]::Zero); Explorer processes=$(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
Invoke-DeskBoxesCommand $source '--install'
$new=[DeskBoxesSmoke]::FindWindow('DeskBoxes.Rust','DeskBoxes:IPC_Host')
if ([DeskBoxesSmoke]::GetProp($new,'DeskBoxes.Rust.Ready') -eq [IntPtr]::Zero -or (Get-Process -Id ([DeskBoxesSmoke]::Pid($new))).Path -ne $exe) { throw 'Rust startup failed' }
if ((Get-FileHash -LiteralPath $config).Hash -ne $configHash) { throw 'Config changed' }
if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $source).Hash -or (Get-FileHash -LiteralPath "$exe.previous").Hash -ne $exeHash) { throw 'Installed or backed up executable mismatch' }
foreach ($name in 'deskboxes.txt','deskboxes-bar.rhai') {
  if ((Get-FileHash -LiteralPath (Join-Path $mods $name)).Hash -ne (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot "../mods/$name")).Hash) { throw "Installed declaration mismatch: $name" }
}
$boxes=@([DeskBoxesSmoke]::Boxes())
if ($boxes.Count -ne $cfg.Boxes.Count -or $false -in $boxes) { throw 'Unexpected count or monitor for visible boxes' }
Write-Output "Configuration hash unchanged; installed declarations and backup verified; $($boxes.Count) boxes visible on the secondary monitor"
if ($cfg.ShowTopbarDesktopWidget -ne $false -and $cfg.EnableVirtualDesktops -ne $false) {
  if ((Get-Content -LiteralPath $pill -Raw -Encoding UTF8) -notmatch "^pill = .+(1/$($cfg.VirtualDesktops.Count))") { throw 'Topbar settings did not receive desktop number' }
  Write-Output 'Topbar indicator settings updated'
}
$overview=[DeskBoxesSmoke]::FindWindow('DeskBoxes.Rust','DeskBoxes · 窗口总览')
try {
  Invoke-DeskBoxesCommand $exe '--taskview'
  Wait-DeskBoxesCondition { [DeskBoxesSmoke]::IsWindowVisible($overview) } 'overview did not open'
} finally {
  if ([DeskBoxesSmoke]::IsWindowVisible($overview)) { Invoke-DeskBoxesCommand $exe '--taskview' }
}
Wait-DeskBoxesCondition { -not [DeskBoxesSmoke]::IsWindowVisible($overview) } 'overview did not close'
Write-Output 'Forwarded overview command opened and closed the window'
$checkIcons=$cfg.HideWinRustDesktopIcons -and $icons -ne [IntPtr]::Zero
try {
  Invoke-DeskBoxesCommand $exe '--toggle'
  Wait-DeskBoxesCondition { @([DeskBoxesSmoke]::Boxes()).Count -eq 0 } 'boxes did not hide'
  if ($checkIcons) { Wait-DeskBoxesCondition { [DeskBoxesSmoke]::IsWindowVisible($icons) -and -not (Test-Path -LiteralPath $marker) } 'native WinRust icons did not return' }
} finally {
  if (@([DeskBoxesSmoke]::Boxes()).Count -eq 0) { Invoke-DeskBoxesCommand $exe '--toggle' }
}
Wait-DeskBoxesCondition { @([DeskBoxesSmoke]::Boxes()).Count -eq $cfg.Boxes.Count } 'boxes did not return'
if ($checkIcons) {
  Wait-DeskBoxesCondition { -not [DeskBoxesSmoke]::IsWindowVisible($icons) -and (Test-Path -LiteralPath $marker) } 'native WinRust icons did not hide'
  Write-Output 'Native WinRust icons restored and hidden as the boxes were toggled'
} else { Write-Output 'Native WinRust icon window or hiding setting unavailable' }
