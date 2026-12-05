# Package Lumen for Samsung TV and install it on the TV over Wi-Fi.
#   .\tv\install.ps1 -Tv 192.168.1.40 [-Profile teste]
# Needs Tizen Studio (with the "TV Extensions" and "Samsung Certificate Extension" packages) and a
# Samsung certificate profile made in its Certificate Manager for this TV; the TV in Developer Mode
# (Apps, type 12345 on the remote, turn Developer mode on, enter this PC's IP, restart the TV).
param(
    [Parameter(Mandatory = $true)][string]$Tv,
    [string]$Profile = "teste",
    [string]$Tizen = "C:\tizen-studio",
    [string]$DevLog = ""   # e.g. http://192.168.1.64:8099/log : the TV app posts its log there
)
$ErrorActionPreference = "Stop"
$cli = Join-Path $Tizen "tools\ide\bin\tizen.bat"
$sdb = Join-Path $Tizen "tools\sdb.exe"
if (-not (Test-Path $cli)) { throw "Tizen Studio not found at $Tizen (pass -Tizen <folder>)" }

$src = $PSScriptRoot
$out = Join-Path $src "..\target\tv"
New-Item -ItemType Directory -Force $out | Out-Null
$stage = Join-Path $out "app"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item (Join-Path $src "config.xml"), (Join-Path $src "index.html"), (Join-Path $src "app.js"), (Join-Path $src "qr.js"), (Join-Path $src "style.css"), (Join-Path $src "icon.png") $stage
if ($DevLog) {
    $js = Join-Path $stage "app.js"
    # read and write as UTF-8 (Windows PowerShell would read it as ANSI and mangle "·", "→"…)
    $text = [IO.File]::ReadAllText($js, [Text.Encoding]::UTF8).Replace('var DEVLOG = "";', "var DEVLOG = `"$DevLog`";")
    [IO.File]::WriteAllText($js, $text, (New-Object Text.UTF8Encoding $false))
}

& $sdb connect "${Tv}:26101"
& $cli package -t wgt -s $Profile -- $stage
$wgt = Get-ChildItem $stage -Filter *.wgt | Select-Object -First 1
if (-not $wgt) { throw "packaging failed" }
Copy-Item $wgt.FullName (Join-Path $out "Lumen.wgt") -Force
$serial = (& $sdb devices | Select-String "${Tv}:26101" | ForEach-Object { ($_ -split "\s+")[0] }) | Select-Object -First 1
if (-not $serial) { $serial = "${Tv}:26101" }
& $cli install -s $serial --name $wgt.Name -- $stage
& $cli run -s $serial -p LumenTVapp.Lumen
Write-Host "Installed Lumen on $Tv ($($wgt.Name))"
