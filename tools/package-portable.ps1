param(
  [Parameter(Mandatory = $true)][string]$TargetDir,
  [Parameter(Mandatory = $true)][string]$OutputRoot,
  [Parameter(Mandatory = $true)][string]$Version
)

$ErrorActionPreference = "Stop"
$portableDir = Join-Path $OutputRoot "jjc-guide"

if (-not (Test-Path (Join-Path $TargetDir "jjc-guide.exe"))) {
  throw "Built executable not found: $TargetDir\jjc-guide.exe"
}

Remove-Item $OutputRoot -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $portableDir -Force | Out-Null
Copy-Item (Join-Path $TargetDir "jjc-guide.exe") $portableDir
Copy-Item (Join-Path $TargetDir "WebView2Loader.dll") $portableDir
Copy-Item (Join-Path $TargetDir "data") $portableDir -Recurse
Set-Content -Path (Join-Path $portableDir "portable.marker") -Value "" -Encoding ASCII

$readme = @(
  "JJC 攻略助手 · 免安装便携版",
  "",
  "双击 jjc-guide.exe 运行。",
  "data/ 与 WebView2Loader.dll 必须与 exe 放在同一目录，不要只拷贝 exe。",
  "依赖系统 WebView2 Runtime（Windows 11 自带）。"
) -join "`r`n"
Set-Content -Path (Join-Path $portableDir "README.txt") -Value $readme -Encoding UTF8

$zip = Join-Path $OutputRoot "jjc-guide_${Version}_portable.zip"
Compress-Archive -Path $portableDir -DestinationPath $zip -Force

Write-Host "Portable folder: $portableDir"
Write-Host "Portable zip:    $zip"
