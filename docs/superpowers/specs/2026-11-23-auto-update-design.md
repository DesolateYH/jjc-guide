# JJC 攻略助手 — 自动更新设计

- **日期**：2026-11-23
- **状态**：设计已确认，待写实现计划
- **项目**：`jjc-guide`
- **范围**：NSIS 安装版自动更新；便携版只提示 + 打开下载页

## 1. 背景与目标

当前应用通过本机 `npm run build` 产出 NSIS 安装包和免安装便携 zip，用户需要手动重新安装才能升级。目标是在应用内提供自动更新：

- 启动后静默检查新版本，不打断对局。
- 发现新版本时在悬浮窗顶栏提示，用户点击后才下载/安装。
- 更新包必须签名，防止被篡改。
- 国内用户能稳定拉到更新数据。
- 发布流程自动化，不再手工上传。

### 成功标准

- 安装版从 N 版自动更新到 N+1 版：检查 → 下载 → 安装 → 重启，全程不需要手动下载安装包。
- 应用在离线、Gitee 不可达、签名不匹配时保持当前版本可用，不崩溃、不强制退出。
- 发布一个新版本只需要 push 一个 tag，CI 完成构建、签名、上传。
- 便携版不会被自动替换文件；只显示新版本提示和下载入口。

### 明确不做（YAGNI）

- 便携版自动替换 exe/data。
- 强制更新、静默自动安装、后台自动重启。
- beta/stable 多通道。
- 增量更新。
- Windows Authenticode 代码签名（SmartScreen 仍可能提示）。
- Gitee Go；CI 使用 GitHub Actions。
- 更新检查频率设置、代理设置 UI。

## 2. 现状与约束

- 源码仓库：`git@github.com:DesolateYH/jjc-guide.git`，**私有**。
- 版本号：`package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 均为 `0.1.0`。
- 构建：本机 Windows gnullvm + llvm-mingw + NSIS，`tools/build-windows.ps1`。
- 产物：NSIS 安装包、免安装便携目录/zip。
- 无 CI workflow、无 updater 插件、无更新签名密钥。
- 应用悬浮窗：420×620、无边框、置顶、透明，拖动条有字体/折叠/关闭按钮。
- **版本基线**：0.1.0 不含 updater 代码，无法自动更新；用户必须手动安装一次带 updater 的版本（建议 0.1.1），从该版本起才能自动更新。

## 3. 总体架构

```
开发者 push tag v0.1.1
        │
        ▼
GitHub Actions（windows-latest，MSVC）
  ├─ 版本号同步（package.json / tauri.conf.json / Cargo.toml）
  ├─ npm test / verify:quickref
  ├─ tauri build --config tauri.release.conf.json（NSIS + 更新签名）
  ├─ 生成便携 zip（含 portable.marker）
  └─ tools/publish-gitee.mjs
        │  Gitee API v5
        ▼
Gitee 公开仓库 DesolateYH/jjc-guide-releases
  ├─ latest.json（raw，固定地址）
  └─ Release v0.1.1 附件：
       jjc-guide_0.1.1_x64-setup.exe
       jjc-guide_0.1.1_x64-setup.exe.sig
       jjc-guide_0.1.1_portable.zip
        │
        ▼
国内用户 app（只请求 gitee.com）
  ├─ GET .../raw/master/latest.json
  └─ 下载 setup.exe → 校验签名 → 静默安装
