# Installs the setup file like a user would, starts Beamy, and removes it again.
$ErrorActionPreference = "Stop"
$setup = (Get-Item dist\*-Setup.exe).FullName
$folder = "$env:LOCALAPPDATA\Programs\Beamy"
$exe = "$folder\beamy.exe"

Start-Process $setup "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait
if (!(Test-Path $exe)) { throw "Not installed to $folder" }

$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe))
if ($text -match "(?i)vcruntime140|msvcp140") { throw "Needs the C++ runtime" }
$info = (Get-Item $exe).VersionInfo
Write-Output "Version $($info.ProductVersion), $((Get-Item $exe).Length / 1MB) MB"

$app = Start-Process $exe -PassThru
Start-Sleep 10
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$screen = [Windows.Forms.SystemInformation]::VirtualScreen
$image = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
[Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
$image.Save("$PWD\screenshot.png")
if ($app.HasExited) { throw "Beamy closed by itself with code $($app.ExitCode)" }
$app.Refresh()
if (!$app.MainWindowHandle) { throw "Beamy has no window" }
Invoke-RestMethod http://127.0.0.1:8765/scenes -TimeoutSec 5 | ConvertTo-Json
$page = Invoke-WebRequest http://127.0.0.1:8765/ -TimeoutSec 5
if ($page.Content -notmatch "Beamy") { throw "No web page" }

# Closing the window saves the project.
$null = $app.CloseMainWindow()
if (!$app.WaitForExit(5000)) { throw "Beamy did not close" }
if (!(Test-Path "$env:APPDATA\Beamy\My show.beamy")) { throw "Project not saved" }

Start-Process "$folder\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait
Start-Sleep 3
if (Test-Path $exe) { throw "Not uninstalled" }
Write-Output "Installed, started, answered, saved and uninstalled"
