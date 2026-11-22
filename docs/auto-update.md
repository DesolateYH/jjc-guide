# 自动更新

本文说明 jjc-guide 的自动更新链路、发布步骤和排障方法。相关实现：

- 客户端：`src/update.ts`（启动 10 秒后检查一次）、`src/update-panel.ts`、`src/update-state.ts`
- 便携版判断：`src-tauri/src/lib.rs` 的 `is_portable`
- 发布脚本：`tools/set-version.mjs`、`tools/publish-gitee.mjs`、`tools/package-portable.ps1`
- CI：`.github/workflows/release.yml`、`src-tauri/tauri.release.conf.json`

## 架构

GitHub Actions 构建 → Gitee 公开仓库 → app 只访问 Gitee。

1. 推送 `v*` tag（或手动触发且 `dry_run=false`）后，GitHub Actions 在 `windows-latest` 上用 MSVC 构建 NSIS 安装包和 updater 签名。
2. CI 调用 `tools/publish-gitee.mjs`，在 Gitee 公开仓库创建/更新 Release，上传安装包、`.sig` 和便携 zip，并更新 `latest.json`。
3. 安装版 app 启动 10 秒后请求
   `https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json`；
   发现更高版本时在悬浮窗显示更新入口，由用户确认下载和安装。
4. 便携版只显示新版本提示和“打开下载页”，不自动替换文件。

源码仓库保持私有；Gitee 仓库只放更新文件。app 内不包含任何 Gitee/GitHub token。

## 前置条件

### Gitee 仓库

- 公开仓库 `DesolateYH/jjc-guide-releases`。
- 初始化 `master` 分支和 `README.md`。
- `latest.json` 不需要手动创建，首次发布时由脚本创建；它必须位于 `master`，因为客户端 endpoint 固定指向 `raw/master/latest.json`。
- 仓库名同时硬编码在 `src-tauri/tauri.conf.json` 的 updater endpoint、`src/update.ts` 的下载页和 workflow 的 `GITEE_OWNER` / `GITEE_REPO`；改名时要一起修改。

### Gitee 令牌

- 创建有 `projects` 权限的 Gitee 私人令牌。
- 在 GitHub 仓库 Settings → Secrets and variables → Actions 中添加 Secret `GITEE_TOKEN`。
- 令牌只存放在 GitHub Secrets（或本机发布终端）中，不要写进仓库，也不要打进安装包。

### Tauri 更新签名密钥

- 生成密钥（只需一次）：

  ```powershell
  npx tauri signer generate -w "$env:USERPROFILE\.tauri\jjc-guide-updater.key"
  ```

  PowerShell 会把 `$env:USERPROFILE` 展开为当前用户目录；Windows 下实际路径通常是
  `C:\Users\<用户名>\.tauri\jjc-guide-updater.key`，公钥在同目录的
  `jjc-guide-updater.key.pub`。不要把用户目录写成 `~`：PowerShell 不会为原生命令参数
  展开 `~`，密钥会落到当前目录下的同名目录中。

- 将公钥内容写入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`。
- 在 GitHub Secrets 中添加：
  - `TAURI_SIGNING_PRIVATE_KEY`：私钥内容
  - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`：生成密钥时设置的密码
- 私钥和密码必须安全备份且不能提交到仓库。丢失私钥后，已安装的旧版本将无法验证新更新，只能让用户手动安装。

## 发布

1. 更新仓库根目录的 `release-notes.md`（可选）。它会同时进入 Gitee Release 正文和 `latest.json` 的 `notes`；文件不存在时使用 `Release <version>`。
2. 确认代码和 `release-notes.md` 已提交，并在要发布的 commit 上打 tag：

   ```powershell
   git tag v0.1.1
   git push origin v0.1.1
   ```