```

关键边界：

- GitHub 只负责构建和上传；app 运行时不访问 GitHub。
- Gitee 仓库只放更新文件，不含源码。
- app 内不包含任何 Gitee/GitHub token。
- 更新包签名私钥只在 GitHub Secrets 和开发者本机，不进仓库。

## 4. 更新客户端

### 4.1 依赖与配置

Rust（`src-tauri/Cargo.toml`）：

```toml
tauri-plugin-updater = "2"
tauri-plugin-process = "2"
tauri-plugin-opener = "2"
```

`tauri-plugin-updater` 要求 Rust 1.90+；当前 stable 工具链满足。

前端（`package.json`）：

```json
"@tauri-apps/plugin-updater": "^2",
"@tauri-apps/plugin-process": "^2",
"@tauri-apps/plugin-opener": "^2"
```

`src-tauri/src/lib.rs` 注册插件：

```rust
.setup(|app| {
    #[cfg(desktop)]
    {
        app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
        app.handle().plugin(tauri_plugin_process::init())?;
        app.handle().plugin(tauri_plugin_opener::init())?;
    }
    Ok(())
})
```

`src-tauri/capabilities/default.json` 增加：

```json
"updater:default",
"process:default",
"opener:default"
```

`src-tauri/tauri.conf.json` 增加 updater 配置（公钥在实现时生成后填入）：

```json
{
  "plugins": {
    "updater": {
      "pubkey": "<TAURI UPDATER PUBLIC KEY>",
      "endpoints": [
        "https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json"
      ],
      "windows": { "installMode": "passive" }
    }
  }
}
```

`src-tauri/tauri.release.conf.json`（只用于 CI 发布构建）：

```json
{
  "bundle": {
    "createUpdaterArtifacts": true,
    "targets": ["nsis"]
  }
}
```

本机 `npm run build` 不加载该配置，因此不需要签名私钥也能构建；CI 使用 `--config src-tauri/tauri.release.conf.json` 生成签名更新包。

### 4.2 便携版判断

`tools/build-windows.ps1` 在 `dist-portable/jjc-guide/` 写入空文件 `portable.marker`；CI 生成便携 zip 时同样写入。NSIS 安装版不会带这个文件。

Rust 增加命令（并在 `invoke_handler` 中注册）：

```rust
#[tauri::command]
fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("portable.marker").exists()))
        .unwrap_or(false)
}
```

前端启动时调用 `invoke<boolean>("is_portable")`。

### 4.3 更新 UI

拖动条按钮区新增一个默认隐藏的按钮：

```html
<button id="update" class="collapse-btn update-btn" type="button" hidden
        title="发现新版本" aria-label="发现新版本">↑</button>
```

`.overlay-body` 顶部、`#picker` 之前新增更新面板：

```html
<div id="update-panel" class="update-panel" hidden aria-live="polite"></div>
```

面板状态：

| 状态 | 显示 | 操作 |
|---|---|---|
| `available` | 新版本号 + 更新说明 | 下载更新 / 稍后 |
| `downloading` | 进度条 + 百分比 | — |
| `ready` | 下载完成，重启后安装 | 立即重启 / 稍后 |
| `installing` | 正在安装，请稍候 | — |
| `portable` | 新版本号，便携版请手动下载 | 打开下载页 / 稍后 |
| `error` | 下载/安装失败原因 | 重试 / 关闭 |

交互规则：

- 启动后延迟约 10 秒检查一次；**启动检查失败只写 `console.warn`，不显示错误面板**。
  只有用户主动点击「下载更新」后的下载/安装失败才进入 `error` 状态。
- 只有用户点击顶栏更新按钮才展开面板。
- 「稍后」只隐藏面板和按钮，不改变状态；下次启动重新检查。
- **下载和安装分开**：先调用 `update.download()` 显示进度；下载完成后进入
  `ready`，用户点击「立即重启」才调用
  `update.install({ restartAfterInstall: true })`。
  这样不会在用户没确认时开始安装。Windows 上 `install()` 启动安装器后 app
  会退出，由安装器负责重启；`relaunch()` 只作为非 Windows/兜底。
- 面板不抢焦点、不改变窗口大小、不阻塞现有选择器和攻略渲染。
- 便携版不进入下载/安装流程；「打开下载页」用 `openUrl` 打开
  `https://gitee.com/DesolateYH/jjc-guide-releases/releases/latest`。

### 4.4 前端模块

新增 `src/update.ts`：

```ts
export type UpdateUiState =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "portable"
  | "error";

export async function initAutoUpdate(): Promise<void>;
```

职责：

- 查询并绑定 `#update` / `#update-panel`。
- 延迟调用 `check()`（`@tauri-apps/plugin-updater`）。
- 维护状态机、进度百分比、错误信息。
- 安装版调用 `update.download(callback)`，监听 `Started` / `Progress` / `Finished`；
  下载完成进入 `ready`，用户确认后调用
  `update.install({ restartAfterInstall: true })`。Windows 上 install 后 app
  退出，安装器重启；`relaunch()` 仅作兜底。
- 失败时保留可重试状态。
- 在非 Tauri 环境（例如 Vite 预览页，使用 `isTauri()` 或
  `window.__TAURI_INTERNALS__` 判断）直接返回，不抛错。

`src/main.ts` 在现有初始化之后调用 `void initAutoUpdate()`。

## 5. 发布流水线

### 5.1 版本号同步

新增 `tools/set-version.mjs`：

- 输入：tag（如 `v0.1.1`）或显式版本号。
- 去掉前导 `v`，校验 SemVer。
- 更新：
  - `package.json` 的 `version`
  - `src-tauri/tauri.conf.json` 的 `version`
  - `src-tauri/Cargo.toml` 中 `[package]` 的 `version`
- 不手工改 `Cargo.lock`；`cargo build` 会同步。
- 已有版本号相同则幂等。

### 5.2 GitHub Actions

新增 `.github/workflows/release.yml`：

