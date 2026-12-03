# Builds (and optionally runs) Lumen with the rustup toolchain (GNU target,
# no Visual Studio / Windows SDK needed).
# Usage:
#   .\build.ps1              # debug build
#   .\build.ps1 -Release     # optimized build
#   .\build.ps1 -Run         # build and start the app
#   .\build.ps1 -Test        # run unit tests
#   .\build.ps1 -Android     # Android APK (arm64 phones + x86_64 emulator); add -Release for a release APK
#   .\build.ps1 -Android -Run  # build, install and start it on the connected phone / running emulator
param([switch]$Release, [switch]$Run, [switch]$Test, [switch]$Android)

# Prefer rustup's cargo over any older standalone Rust install.
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH
# MSYS2 UCRT64 gcc/windres (C parts of some crates, e.g. ring, and the icon resource)
if (Test-Path "C:\msys64\ucrt64\bin") { $env:PATH = "C:\msys64\ucrt64\bin;" + $env:PATH }
Set-Location $PSScriptRoot

if ($Android) {
    $sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "$env:LOCALAPPDATA\Android\Sdk" }
    $env:ANDROID_HOME = $sdk
    if (-not $env:ANDROID_NDK_ROOT) {
        $ndk = Get-ChildItem "$sdk\ndk" -Directory -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
        if (-not $ndk) { Write-Error "No Android NDK: install it in Android Studio (SDK Manager -> SDK Tools -> NDK)"; exit 1 }
        $env:ANDROID_NDK_ROOT = $ndk.FullName
    }
    # Slint's Android backend compiles a small Java helper: use Android Studio's bundled JDK if none is set
    if (-not $env:JAVA_HOME) {
        $jbr = Get-ChildItem "C:\Program Files\Android\*\jbr" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($jbr) { $env:JAVA_HOME = $jbr.FullName }
    }
    if ($env:JAVA_HOME) { $env:PATH = "$env:JAVA_HOME\bin;$env:PATH" }
    if (-not (Test-Path "$PSScriptRoot\android\libs\arm64-v8a\libmpv.so")) { & "$PSScriptRoot\tools\fetch_libmpv_android.ps1" }
    $env:PATH = "$sdk\platform-tools;" + $env:PATH
    # release APKs need a signing key: until there is a real one, sign with the local debug key
    if ($Release -and -not $env:CARGO_APK_RELEASE_KEYSTORE) {
        $env:CARGO_APK_RELEASE_KEYSTORE = "$env:USERPROFILE\.android\debug.keystore"
        $env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD = "android"
    }
    $cmd = if ($Run) { "run" } else { "build" }
    cargo apk $cmd --lib @(if ($Release) { "--release" })
    exit $LASTEXITCODE
}

# Import library for libmpv (GNU linker format), generated once from the .def file.
$mpv = Join-Path $PSScriptRoot "vendor\mpv"
if (-not (Test-Path "$mpv\libmpv.dll.a") -or (Get-Item "$mpv\libmpv.dll.a").Length -eq 0) {
    $msys = "C:\msys64\ucrt64\bin"
    Push-Location $mpv
    cmd /c "`"$msys\gendef.exe`" - libmpv-2.dll > libmpv.def"
    & "$msys\dlltool.exe" -d libmpv.def -l libmpv.dll.a -D libmpv-2.dll -m i386:x86-64
    Pop-Location
}

$profileArgs = @()
if ($Release) { $profileArgs = @("--release") }

if ($Test) { cargo test @profileArgs; exit $LASTEXITCODE }
if ($Run)  { cargo run @profileArgs; exit $LASTEXITCODE }
cargo build @profileArgs
exit $LASTEXITCODE
