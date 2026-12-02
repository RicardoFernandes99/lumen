# Builds (and optionally runs) FerroTV with the rustup toolchain (GNU target,
# no Visual Studio / Windows SDK needed).
# Usage:
#   .\build.ps1              # debug build
#   .\build.ps1 -Release     # optimized build
#   .\build.ps1 -Run         # build and start the app
#   .\build.ps1 -Test        # run unit tests
param([switch]$Release, [switch]$Run, [switch]$Test)

# Prefer rustup's cargo over any older standalone Rust install.
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH
# MSYS2 UCRT64 gcc/windres (C parts of some crates, e.g. ring, and the icon resource)
if (Test-Path "C:\msys64\ucrt64\bin") { $env:PATH = "C:\msys64\ucrt64\bin;" + $env:PATH }
Set-Location $PSScriptRoot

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