3. 在 GitHub Actions 中观察 `release` workflow（也可用 `gh run watch`）。
   workflow 会自动调用 `node tools/set-version.mjs v0.1.1` 同步
   `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 的版本，
   然后跑测试、构建、打包并发布；本地文件不会被修改。
4. 验证 Gitee Release 和 `latest.json`：
   - Release `v0.1.1` 包含
     `jjc-guide_0.1.1_x64-setup.exe`、`jjc-guide_0.1.1_x64-setup.exe.sig`、
     `jjc-guide_0.1.1_portable.zip`。
   - 未登录访问
     `https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json`，
     返回的 `version` 为 `0.1.1`，`platforms.windows-x86_64.url` 指向安装包，
     `signature` 是 `.sig` 文件的内容。可直接用：

     ```powershell
     curl.exe -fsSL https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json
     ```

   - 用未登录的 `curl` 确认安装包 URL 可下载。
5. 发布失败时优先重跑同一 tag 的 workflow（适合 token、网络等临时失败）；如果必须修改代码，应先修复，再删除并重新推送 tag（或直接发布更高 patch 版本），不要手工伪造 `latest.json` 的版本信息。脚本会复用同名 Release，并替换同名附件。

> 首次从 0.1.0 升级：已发布的 0.1.0 安装包不含 updater，无法自动更新，必须手动安装一次 0.1.1；从 0.1.1 起自动更新生效。

## 手动 dry run

```powershell
gh workflow run release.yml -f version=v0.1.1 -f dry_run=true
```

- 只执行构建、测试和打包，不创建 Gitee Release、不上传附件、不修改 `latest.json`。
- dry run 仍会签名 updater 产物，因此 `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 必须已配置。
- 不会保留构建产物（workflow 没有上传 GitHub artifact）；产物只存在于 runner 上，需从日志确认结果。若要在本机验证签名和更新流程，请在仓库外另生成测试密钥，并配合本地 mock 更新服务，不要使用正式私钥。
- 省略 `dry_run` 或传 `false` 会真正发布；`version` 输入必填。
- `gh workflow run` 需要 GitHub CLI 已登录，且 workflow 已存在于仓库默认分支。该命令默认使用默认分支的代码；要预演某个 tag，可加 `--ref v0.1.1`。

## 0.1.0 基线

已发布的 0.1.0 不含 updater，不会检查更新。必须手动安装一次 0.1.1；从 0.1.1 起自动更新生效。便携版用户始终需要手动下载替换。仓库源码里的版本号可能仍是 0.1.0，打 tag 后由 CI 自动同步，不影响上述基线行为。

## 便携版

- `tools/package-portable.ps1` 生成 `dist-portable/jjc-guide/` 和
  `dist-portable/jjc-guide_<version>_portable.zip`，目录中包含
  `portable.marker`（以及 `jjc-guide.exe`、`data/`、`WebView2Loader.dll`、`README.txt`）。
- `is_portable` 检查 exe 同目录是否有 `portable.marker`。NSIS 安装版不带该文件。
- 便携版检测到新版本时只显示新版本提示和“打开下载页”/“稍后”按钮，其中下载页指向
  `https://gitee.com/DesolateYH/jjc-guide-releases/releases/latest`；不会下载或替换文件。
- 重新打包便携版时不要漏掉 `portable.marker`；缺失后会被当作安装版。

## 排障

### 检查更新失败

app 启动 10 秒后静默检查；失败只写 console 警告，不弹错误。排查：

- 未登录请求 `latest.json` 是否返回 200 和合法 JSON。
- app 只在启动后检查一次；更新 `latest.json` 后需要重启 app 再验证。
- `latest.json` 的 `version` 是否高于当前版本；Tauri 不自动降级。
- `latest.json` 是否在 `master`，以及 Gitee raw 是否仍在缓存旧内容（可能延迟几分钟）。
- `platforms.windows-x86_64.url` 是否可匿名访问。

### 下载返回 401/403

当前 `tools/publish-gitee.mjs` 把 Gitee Release 附件的 `browser_download_url`
写进 `latest.json`。如果该附件被限制匿名下载，需要把安装包改放到公开仓库的 raw
路径，并同步修改 `tools/publish-gitee.mjs`（或手动修正 `latest.json` 的 `url`），
然后重新验证下载。

### 签名错误

Tauri updater 会拒绝签名不匹配的包。确认：

- CI 的 `TAURI_SIGNING_PRIVATE_KEY` 与 `src-tauri/tauri.conf.json` 的
  `plugins.updater.pubkey` 是同一对密钥。
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 正确，私钥内容没有被截断或转义。
- 不要用测试密钥发布正式更新；正式公钥已写入 app，换钥意味着旧客户端无法自动升级。

### 发布失败或附件不完整

- 失败发生在 `latest.json` 更新之前时，旧版本客户端不受影响；Gitee 上可能留下不完整的 Release。临时失败重跑同一 tag 的 workflow 即可（同名附件会被替换）；若需修改代码，则应删除并重新推送 tag，或发布更高 patch 版本。
- 检查 `GITEE_TOKEN` 是否有效、是否有 `projects` 权限，以及 token 是否已过期。
