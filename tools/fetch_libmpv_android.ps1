# Download prebuilt libmpv + ffmpeg for Android (dev.jdtech.mpv:libmpv on Maven Central, used by Findroid),
# check its SHA-1 against Maven Central's, and unpack arm64-v8a (phones) and x86_64 (emulator) into android/libs.
param([string]$Version = "1.1.0")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$base = "https://repo1.maven.org/maven2/dev/jdtech/mpv/libmpv/$Version"
$tmp = Join-Path ([IO.Path]::GetTempPath()) "lumen-libmpv-$Version"
New-Item -ItemType Directory -Force $tmp | Out-Null
$aar = Join-Path $tmp "libmpv-$Version.aar"
Invoke-WebRequest "$base/libmpv-$Version.aar" -OutFile $aar
$want = (Invoke-WebRequest "$base/libmpv-$Version.aar.sha1").Content.Trim()
$got = (Get-FileHash $aar -Algorithm SHA1).Hash.ToLower()
if ($got -ne $want) { throw "SHA-1 mismatch: got $got, want $want" }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($aar)
try {
    foreach ($abi in "arm64-v8a", "x86_64") {
        $dst = Join-Path $root "android\libs\$abi"
        New-Item -ItemType Directory -Force $dst | Out-Null
        foreach ($e in $zip.Entries | Where-Object { $_.FullName -like "jni/$abi/*.so" -and $_.Name -ne "libplayer.so" }) {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($e, (Join-Path $dst $e.Name), $true)
        }
    }
} finally { $zip.Dispose() }
"libmpv $Version unpacked into android\libs"
