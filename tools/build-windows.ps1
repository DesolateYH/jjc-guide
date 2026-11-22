. (Join-Path $PSScriptRoot "rust-env.ps1")

$projectRoot = (Resolve-Path "$PSScriptRoot\..").Path
Push-Location $projectRoot
try {
  npx tauri build --target x86_64-pc-windows-gnullvm --bundles nsis
  if ($LASTEXITCODE -ne 0) {
    throw "tauri build failed with exit code $LASTEXITCODE"
  }

  # 同时生成免安装便携版：exe + data/ + WebView2Loader.dll + zip。
  $target = Join-Path $projectRoot "src-tauri\target\x86_64-pc-windows-gnullvm\release"
  if (-not (Test-Path (Join-Path $target "jjc-guide.exe"))) {
    throw "Built executable not found: $target\jjc-guide.exe"
  }

  $portableRoot = Join-Path $projectRoot "dist-portable"
  $version = (Get-Content (Join-Path $projectRoot "package.json") -Raw | ConvertFrom-Json).version
  & (Join-Path $PSScriptRoot "package-portable.ps1") `
    -TargetDir $target `
    -OutputRoot $portableRoot `
    -Version $version
} finally {
  Pop-Location
}
