# Windows 构建说明

本项目在 Windows 上使用 **Rust gnullvm + llvm-mingw** 构建，原因是本机
`x86_64-pc-windows-gnu` 运行时会报 `STATUS_ENTRYPOINT_NOT_FOUND`，而完整安装
Visual Studio Build Tools 需要管理员权限。gnullvm 方案不需要 Visual Studio。

## 已安装的工具链

- Rust: `stable-x86_64-pc-windows-gnullvm`（rustup，用户目录）
- llvm-mingw:
  `C:\Users\DesolateYH\llvm-mingw\llvm-mingw-20261117-ucrt-x86_64`
- Node/npm: 已有（`npm install` 已执行）
- NSIS: Tauri CLI 自动下载到 `%LOCALAPPDATA%\tauri\NSIS`
  - 如果 NSIS 下载超时，需要手动把
    `nsis_tauri_utils.dll` 放到
    `%LOCALAPPDATA%\tauri\NSIS\Plugins\x86-unicode\additional\`
    （SHA1 应为 `75197fee3c6a814fe035788d1c34ead39349b860`）

## 构建

```powershell
cd C:\Users\DesolateYH\orca\projects\jjc-guide
npm install
npm run build
```

`npm run build` 会调用 `tools/build-windows.ps1`，自动设置：

- `RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnullvm`
- `CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang`
- `CC/CXX/AR/WINDRES`
- `RUSTFLAGS=-C target-feature=+crt-static`

然后执行：

```text
npx tauri build --target x86_64-pc-windows-gnullvm --bundles nsis
```

## 产物位置

```text
可执行文件：
C:\Users\DesolateYH\orca\projects\jjc-guide\src-tauri\target\x86_64-pc-windows-gnullvm\release\jjc-guide.exe

NSIS 安装包：
C:\Users\DesolateYH\orca\projects\jjc-guide\src-tauri\target\x86_64-pc-windows-gnullvm\release\bundle\nsis\jjc-guide_0.1.0_x64-setup.exe

免安装便携版目录：
C:\Users\DesolateYH\orca\projects\jjc-guide\dist-portable\jjc-guide\

免安装便携版 zip：
C:\Users\DesolateYH\orca\projects\jjc-guide\dist-portable\jjc-guide_0.1.0_portable.zip

前端静态文件：
C:\Users\DesolateYH\orca\projects\jjc-guide\dist
```

`npm run build` 现在会同时生成 NSIS 安装包和免安装便携版。便携版目录内包含
`jjc-guide.exe`、`data/`、`WebView2Loader.dll`、`README.txt` 和
`portable.marker`，整个目录可以直接拷贝到别的 Windows 机器运行（目标机需要
WebView2 Runtime）。

## 自动更新相关构建

- 本机 `npm run build` 使用 `src-tauri/tauri.conf.json`，不会启用
  `createUpdaterArtifacts`，因此只产出普通 NSIS 安装包和便携版，不生成
  updater 的 `.sig` 文件。自动更新产物由 CI 的 `release` workflow 使用
  `src-tauri/tauri.release.conf.json`（`createUpdaterArtifacts: true`、
  `targets: ["nsis"]`）构建。
- 便携版由 `tools/package-portable.ps1` 生成，目录中必须包含
  `portable.marker` 标记文件。应用通过 exe 同目录是否存在该文件判断便携版；
  NSIS 安装版不会包含它。不要删除或漏打包该标记。
- 更新签名私钥不在仓库内。本机测试更新流程时，请在仓库外单独生成测试密钥
  （例如 `npx tauri signer generate -w "$env:USERPROFILE\.tauri\jjc-guide-updater-test.key"`），
  只用于本地测试配置；不要使用正式更新私钥，也不要把私钥或密码提交、打包进
  仓库。正式发布流程见 `docs/auto-update.md`。

## 开发模式

```powershell
npm run dev
```

开发模式同样会调用 `tools/dev-windows.ps1` 设置 gnullvm 环境。

## 备注

- 这是 Windows 专用构建配置；其他平台不要直接复用 gnullvm 设置。
- 如果换机器，需要重新安装 rust gnullvm toolchain 和 llvm-mingw，并按
  `tools/build-windows.ps1` 中的路径放置。
- MSI 安装包没有构建；当前只生成 NSIS 的 `-setup.exe`。
- 应用安装后数据在安装目录的 `data/` 下；开发构建在
  `target/x86_64-pc-windows-gnullvm/release/data/`。