- 触发：`push` tag `v*`；`workflow_dispatch`（带 `dry_run` 布尔输入）。
- Runner：`windows-latest`。
- 工具链：使用 MSVC（`stable-x86_64-pc-windows-msvc`），通过
  `RUSTUP_TOOLCHAIN` 覆盖仓库里的 `rust-toolchain.toml`（该文件固定 gnullvm，
  只适用于本机构建）。
- 并发：`concurrency: { group: release, cancel-in-progress: false }`。
- 步骤：
  1. checkout。
  2. setup Node 22。
  3. 安装 Rust stable MSVC。
  4. `npm ci`。
  5. `node tools/set-version.mjs $env:GITHUB_REF_NAME`。
  6. `npm test`、`npm run verify:quickref`。
  7. `npx tauri build --bundles nsis --config src-tauri/tauri.release.conf.json`，
     环境变量：
     - `TAURI_SIGNING_PRIVATE_KEY`
     - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
  8. 生成便携目录/zip（复制 exe、`WebView2Loader.dll`、`data/`、`README.txt`、
     `portable.marker`）。
  9. `node tools/publish-gitee.mjs`，环境变量：
     - `GITEE_TOKEN`
     - `GITEE_OWNER=DesolateYH`
     - `GITEE_REPO=jjc-guide-releases`
     - `VERSION` / `NOTES`
  - `dry_run=true` 时只执行到第 8 步，不创建 Release、不改 `latest.json`。
- 更新说明（`NOTES`）：优先读取仓库根目录的 `release-notes.md`；不存在时用
  `Release <version>`。
- 失败时不发布 `latest.json`；已上传的 Release 保留为可手动删除的残留。

### 5.3 Tauri 更新产物

`createUpdaterArtifacts: true`（非 `v1Compatible`）在 Windows NSIS 下产出：

```
jjc-guide_<version>_x64-setup.exe
jjc-guide_<version>_x64-setup.exe.sig
```

`latest.json` 的 `platforms.windows-x86_64.url` 指向 `-setup.exe`，
`signature` 是 `.exe.sig` 文件的**内容**（不是路径）。

### 5.4 Gitee 发布脚本

新增 `tools/publish-gitee.mjs`，使用 Gitee API v5：

1. `POST /repos/{owner}/{repo}/releases`
   - form：`access_token`、`tag_name`、`name`、`body`、`target_commitish=master`
   - 已存在同 tag 时复用/更新。
2. `POST /repos/{owner}/{repo}/releases/{release_id}/attach_files`
   - multipart：`access_token`、`file`
   - 上传 `-setup.exe`、`-setup.exe.sig`、便携 zip。
3. `GET /repos/{owner}/{repo}/contents/latest.json` 取当前 `sha`（404 则新建）。
4. `PUT /repos/{owner}/{repo}/contents/latest.json`
   - `access_token`、`content`（base64）、`message`、`sha`
5. 使用上传返回的 `browser_download_url` 写入 `latest.json`；
   不手工拼 URL。

`latest.json` 格式：

```json
{
  "version": "0.1.1",
  "notes": "更新说明",
  "pub_date": "2026-11-23T12:00:00Z",
  "platforms": {
    "windows-x86_64": {
      "signature": "<contents of .exe.sig>",
      "url": "https://gitee.com/DesolateYH/jjc-guide-releases/releases/download/v0.1.1/jjc-guide_0.1.1_x64-setup.exe"
    }
  }
}
```

### 5.5 前置条件

- Gitee 账号创建公开仓库 `DesolateYH/jjc-guide-releases`，初始化 `master` 分支
  和 `README.md`（`latest.json` 可由脚本创建）。
- Gitee 私人令牌（`projects` 权限）存入 GitHub Secrets：`GITEE_TOKEN`。
- 第一次发布后，用未登录的 `curl` 验证 `browser_download_url` 可匿名下载；
  若返回 401/403，改用公开仓库 raw 路径，并同步修改 `publish-gitee.mjs`。
- 生成 Tauri 更新签名密钥：
  `npx tauri signer generate -w <本机路径>/jjc-guide-updater.key`
  - 公钥写入 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`。
  - 私钥内容和密码存入 GitHub Secrets：
    `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。
  - 私钥不进仓库；开发者必须备份，丢失后旧客户端无法验证新更新。

## 6. 安全与失败处理

- **更新签名**：Tauri updater 校验 `.exe.sig`；签名不匹配时拒绝安装并显示错误。
- **Gitee token**：只在 CI 使用，不进 app；令牌泄露可撤销重发。
- **版本降级**：Tauri 按 SemVer 比较，不自动降级；坏版本通过发布更高版本修复。
- **离线/Gitee 不可达**：检查失败静默处理，当前版本继续可用。
- **下载中断**：显示失败和重试；不留下半安装状态（Tauri updater 负责）。
- **Gitee raw 缓存**：`latest.json` 可能有几分钟 CDN 缓存；接受该延迟。
- **Gitee Release 附件匿名下载**：实现时先用真实 Release 验证；若被限制，
  回退为把安装包放在公开仓库 raw 路径，并同步修改 `publish-gitee.mjs`。
