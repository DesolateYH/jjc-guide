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
