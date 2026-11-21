$ErrorActionPreference = "Stop"

# Tauri on this machine is built with the LLVM/MinGW (gnullvm) Rust toolchain.
# It avoids the broken x86_64-pc-windows-gnu runtime and does not require Visual Studio.
$llvmRoot = Get-ChildItem "$env:USERPROFILE\llvm-mingw" -Directory -ErrorAction SilentlyContinue |
  ForEach-Object { Join-Path $_.FullName "bin" } |
  Where-Object { Test-Path (Join-Path $_ "x86_64-w64-mingw32-clang.exe") } |
  Select-Object -First 1

if (-not $llvmRoot) {
  throw "llvm-mingw not found. Install it under $env:USERPROFILE\llvm-mingw (see docs/build-windows.md)."
}

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$env:PATH = "$llvmRoot;$cargoBin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnullvm"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = "x86_64-w64-mingw32-clang"
$env:CC_x86_64_pc_windows_gnullvm = "x86_64-w64-mingw32-clang"
$env:CXX_x86_64_pc_windows_gnullvm = "x86_64-w64-mingw32-clang++"
$env:AR_x86_64_pc_windows_gnullvm = "llvm-ar"
$env:WINDRES = "x86_64-w64-mingw32-windres"
$env:RUSTFLAGS = "-C target-feature=+crt-static"

Push-Location $PSScriptRoot\..
try {
  npx tauri build --target x86_64-pc-windows-gnullvm --bundles nsis
} finally {
  Pop-Location
}