- **GitHub Actions 上传 Gitee 失败**：CI 失败，不更新 `latest.json`；
  可改用本地 `publish-gitee.mjs` 补传。
- **安装权限**：NSIS 使用 `passive` 模式；如需提权由安装器处理，app 不主动提权。

## 7. 测试策略

### 单元测试

- `tools/set-version.mjs` 的版本解析/替换（幂等、非法 tag、三文件同步）。
- `tools/lib/latest-json.mjs` 的 `latest.json` 生成（必填字段、SemVer、
  平台键、签名内容）。
- `tools/lib/gitee.mjs` 的 API 路径/表单构造（不真实请求）。
- `src/update-state.ts`（如抽出纯状态转换）：可用/下载中/完成/失败/
  便携版分支。

### 本地端到端

- 构建两个版本（如 0.1.1 和 0.1.2），用本地 HTTP 服务提供 `latest.json`
  和签名安装包。
- 测试构建通过 `--config` 覆盖 updater 配置：
  `endpoints: ["http://localhost:<port>/latest.json"]`、
  `dangerousInsecureTransportProtocol: true`；仅用于测试构建，不进主配置。
- 用测试签名密钥构建两个版本；验证：检查到新版本 → 下载进度 →
  用户确认安装 → 重启后版本号变化。
- 验证：服务不可达、签名错误、用户点「稍后」三条路径。

### Gitee 真实端到端

1. 发布 0.1.1（含 updater），手动安装一次。
2. 发布 0.1.2。
3. 打开 0.1.1，确认顶栏出现更新提示，完成下载/安装/重启。
4. 确认便携版只显示下载入口，不自动替换文件。

### 回归

- `npm test`、`npm run verify:quickref`、`npx tsc --noEmit`、`npm run build:frontend`。
- 现有悬浮窗、热键、识别、快捷参考不受影响。

## 8. 上线顺序

1. 提交当前未提交的 CD 补丁（单独提交）。
2. 实现 updater 插件、`src/update.ts`、UI、Rust `is_portable`。
3. 实现 `set-version` / `publish-gitee` / `latest.json` 生成与测试。
4. 生成签名密钥，填公钥；把私钥/密码加入 GitHub Secrets。
5. 创建 Gitee 公开仓库，加入 `GITEE_TOKEN`。
6. 添加 GitHub Actions workflow；用 `workflow_dispatch` 做一次不上传
   的 dry run（或发到测试 tag）。
7. 发布 0.1.1；手动安装。
8. 发布 0.1.2；验证自动更新。

## 9. 风险与限制

| 风险 | 缓解 |
|---|---|
| 0.1.0 用户无法自动更新 | 手动安装一次 0.1.1；文档说明 |
| 签名私钥丢失 | 本机离线备份；丢失后只能重新安装 |
| Gitee 附件匿名下载受限 | 实测；回退 raw 托管 |
| GitHub Actions 上传 Gitee 失败 | 保留本地 `publish-gitee.mjs` 补传 |
| Gitee 服务不可用 | 检查失败静默；不影响当前版本 |
| 便携版被误装成安装版 | `portable.marker` + 前端跳过下载/安装流程 |
| 更新面板遮挡游戏 | 只在用户点击后展开；不自动弹窗 |
| 新版本引入回归 | 发布前跑测试；保留上一版安装包；必要时发修复版 |

## 10. 决策记录

- 更新源：Gitee 公开仓库 `DesolateYH/jjc-guide-releases`，源码继续私有。
- CI：GitHub Actions（Windows/MSVC）构建，Gitee API 上传；不用 Gitee Go。
- 更新范围：只做 NSIS 安装版自动更新；便携版只提示 + 打开下载页。
- 交互：启动后静默检查，顶栏提示，用户确认后下载/安装；不强制重启。
- 签名：Tauri updater 签名密钥；公钥入库，私钥进 Secrets。
- 不做：beta 通道、增量更新、便携自动替换、Authenticode 签名。

## 11. 参考

- Tauri v2 Updater: https://v2.tauri.app/plugin/updater/
- Gitee OpenAPI v5: https://gitee.com/api/v5/swagger_doc
- Gitee Release 附件 API：`/repos/{owner}/{repo}/releases/{release_id}/attach_files`
- Gitee 文件内容 API：`/repos/{owner}/{repo}/contents/{path}`
