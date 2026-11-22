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

$projectRoot = (Resolve-Path "$PSScriptRoot\..").Path
Push-Location $projectRoot
try {
  npx tauri build --target x86_64-pc-windows-gnullvm --bundles nsis
  if ($LASTEXITCODE -ne 0) {
    throw "tauri build failed with exit code $LASTEXITCODE"
  }

  # 同时生成免安装便携版：exe + data/ + WebView2Loader.dll + zip。
  $target = Join-Path $projectRoot "src-tauri\target\x86_64-pc-windows-gnullvm\release"
  $portableRoot = Join-Path $projectRoot "dist-portable"
  $portableDir = Join-Path $portableRoot "jjc-guide"
  if (-not (Test-Path (Join-Path $target "jjc-guide.exe"))) {
    throw "Built executable not found: $target\jjc-guide.exe"
  }

  Remove-Item $portableRoot -Recurse -Force -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Path $portableDir -Force | Out-Null
  Copy-Item (Join-Path $target "jjc-guide.exe") $portableDir
  Copy-Item (Join-Path $target "WebView2Loader.dll") $portableDir
  Copy-Item (Join-Path $target "data") $portableDir -Recurse

  $readme = @(
    "JJC 攻略助手 · 免安装便携版",
    "",
    "双击 jjc-guide.exe 运行。",
    "data/ 与 WebView2Loader.dll 必须与 exe 放在同一目录，不要只拷贝 exe。",
    "依赖系统 WebView2 Runtime（Windows 11 自带）。"
  ) -join "`r`n"
  Set-Content -Path (Join-Path $portableDir "README.txt") -Value $readme -Encoding UTF8

  $version = (Get-Content (Join-Path $projectRoot "package.json") -Raw | ConvertFrom-Json).version
  $zip = Join-Path $portableRoot "jjc-guide_${version}_portable.zip"
  Compress-Archive -Path $portableDir -DestinationPath $zip -Force

  Write-Host ""
  Write-Host "Portable folder: $portableDir"
  Write-Host "Portable zip:    $zip"
} finally {
  Pop-Location
}
