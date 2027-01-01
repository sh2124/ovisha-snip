# How quick the finished program is on this computer: start, memory, capture screen, one snip and a recording.
# pwsh scripts/measure.ps1 path\to\ovisha-snip.exe
# It uses the history folder of the real app, so only run it on a test machine: that folder is removed first.
param([string]$Exe, [string]$Name = 'this version')
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for test machines: it removes the history of Ovisha Snip.' }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  public static bool Seen(string t) { var h = FindWindowW(null, t); return h != IntPtr.Zero && IsWindowVisible(h); }
  // Milliseconds since the clock started, once the window is there or gone. -1 after the time is up.
  public static double Wait(string t, bool seen, System.Diagnostics.Stopwatch c, int most) { var end = c.ElapsedMilliseconds + most; while (c.ElapsedMilliseconds < end) { if (Seen(t) == seen) return c.Elapsed.TotalMilliseconds; System.Threading.Thread.Sleep(1); } return -1; }
  public static void Key(byte k) { keybd_event(k, 0, 0, UIntPtr.Zero); keybd_event(k, 0, 2, UIntPtr.Zero); }
}
'@
$button = 'Ovisha Snip button'; $screen = 'Ovisha Snip capture'; $message = 'Ovisha Snip message'
$data = "$env:LOCALAPPDATA\com.ovishatech.snip"
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
function Clock { [Diagnostics.Stopwatch]::StartNew() }
function Middle($l) { $s = @($l | Sort-Object); [math]::Round($s[[math]::Floor($s.Count / 2)]) }
function Do-It($what) { Start-Process $Exe '--do', $what }

# One plain color behind everything, to see whether our own windows end up in a snip
$file = Join-Path ([IO.Path]::GetTempPath()) 'plain.ps1'
@'
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form
$f.FormBorderStyle = 'None'; $f.WindowState = 'Maximized'; $f.BackColor = 'SteelBlue'; $f.TopMost = $true; $f.Text = 'plain'
[Windows.Forms.Application]::Run($f)
'@ | Set-Content $file
$plain = Start-Process pwsh -PassThru '-NoProfile', '-File', $file
if ([Win]::Wait('plain', $true, (Clock), 20000) -lt 0) { throw 'The plain window did not open' }

$starts = foreach ($i in 1..3) {
  $c = Clock; $app = Start-Process $Exe '--hidden' -PassThru
  [Win]::Wait($button, $true, $c, 30000)
  if ($i -lt 3) { Start-Sleep 3; Start-Process $Exe '--quit'; $app.WaitForExit(20000) | Out-Null; Start-Sleep 2 }
}
Start-Sleep 15
$web = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object CommandLine -match 'com\.ovishatech\.snip')
$all = @($app.Id) + $web.ProcessId | ForEach-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue }
$memory = [math]::Round(($all | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)

$opens = foreach ($i in 1..7) {
  $c = Clock; Do-It 'area'; [Win]::Wait($screen, $true, $c, 8000)
  Start-Sleep -Milliseconds 700; [Win]::Key(0x1B)
  [Win]::Wait($button, $true, $c, 8000) | Out-Null; Start-Sleep 1
}
$snips = foreach ($i in 1..4) {
  $c = Clock; Do-It 'full'; [Win]::Wait($message, $true, $c, 10000)
  [Win]::Wait($message, $false, $c, 12000) | Out-Null; Start-Sleep 1
}
Add-Type -AssemblyName System.Drawing
$dirty = foreach ($f in Get-ChildItem "$data\captures\*.orig.png") {
  $b = [Drawing.Bitmap]::new($f.FullName); $n = 0; $first = $b.GetPixel(5, 5).ToArgb()
  for ($y = 0; $y -lt $b.Height; $y += 4) { for ($x = 0; $x -lt $b.Width; $x += 4) { if ($b.GetPixel($x, $y).ToArgb() -ne $first) { $n++ } } }
  $size = "$($b.Width)x$($b.Height)"; $b.Dispose(); $n
}

$c = Clock; Do-It 'record'; [Win]::Wait($screen, $true, $c, 8000) | Out-Null; Start-Sleep 2
[Win]::Key(0x33); $island = [Win]::Wait('Ovisha Snip recording', $true, (Clock), 8000); Start-Sleep 5
$app.Refresh(); $before = $app.TotalProcessorTime; Start-Sleep 8; $app.Refresh()
$work = [math]::Round(($app.TotalProcessorTime - $before).TotalMilliseconds / 80)
Do-It 'record'; Start-Sleep 5

$report = @"
## $Name ($size screen)
| | |
|---|---|
| Start until the button shows | $(Middle $starts) ms |
| Memory at rest, $($all.Count) processes | $memory MB |
| Shortcut until the capture screen shows | $(Middle $opens) ms ($(($opens | ForEach-Object { [math]::Round($_) }) -join ', ')) |
| Full screen snip until the message shows | $(Middle $snips) ms ($(($snips | ForEach-Object { [math]::Round($_) }) -join ', ')) |
| Own windows in the snips, points | $($dirty -join ', ') |
| Recording a still screen, part of one core | $work % (island after $([math]::Round($island)) ms) |
"@
$report; if ($env:GITHUB_STEP_SUMMARY) { $report >> $env:GITHUB_STEP_SUMMARY }
Get-Content "$data\timing.log" -ErrorAction SilentlyContinue | Select-Object -Last 140
Start-Process $Exe '--quit'; $app.WaitForExit(20000) | Out-Null
Stop-Process -Id $plain.Id -Force
if (($dirty | Measure-Object -Sum).Sum -gt 0) { throw 'Our own windows are in the snip' }
