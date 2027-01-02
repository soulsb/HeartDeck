# Checks the installed app on a real Windows desktop: a green form stands in for the game,
# the overlay is started above it, and the screen itself is inspected.
# Usage: windows.ps1 <path to heartdeck.exe>
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Native {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
}
'@
$script:failures = 0
function Check([bool]$ok, [string]$text) {
  if ($ok) { Write-Host "PASS $text" } else { Write-Host "FAIL $text"; $script:failures++ }
}
function Wait([double]$seconds) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }
}

$config = Join-Path $env:TEMP 'heartdeck-smoke'
Remove-Item $config -Recurse -Force -ErrorAction SilentlyContinue
New-Item $config -ItemType Directory | Out-Null
@'
{"onboarded":true,"appearance":"dark","source":{"kind":"simulator","scenario":"rest"},
 "overlay":{"visible":true,"position":[200,200],"size":[300,120]},
 "effects":{"sound":{"overlay":true,"volume":0.1}}}
'@ | Set-Content (Join-Path $config 'settings.json') -Encoding ascii
$env:HEARTDECK_CONFIG_DIR = $config

# A borderless form over the whole screen: the way games run in "borderless" mode.
$game = New-Object System.Windows.Forms.Form
$game.FormBorderStyle = 'None'
$game.StartPosition = 'Manual'
$game.Bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$game.BackColor = [System.Drawing.Color]::FromArgb(0, 180, 50)
$script:clicks = 0
$game.Add_MouseDown({ $script:clicks++ })
Write-Host "screen $($game.Bounds), $([Environment]::OSVersion)"

$game.Show()
$bitmap = New-Object System.Drawing.Bitmap 300, 120
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
function Look {
  $graphics.CopyFromScreen(200, 200, 0, 0, $bitmap.Size)
  $script:green = $script:white = $script:red = $script:total = 0
  for ($y = 0; $y -lt 120; $y += 2) { for ($x = 0; $x -lt 300; $x += 2) {
    $c = $bitmap.GetPixel($x, $y); $script:total++
    if ($c.G -gt 128 -and $c.R -lt 110 -and $c.B -lt 128) { $script:green++ }
    if ([Math]::Min($c.R, [Math]::Min($c.G, $c.B)) -gt 230) { $script:white++ }
    if ($c.R -gt 200 -and $c.G -lt 128) { $script:red++ }
  } }
}

# The first start prepares the web view and is slow on these machines, the others must be quick.
foreach ($launch in 1..5) {
  $process = Start-Process $Exe -PassThru
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $limit = if ($launch -eq 1) { 60 } else { 15 }
  do {
    Wait 0.5
    # The settings window opens in front; this puts the game back over it.
    $game.TopMost = $true; $game.TopMost = $false
    Look
  } until (($white -gt 50 -and $red -gt 50) -or $clock.Elapsed.TotalSeconds -gt $limit)
  Check ($clock.Elapsed.TotalSeconds -le $limit) "launch ${launch}: the pulse is on screen after $([int]$clock.Elapsed.TotalSeconds) s"
  Check (-not $process.HasExited) 'the app is running'
  if ($launch -lt 5) { Stop-Process -Id $process.Id; $process.WaitForExit(); Wait 1 }
}
Wait 3
$game.TopMost = $true; $game.TopMost = $false
Wait 0.5
Look
$stream = New-Object System.IO.MemoryStream
$bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Host "green $green, white $white, red $red of $total"
Write-Host "PNG: $([Convert]::ToBase64String($stream.ToArray()))"
Check ($green -gt 0.4 * $total) 'the background is transparent'
Check ($white -gt 50 -and $red -gt 50) 'the number and the heart are drawn above the game'

# The heart grows and shrinks with every beat. A web view that the system put to sleep would not.
$sizes = foreach ($i in 1..40) { Look; $red; Wait 0.03 }
$range = $sizes | Measure-Object -Minimum -Maximum
Write-Host "red while beating: $($range.Minimum) to $($range.Maximum), different: $(($sizes | Sort-Object -Unique).Count)"
Check ($range.Maximum -gt 1.05 * $range.Minimum) 'the heart is beating'

