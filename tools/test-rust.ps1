$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "rust-env.ps1")
Push-Location (Resolve-Path "$PSScriptRoot\..")
try {
  cargo test --manifest-path src-tauri/Cargo.toml
} finally {
  Pop-Location
}
exit $LASTEXITCODE