$point = New-Object Native+POINT; $point.X = 350; $point.Y = 260
Check ([Native]::WindowFromPoint($point) -eq $game.Handle) 'the window under the pointer is the game'
[Native]::SetCursorPos(350, 260) | Out-Null
[Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
Wait 1
Check ($script:clicks -gt 0) 'a click on the overlay reaches the game'

function Hotkey {
  foreach ($key in 0x11, 0x12, 0x48) { [Native]::keybd_event($key, 0, 0, [UIntPtr]::Zero) }
  foreach ($key in 0x48, 0x12, 0x11) { [Native]::keybd_event($key, 0, 2, [UIntPtr]::Zero) }
  Wait 1.5
}
function Drag([int]$x, [int]$y, [int]$dx, [int]$dy) {
  [Native]::SetCursorPos($x, $y) | Out-Null; Wait 0.3
  [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Wait 0.5
  foreach ($step in 1..10) {
    [Native]::SetCursorPos($x + $dx * $step / 10, $y + $dy * $step / 10) | Out-Null; Wait 0.05
  }
  Wait 0.3
  [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Wait 0.7
}
$script:clicks = 0
Hotkey
Drag 260 260 40 100
Drag 535 415 60 30
Check ($script:clicks -eq 0) 'in the edit mode clicks stay in the overlay'
Hotkey
$saved = (Get-Content (Join-Path $config 'settings.json') -Raw | ConvertFrom-Json).overlay
Write-Host ($saved | ConvertTo-Json -Compress)
Check (("" + $saved.position) -eq '240 300') 'the hotkey starts the edit mode, the overlay is dragged and remembered'
Check ([int]$saved.size[0] -eq 360 -and [int]$saved.size[1] -eq 150) 'the overlay is resized by its corner'

function Click([int]$x, [int]$y) {
  [Native]::SetCursorPos($x, $y) | Out-Null; Wait 0.3
  [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Wait 0.1
  [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Wait 1
}
Hotkey
Click 584 316
$script:clicks = 0
Click 420 375
Check ($script:clicks -gt 0) 'the green button ends the edit mode'

$heart = Invoke-RestMethod 'http://127.0.0.1:47800/api/heart'
Write-Host ($heart | ConvertTo-Json -Compress)
Check ($heart.bpm -gt 0) 'the local link gives the heart rate'

$main = [Native]::FindWindow([NullString]::Value, 'HeartDeck')
Check ([Native]::IsWindowVisible($main)) 'the settings window is open'
[Native]::PostMessage($main, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Wait 2
Check (-not [Native]::IsWindowVisible($main) -and -not $process.HasExited) 'closing the settings window leaves the app in the tray'
Start-Process $Exe -Wait
Wait 2
Check ([Native]::IsWindowVisible($main)) 'a second start opens the settings window again'
$bounds = $game.Bounds
$screen = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
[System.Drawing.Graphics]::FromImage($screen).CopyFromScreen(0, 0, 0, 0, $screen.Size)
$stream = New-Object System.IO.MemoryStream
$screen.Save($stream, [System.Drawing.Imaging.ImageFormat]::Jpeg)
Write-Host "settings JPG: $([Convert]::ToBase64String($stream.ToArray()))"

# The big screen, opened by a second start, and the link for a phone by the address in the network.
Stop-Process -Id $process.Id; $process.WaitForExit(); Wait 1
'{"onboarded":true,"source":{"kind":"simulator","scenario":"rest"},"overlay":{"visible":true},"phone":{"on":true,"key":"smoketestkey"}}' |
  Set-Content (Join-Path $config 'settings.json') -Encoding ascii
$process = Start-Process $Exe -PassThru
Wait 8
# Not Get-NetIPConfiguration: it stops with an error when an adapter is there twice.
$route = Get-NetRoute -DestinationPrefix '0.0.0.0/0' | Sort-Object RouteMetric | Select-Object -First 1
$address = (Get-NetIPAddress -InterfaceIndex $route.InterfaceIndex -AddressFamily IPv4 | Select-Object -First 1).IPAddress
$page = Invoke-WebRequest "http://${address}:47820/smoketestkey/" -UseBasicParsing
Check ($page.StatusCode -eq 200 -and $page.Content -match 'big.js') "the page for a phone opens at $address"
$code = try { (Invoke-WebRequest "http://${address}:47820/api/heart" -UseBasicParsing).StatusCode } catch { [int]$_.Exception.Response.StatusCode }
Check ($code -eq 404) "without the key there is nothing (got $code)"
Start-Process $Exe -ArgumentList '--big' -Wait
Wait 6
$graphics = [System.Drawing.Graphics]::FromImage($screen)
$graphics.CopyFromScreen(0, 0, 0, 0, $screen.Size)
$corners = foreach ($x in 5, ($bounds.Width - 5)) { foreach ($y in 5, ($bounds.Height - 5)) { $screen.GetPixel($x, $y).Name } }
Write-Host "corners $corners"
Check (($corners | Sort-Object -Unique) -eq 'ff37a7ff') 'the color of the zone fills the whole screen'
$stream = New-Object System.IO.MemoryStream
$screen.Save($stream, [System.Drawing.Imaging.ImageFormat]::Jpeg)
Write-Host "big JPG: $([Convert]::ToBase64String($stream.ToArray()))"
[System.Windows.Forms.SendKeys]::SendWait('{ESC}')
Wait 2
$graphics.CopyFromScreen(0, 0, 0, 0, $screen.Size)
Check ($screen.GetPixel(5, 5).Name -ne 'ff37a7ff' -and -not $process.HasExited) 'Esc closes the big screen'

# There is no Bluetooth here, but asking for it must not break anything.
Stop-Process -Id $process.Id; $process.WaitForExit(); Wait 1
'{"source":{"kind":"bluetooth","id":"none","name":"Smoke test"}}' |
  Set-Content (Join-Path $config 'settings.json') -Encoding ascii
$process = Start-Process $Exe -PassThru
Wait 8
$status = (Invoke-RestMethod 'http://127.0.0.1:47800/api/heart').status
Check ($status -eq 'no_adapter') "without an adapter the state is no_adapter (got $status)"

$log = Get-Content (Join-Path $config 'heartdeck.log') -Raw
Write-Host $log
Check ($log -notmatch 'sound is blocked|ERROR') 'the heartbeat sound is allowed and the pages have no errors'
Check ($log -match 'INFO' -and $log -notmatch 'Smoke test|bpm') 'the log is written and has no sensor name in it'

$game.Close()
if (-not $process.HasExited) { Stop-Process -Id $process.Id }
exit $script:failures
