# 自动更新 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 为 NSIS 安装版加入基于 Tauri updater 的自动更新：GitHub Actions 构建并签名，Gitee 公开仓库托管 `latest.json` 和安装包，国内 app 只从 Gitee 拉更新；便携版只提示 + 打开下载页。

**Architecture:** 客户端注册 `tauri-plugin-updater` / `process` / `opener`，启动 10 秒后静默检查 Gitee raw `latest.json`，发现新版本时在悬浮窗顶栏提示，下载和安装由用户确认。发布侧用 GitHub Actions（Windows/MSVC）构建 NSIS + `.sig`，再用 Gitee API 创建 Release、上传附件、更新 `latest.json`。源码保持 GitHub 私有，Gitee 仓库只放更新文件。

**Tech Stack:** Tauri 2、Rust、TypeScript、Vite、Node 22+、GitHub Actions、Gitee OpenAPI v5、NSIS。

**Spec:** `docs/superpowers/specs/2026-11-23-auto-update-design.md`

## Global Constraints

- 只做 **NSIS 安装版**自动更新；便携版只显示提示和下载入口，不替换文件。
- 更新源固定为 `https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json`。
- Gitee 公开仓库：`DesolateYH/jjc-guide-releases`；源码仓库继续私有。
- app 内不得包含任何 Gitee/GitHub token。
- 更新签名私钥、Gitee token 只能出现在本机安全位置或 GitHub Secrets，绝不提交。
- `createUpdaterArtifacts: true` 只放在 `src-tauri/tauri.release.conf.json`；本机普通构建不要求签名私钥。
- 本机构建继续使用 gnullvm；CI 使用 MSVC，二者不要互相污染工具链。
- Rust 1.90+；Node 22+；Tauri CLI 2.x。
- 现有 `npm test` 使用 Node 内置测试运行器和 TypeScript 类型剥离，不引入新测试框架。
- 0.1.0 不含 updater，必须手动安装一次 0.1.1；从 0.1.1 起自动更新生效。

---

### Task 0: 提交上一轮 CD 补丁

**Files:**
- Modify: `data/quickref.json`
- Modify: `docs/skill-descriptions.md`
- Modify: `package.json`
- Modify: `src/skill-chips.ts`
- Modify: `tests/skill-chips.test.mjs`
- Modify: `tools/verify-quickref.mjs`
- Create: `tests/skill-cd.test.mjs`
- Create: `tools/build-skill-cds.mjs`
- Create: `tools/lib/skill-cd.mjs`

**Interfaces:**
- Consumes: 上一轮已实现的 CD 显示/补齐逻辑（已完成并验证）。
- Produces: 干净的基线，后续自动更新提交不会混入 CD 改动。

- [ ] **Step 1: 确认工作区只有预期改动**

Run: `git status --short`

Expected: 只有上述 CD 文件；`bilibili-*.js` 仍为未跟踪且不提交。

- [ ] **Step 2: 跑一遍已有验证**

Run:
```powershell
npm test
npm run verify:quickref
npx tsc --noEmit
```

Expected: 31/31 tests pass，自检通过，tsc 通过。

- [ ] **Step 3: 提交（不包含 bilibili 文件）**

Run:
```powershell
git add data/quickref.json docs/skill-descriptions.md package.json src/skill-chips.ts tests/skill-chips.test.mjs tools/verify-quickref.mjs tests/skill-cd.test.mjs tools/build-skill-cds.mjs tools/lib/skill-cd.mjs
git commit -m "feat: show cooldowns next to skill icons" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

Expected: commit 成功，`git status` 只剩 bilibili 未跟踪文件。

---

### Task 1: 版本号同步工具

**Files:**
- Create: `tools/lib/version.mjs`
- Create: `tools/set-version.mjs`
- Test: `tests/version.test.mjs`

**Interfaces:**
- Consumes: 无。
- Produces:
  - `normalizeVersion(input: string): string`
  - `replaceJsonVersion(text: string, version: string): string`
  - `replaceCargoVersion(text: string, version: string): string`
  - CLI: `node tools/set-version.mjs v0.1.1`

- [ ] **Step 1: 写失败测试**

Create `tests/version.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import {
  normalizeVersion,
  replaceCargoVersion,
  replaceJsonVersion,
} from "../tools/lib/version.mjs";

test("normalizeVersion 接受带 v 的 SemVer", () => {
  assert.equal(normalizeVersion("v0.1.1"), "0.1.1");
  assert.equal(normalizeVersion(" 0.2.0 "), "0.2.0");
});

test("normalizeVersion 拒绝非法版本", () => {
  assert.throws(() => normalizeVersion("v0.1"), /非法版本号/);
  assert.throws(() => normalizeVersion("release-1"), /非法版本号/);
});

test("replaceJsonVersion 只改 version", () => {
  const input = JSON.stringify({ name: "jjc-guide", version: "0.1.0" }, null, 2) + "\n";
  const output = replaceJsonVersion(input, "0.2.0");
  assert.deepEqual(JSON.parse(output), { name: "jjc-guide", version: "0.2.0" });
});

test("replaceCargoVersion 只改 [package] 的 version", () => {
  const input = [
    "[package]",
    'name = "jjc-guide"',
    'version = "0.1.0"',
    'edition = "2021"',
    "",
    "[dependencies]",
    'serde = { version = "1", features = ["derive"] }',
  ].join("\n");

  const output = replaceCargoVersion(input, "0.2.0");
  assert.match(output, /\[package\][\s\S]*version = "0\.2\.0"/);
  assert.match(output, /serde = \{ version = "1"/);
  assert.doesNotMatch(output, /\[package\][\s\S]*version = "0\.1\.0"/);
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/version.test.mjs`

Expected: FAIL，`Cannot find module .../tools/lib/version.mjs`。

- [ ] **Step 3: 实现 `tools/lib/version.mjs`**

```js
const SEMVER =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

export function normalizeVersion(input) {
  const value = String(input ?? "").trim().replace(/^v/i, "");
  if (!SEMVER.test(value)) {
    throw new Error(`非法版本号: ${input}`);
  }
  return value;
}

export function replaceJsonVersion(text, version) {
  const data = JSON.parse(text);
  data.version = version;
  return JSON.stringify(data, null, 2) + "\n";
}

export function replaceCargoVersion(text, version) {
  let inPackage = false;
  let replaced = false;
  const lines = text.split(/\r?\n/).map((line) => {
    if (/^\s*\[package\]\s*$/.test(line)) {
      inPackage = true;
      return line;
    }
    if (/^\s*\[.+\]\s*$/.test(line)) {
      inPackage = false;
      return line;
    }
    if (inPackage && /^\s*version\s*=\s*"[^"]*"\s*$/.test(line)) {
      replaced = true;
      return `version = "${version}"`;
    }
    return line;
  });

  if (!replaced) {
    throw new Error("Cargo.toml 中未找到 [package] version");
  }
  return lines.join("\n");
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/version.test.mjs`

Expected: PASS（4 tests）。

- [ ] **Step 5: 实现 CLI `tools/set-version.mjs`**

```js
import { readFileSync, writeFileSync } from "node:fs";
import {
  normalizeVersion,
  replaceCargoVersion,
  replaceJsonVersion,
} from "./lib/version.mjs";

const input = process.argv[2] || process.env.GITHUB_REF_NAME;
if (!input) {
  console.error("用法: node tools/set-version.mjs v0.1.1");
  process.exitCode = 1;
} else {
  const version = normalizeVersion(input);
  const targets = [
    ["../package.json", replaceJsonVersion],
    ["../src-tauri/tauri.conf.json", replaceJsonVersion],
    ["../src-tauri/Cargo.toml", replaceCargoVersion],
  ];

  for (const [relativePath, replacer] of targets) {
    const file = new URL(relativePath, import.meta.url);
    writeFileSync(file, replacer(readFileSync(file, "utf8"), version));
    console.log(`${relativePath.replace("../", "")} -> ${version}`);
  }
}
```

- [ ] **Step 6: 验证幂等**

Run:
```powershell
node tools/set-version.mjs v0.1.0
node tools/set-version.mjs v0.1.0
git diff --stat
```

Expected: 两次都没有实际改动（除可能已存在的 CD 改动）。

- [ ] **Step 7: 提交**

```powershell
git add tools/lib/version.mjs tools/set-version.mjs tests/version.test.mjs
git commit -m "feat: add release version sync tool" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 2: latest.json 生成器

**Files:**
- Create: `tools/lib/latest-json.mjs`
- Test: `tests/latest-json.test.mjs`

**Interfaces:**
- Consumes: 无。
- Produces: `buildLatestJson({ version, notes?, pubDate?, signature, url, target? }): object`

- [ ] **Step 1: 写失败测试**

Create `tests/latest-json.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import { buildLatestJson } from "../tools/lib/latest-json.mjs";

test("生成 Tauri v2 latest.json 结构", () => {
  const result = buildLatestJson({
    version: "0.1.1",
    notes: "修复若干问题",
    pubDate: "2026-11-23T12:00:00Z",
    signature: "sig-content",
    url: "https://gitee.com/x/y/releases/download/v0.1.1/app-setup.exe",
  });

  assert.deepEqual(result, {
    version: "0.1.1",
    notes: "修复若干问题",
    pub_date: "2026-11-23T12:00:00Z",
    platforms: {
      "windows-x86_64": {
        signature: "sig-content",
        url: "https://gitee.com/x/y/releases/download/v0.1.1/app-setup.exe",
      },
    },
  });
});

test("缺少签名或 URL 时抛错", () => {
  assert.throws(() => buildLatestJson({ version: "0.1.1", url: "https://x" }), /signature/);
  assert.throws(() => buildLatestJson({ version: "0.1.1", signature: "s" }), /url/);
});

test("签名内容会去掉首尾空白", () => {
  const result = buildLatestJson({
    version: "0.1.1",
    signature: "  sig  \n",
    url: "https://x",
  });
  assert.equal(result.platforms["windows-x86_64"].signature, "sig");
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/latest-json.test.mjs`

Expected: FAIL，模块不存在。

- [ ] **Step 3: 实现**

```js
export function buildLatestJson({
  version,
  notes = "",
  pubDate = new Date().toISOString(),
  signature,
  url,
  target = "windows-x86_64",
}) {
  if (!version) throw new Error("version is required");
  if (!signature) throw new Error("signature is required");
  if (!url) throw new Error("url is required");

  return {
    version,
    notes,
    pub_date: pubDate,
    platforms: {
      [target]: {
        signature: String(signature).trim(),
        url,
      },
    },
  };
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/latest-json.test.mjs`

Expected: PASS（3 tests）。

- [ ] **Step 5: 提交**

```powershell
git add tools/lib/latest-json.mjs tests/latest-json.test.mjs
git commit -m "feat: add updater manifest builder" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 3: Gitee API 辅助函数

**Files:**
- Create: `tools/lib/gitee.mjs`
- Test: `tests/gitee.test.mjs`

**Interfaces:**
- Consumes: 无。
- Produces:
  - `releaseUrl(owner, repo): string`
  - `releaseByTagUrl(owner, repo, tag): string`
  - `attachFilesUrl(owner, repo, releaseId): string`
  - `attachFileUrl(owner, repo, releaseId, fileId): string`
  - `contentsUrl(owner, repo, path): string`
  - `makeReleaseForm({ token, tag, name, body, target }): FormData`
  - `makeReleaseUpdateForm({ token, tag, name, body }): FormData`
  - `makeUploadForm({ token, file, filename }): FormData`
  - `makeContentPayload({ token, content, message, sha }): object`
  - `pickDownloadUrl(asset): string`

- [ ] **Step 1: 写失败测试**

Create `tests/gitee.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import {
  attachFileUrl,
  attachFilesUrl,
  contentsUrl,
  makeContentPayload,
  makeReleaseForm,
  makeReleaseUpdateForm,
  makeUploadForm,
  pickDownloadUrl,
  releaseByTagUrl,
  releaseUrl,
} from "../tools/lib/gitee.mjs";

test("拼出 Gitee API v5 路径", () => {
  assert.equal(
    releaseUrl("DesolateYH", "jjc-guide-releases"),
    "https://gitee.com/api/v5/repos/DesolateYH/jjc-guide-releases/releases"
  );
  assert.equal(
    releaseByTagUrl("a", "b", "v0.1.1"),
    "https://gitee.com/api/v5/repos/a/b/releases/tags/v0.1.1"
  );
  assert.equal(
    attachFilesUrl("a", "b", 12),
    "https://gitee.com/api/v5/repos/a/b/releases/12/attach_files"
  );
  assert.equal(
    attachFileUrl("a", "b", 12, 34),
    "https://gitee.com/api/v5/repos/a/b/releases/12/attach_files/34"
  );
  assert.equal(
    contentsUrl("a", "b", "latest.json"),
    "https://gitee.com/api/v5/repos/a/b/contents/latest.json"
  );
});

test("Release 表单包含必需字段", () => {
  const form = makeReleaseForm({
    token: "t",
    tag: "v0.1.1",
    name: "v0.1.1",
    body: "notes",
    target: "master",
  });
  assert.equal(form.get("access_token"), "t");
  assert.equal(form.get("tag_name"), "v0.1.1");
  assert.equal(form.get("name"), "v0.1.1");
  assert.equal(form.get("body"), "notes");
  assert.equal(form.get("target_commitish"), "master");
});

test("更新 Release 的表单不带 target_commitish", () => {
  const form = makeReleaseUpdateForm({
    token: "t",
    tag: "v0.1.1",
    name: "v0.1.1",
    body: "notes",
  });
  assert.equal(form.get("tag_name"), "v0.1.1");
  assert.equal(form.get("target_commitish"), null);
});

test("上传表单包含文件和 token", () => {
  const form = makeUploadForm({
    token: "t",
    file: new Blob(["hello"]),
    filename: "a.exe",
  });
  assert.equal(form.get("access_token"), "t");
  assert.equal(form.get("file").name, "a.exe");
});

test("latest.json 内容按 base64 提交，带 sha 时保留 sha", () => {
  const noSha = makeContentPayload({
    token: "t",
    content: "{\"version\":\"0.1.1\"}\n",
    message: "release",
  });
  assert.equal(noSha.access_token, "t");
  assert.equal(
    Buffer.from(noSha.content, "base64").toString("utf8"),
    "{\"version\":\"0.1.1\"}\n"
  );
  assert.equal("sha" in noSha, false);

  const withSha = makeContentPayload({
    token: "t",
    content: "x",
    message: "release",
    sha: "abc",
  });
  assert.equal(withSha.sha, "abc");
});

test("上传响应缺少下载地址时抛错", () => {
  assert.throws(() => pickDownloadUrl({}), /browser_download_url/);
  assert.equal(
    pickDownloadUrl({ browser_download_url: "https://gitee.com/x" }),
    "https://gitee.com/x"
  );
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/gitee.test.mjs`

Expected: FAIL，模块不存在。

- [ ] **Step 3: 实现 `tools/lib/gitee.mjs`**

```js
export const GITEE_API = "https://gitee.com/api/v5";

export function releaseUrl(owner, repo) {
  return `${GITEE_API}/repos/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/releases`;
}

export function releaseByTagUrl(owner, repo, tag) {
  return `${releaseUrl(owner, repo)}/tags/${encodeURIComponent(tag)}`;
}

export function attachFilesUrl(owner, repo, releaseId) {
  return `${releaseUrl(owner, repo)}/${releaseId}/attach_files`;
}

export function attachFileUrl(owner, repo, releaseId, fileId) {
  return `${attachFilesUrl(owner, repo, releaseId)}/${fileId}`;
}

export function contentsUrl(owner, repo, path) {
  const encoded = String(path)
    .split("/")
    .map((part) => encodeURIComponent(part))
    .join("/");
  return `${GITEE_API}/repos/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}/contents/${encoded}`;
}

export function makeReleaseForm({ token, tag, name, body, target = "master" }) {
  const form = new FormData();
  form.set("access_token", token);
  form.set("tag_name", tag);
  form.set("name", name);
  form.set("body", body);
  form.set("target_commitish", target);
  return form;
}

export function makeReleaseUpdateForm({ token, tag, name, body }) {
  const form = new FormData();
  form.set("access_token", token);
  form.set("tag_name", tag);
  form.set("name", name);
  form.set("body", body);
  return form;
}

export function makeUploadForm({ token, file, filename }) {
  const form = new FormData();
  form.set("access_token", token);
  form.set("file", file, filename);
  return form;
}

export function makeContentPayload({ token, content, message, sha }) {
  const payload = {
    access_token: token,
    content: Buffer.from(content).toString("base64"),
    message,
  };
  if (sha) payload.sha = sha;
  return payload;
}

export function pickDownloadUrl(asset) {
  const url = asset?.browser_download_url;
  if (typeof url !== "string" || !url) {
    throw new Error("Gitee 上传响应缺少 browser_download_url");
  }
  return url;
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/gitee.test.mjs`

Expected: PASS（6 tests）。

- [ ] **Step 5: 提交**

```powershell
git add tools/lib/gitee.mjs tests/gitee.test.mjs
git commit -m "feat: add Gitee release API helpers" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 4: Gitee 发布脚本

**Files:**
- Create: `tools/lib/publish-gitee.mjs`
- Create: `tools/publish-gitee.mjs`
- Test: `tests/publish-gitee.test.mjs`

**Interfaces:**
- Consumes: Task 1 `normalizeVersion`、Task 2 `buildLatestJson`、Task 3 Gitee helpers。
- Produces: `publishRelease(options): Promise<{ release, latest }>`；CLI 读取环境变量并调用它。

- [ ] **Step 1: 写失败测试**

Create `tests/publish-gitee.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { publishRelease } from "../tools/lib/publish-gitee.mjs";

function response(json, ok = true, status = 200) {
  return {
    ok,
    status,
    json: async () => json,
    text: async () => JSON.stringify(json),
  };
}

test("创建 Release、上传附件并更新 latest.json", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-publish-"));
  const setup = join(dir, "jjc-guide_0.1.1_x64-setup.exe");
  const sig = `${setup}.sig`;
  const portable = join(dir, "jjc-guide_0.1.1_portable.zip");
  writeFileSync(setup, "exe");
  writeFileSync(sig, "signature\n");
  writeFileSync(portable, "zip");

  const calls = [];
  const fetchImpl = async (url, init = {}) => {
    calls.push({ url, method: init.method || "GET", body: init.body });
    if (url.endsWith("/releases/tags/v0.1.1")) return response({}, false, 404);
    if (url.endsWith("/releases") && init.method === "POST") return response({ id: 7 });
    if (url.includes("/releases/7/attach_files") && init.method === "GET") {
      return response([]);
    }
    if (url.includes("/releases/7/attach_files") && init.method === "POST") {
      return response({
        browser_download_url:
          "https://gitee.com/DesolateYH/jjc-guide-releases/releases/download/v0.1.1/file",
      });
    }
    if (url.includes("/contents/latest.json") && init.method === "GET") {
      return response({}, false, 404);
    }
    if (url.includes("/contents/latest.json") && init.method === "PUT") {
      return response({});
    }
    throw new Error(`unexpected request: ${init.method || "GET"} ${url}`);
  };

  const result = await publishRelease({
    fetchImpl,
    token: "token",
    owner: "DesolateYH",
    repo: "jjc-guide-releases",
    version: "v0.1.1",
    notes: "notes",
    setupPath: setup,
    sigPath: sig,
    portablePath: portable,
  });

  assert.equal(result.latest.version, "0.1.1");
  assert.equal(result.latest.platforms["windows-x86_64"].signature, "signature");
  assert.equal(
    result.latest.platforms["windows-x86_64"].url,
    "https://gitee.com/DesolateYH/jjc-guide-releases/releases/download/v0.1.1/file"
  );

  const put = calls.find((call) => call.method === "PUT");
  const body = JSON.parse(put.body);
  const content = Buffer.from(body.content, "base64").toString("utf8");
  assert.match(content, /"version": "0\.1\.1"/);
  assert.equal(body.access_token, "token");

  rmSync(dir, { recursive: true, force: true });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/publish-gitee.test.mjs`

Expected: FAIL，模块不存在。

- [ ] **Step 3: 实现 `tools/lib/publish-gitee.mjs`**

```js
import { readFileSync } from "node:fs";
import { basename } from "node:path";
import { normalizeVersion } from "./version.mjs";
import { buildLatestJson } from "./latest-json.mjs";
import {
  attachFileUrl,
  attachFilesUrl,
  contentsUrl,
  makeContentPayload,
  makeReleaseForm,
  makeReleaseUpdateForm,
  makeUploadForm,
  pickDownloadUrl,
  releaseByTagUrl,
  releaseUrl,
} from "./gitee.mjs";

async function expectJson(res, label) {
  if (!res.ok) {
    throw new Error(`${label} HTTP ${res.status}: ${await res.text()}`);
  }
  return res.json();
}

async function findRelease(fetchImpl, owner, repo, tag) {
  const res = await fetchImpl(releaseByTagUrl(owner, repo, tag));
  return res.ok ? res.json() : null;
}

async function listAttachments(fetchImpl, token, owner, repo, releaseId) {
  const url = `${attachFilesUrl(owner, repo, releaseId)}?access_token=${encodeURIComponent(token)}`;
  const res = await fetchImpl(url);
  return res.ok ? res.json() : [];
}

async function uploadAsset(fetchImpl, token, owner, repo, releaseId, filePath) {
  const form = makeUploadForm({
    token,
    file: new Blob([readFileSync(filePath)]),
    filename: basename(filePath),
  });
  const res = await fetchImpl(attachFilesUrl(owner, repo, releaseId), {
    method: "POST",
    body: form,
  });
  const data = await expectJson(res, `upload ${basename(filePath)}`);
  return pickDownloadUrl(Array.isArray(data) ? data[0] : data);
}

async function upsertLatestJson(fetchImpl, token, owner, repo, latest) {
  const base = contentsUrl(owner, repo, "latest.json");
  const getRes = await fetchImpl(`${base}?access_token=${encodeURIComponent(token)}`);
  const sha = getRes.ok ? (await getRes.json()).sha : undefined;
  const payload = makeContentPayload({
    token,
    content: JSON.stringify(latest, null, 2) + "\n",
    message: `release ${latest.version}`,
    sha,
  });
  const res = await fetchImpl(base, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  return expectJson(res, "update latest.json");
}

export async function publishRelease({
  fetchImpl = fetch,
  token,
  owner,
  repo,
  version,
  notes = "",
  setupPath,
  sigPath,
  portablePath,
  target = "master",
}) {
  const normalized = normalizeVersion(version);
  const tag = `v${normalized}`;
  let release = await findRelease(fetchImpl, owner, repo, tag);

  if (!release) {
    const res = await fetchImpl(releaseUrl(owner, repo), {
      method: "POST",
      body: makeReleaseForm({ token, tag, name: tag, body: notes, target }),
    });
    release = await expectJson(res, "create release");
  } else {
    await fetchImpl(`${releaseUrl(owner, repo)}/${release.id}`, {
      method: "PATCH",
      body: makeReleaseUpdateForm({ token, tag, name: tag, body: notes }),
    });
  }

  const wanted = new Set([basename(setupPath), basename(sigPath), basename(portablePath)]);
  for (const file of await listAttachments(fetchImpl, token, owner, repo, release.id)) {
    if (wanted.has(file.name)) {
      const url = `${attachFileUrl(owner, repo, release.id, file.id)}?access_token=${encodeURIComponent(token)}`;
      await fetchImpl(url, { method: "DELETE" });
    }
  }

  const setupUrl = await uploadAsset(fetchImpl, token, owner, repo, release.id, setupPath);
  await uploadAsset(fetchImpl, token, owner, repo, release.id, sigPath);
  await uploadAsset(fetchImpl, token, owner, repo, release.id, portablePath);

  const latest = buildLatestJson({
    version: normalized,
    notes,
    signature: readFileSync(sigPath, "utf8"),
    url: setupUrl,
  });
  await upsertLatestJson(fetchImpl, token, owner, repo, latest);

  return { release, latest };
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/publish-gitee.test.mjs`

Expected: PASS。

- [ ] **Step 5: 实现 CLI `tools/publish-gitee.mjs`**

```js
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { normalizeVersion } from "./lib/version.mjs";
import { publishRelease } from "./lib/publish-gitee.mjs";

function findSetup(artifactsDir, version) {
  const files = readdirSync(artifactsDir);
  const match =
    files.find((name) => name.endsWith("_x64-setup.exe") && name.includes(version)) ??
    files.find((name) => name.endsWith("_x64-setup.exe"));
  if (!match) throw new Error(`未找到安装包: ${artifactsDir}`);
  return join(artifactsDir, match);
}

async function main() {
  const token = process.env.GITEE_TOKEN;
  const owner = process.env.GITEE_OWNER || "DesolateYH";
  const repo = process.env.GITEE_REPO || "jjc-guide-releases";
  const version = normalizeVersion(
    process.env.VERSION || process.env.GITHUB_REF_NAME || ""
  );
  const artifactsDir =
    process.env.ARTIFACTS_DIR || "src-tauri/target/release/bundle/nsis";
  const setupPath = findSetup(artifactsDir, version);
  const sigPath = `${setupPath}.sig`;
  const portablePath =
    process.env.PORTABLE_ZIP || `dist-portable/jjc-guide_${version}_portable.zip`;
  const notesUrl = new URL("../release-notes.md", import.meta.url);
  const notes = existsSync(notesUrl)
    ? readFileSync(notesUrl, "utf8").trim()
    : `Release ${version}`;

  if (!token) throw new Error("缺少 GITEE_TOKEN");
  for (const path of [setupPath, sigPath, portablePath]) {
    if (!existsSync(path)) throw new Error(`缺少发布文件: ${path}`);
  }

  const { latest } = await publishRelease({
    token,
    owner,
    repo,
    version,
    notes,
    setupPath,
    sigPath,
    portablePath,
  });

  console.log(`Published ${latest.version}`);
  console.log(latest.platforms["windows-x86_64"].url);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
```

- [ ] **Step 6: 运行全部测试**

Run: `node --disable-warning=ExperimentalWarning --test tests/version.test.mjs tests/latest-json.test.mjs tests/gitee.test.mjs tests/publish-gitee.test.mjs`

Expected: PASS。

- [ ] **Step 7: 提交**

```powershell
git add tools/lib/publish-gitee.mjs tools/publish-gitee.mjs tests/publish-gitee.test.mjs
git commit -m "feat: add Gitee release publisher" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 5: Tauri updater 插件与便携版判断

**Files:**
- Modify: `package.json`
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/capabilities/default.json`
- Modify: `src-tauri/tauri.conf.json`
- Create: `src-tauri/tauri.release.conf.json`
- Create: `tools/rust-env.ps1`
- Create: `tools/test-rust.ps1`
- Modify: `tools/build-windows.ps1`

**Interfaces:**
- Consumes: 无。
- Produces:
  - Tauri 命令 `is_portable(): boolean`
  - Rust 函数 `portable_marker_exists(dir: &Path) -> bool`
  - 插件 `tauri_plugin_updater` / `tauri_plugin_process` / `tauri_plugin_opener`
  - 发布配置 `src-tauri/tauri.release.conf.json`

- [ ] **Step 1: 安装前端插件包**

Run:
```powershell
npm install @tauri-apps/plugin-updater@^2 @tauri-apps/plugin-process@^2 @tauri-apps/plugin-opener@^2
```

Expected: `package.json` 的 `dependencies` 增加三个包，`package-lock.json` 更新。

- [ ] **Step 2: 增加 Rust 依赖**

Modify `src-tauri/Cargo.toml`，在 `[dependencies]` 中增加：

```toml
tauri-plugin-updater = "2"
tauri-plugin-process = "2"
tauri-plugin-opener = "2"
```

- [ ] **Step 3: 先写 Rust 失败测试**

在 `src-tauri/src/lib.rs` 末尾追加（此时 `portable_marker_exists` 还不存在，测试会编译失败）：

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_portable_marker() {
        let dir = std::env::temp_dir().join(format!(
            "jjc-guide-portable-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        assert!(!portable_marker_exists(&dir));
        fs::write(dir.join("portable.marker"), b"").unwrap();
        assert!(portable_marker_exists(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }
}
```

- [ ] **Step 4: 运行测试确认失败**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File tools/test-rust.ps1`（如果脚本还没创建，先执行 Step 5 的脚本创建，再运行）

Expected: FAIL / compile error，提示 `portable_marker_exists` 未定义。

- [ ] **Step 5: 创建 Rust 测试环境脚本**

Create `tools/rust-env.ps1`:

```powershell
$ErrorActionPreference = "Stop"

$llvmRoot = Get-ChildItem "$env:USERPROFILE\llvm-mingw" -Directory -ErrorAction SilentlyContinue |
  ForEach-Object { Join-Path $_.FullName "bin" } |
  Where-Object { Test-Path (Join-Path $_ "x86_64-w64-mingw32-clang.exe") } |
  Select-Object -First 1

if (-not $llvmRoot) {
  throw "llvm-mingw not found. Install it under $env:USERPROFILE\llvm-mingw (see docs/build-windows.md)."
}

$env:PATH = "$llvmRoot;$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnullvm"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER = "x86_64-w64-mingw32-clang"
$env:CC_x86_64_pc_windows_gnullvm = "x86_64-w64-mingw32-clang"
$env:CXX_x86_64_pc_windows_gnullvm = "x86_64-w64-mingw32-clang++"
$env:AR_x86_64_pc_windows_gnullvm = "llvm-ar"
$env:WINDRES = "x86_64-w64-mingw32-windres"
$env:RUSTFLAGS = "-C target-feature=+crt-static"
```

Create `tools/test-rust.ps1`:

```powershell
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "rust-env.ps1")
Push-Location (Resolve-Path "$PSScriptRoot\..")
try {
  cargo test --manifest-path src-tauri/Cargo.toml
} finally {
  Pop-Location
}
```

Modify `tools/build-windows.ps1`：删除文件顶部到 `$env:RUSTFLAGS` 的环境设置，改为：

```powershell
. (Join-Path $PSScriptRoot "rust-env.ps1")
```

保留 `$projectRoot`、`Push-Location`、`tauri build` 和便携版逻辑。

- [ ] **Step 6: 实现 `portable_marker_exists` 和 `is_portable`**

在 `src-tauri/src/lib.rs` 的 `run()` 之前加入：

```rust
fn portable_marker_exists(dir: &std::path::Path) -> bool {
    dir.join("portable.marker").is_file()
}

#[tauri::command]
fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(portable_marker_exists))
        .unwrap_or(false)
}
```

- [ ] **Step 7: 注册插件和命令**

在 `run()` 的 `tauri::Builder::default()` 链上、`global_shortcut` 插件之前加入：

```rust
.plugin(tauri_plugin_process::init())
.plugin(tauri_plugin_opener::init())
.plugin(tauri_plugin_updater::Builder::new().build())
```

在 `invoke_handler` 列表中增加：

```rust
is_portable,
```

- [ ] **Step 8: 增加 capabilities 权限**

Modify `src-tauri/capabilities/default.json` 的 `permissions`，追加：

```json
"updater:default",
"process:default",
"opener:default"
```

- [ ] **Step 9: 配置 updater 和发布配置**

Modify `src-tauri/tauri.conf.json`，增加顶层 `plugins`：

```json
{
  "plugins": {
    "updater": {
      "pubkey": "",
      "endpoints": [
        "https://gitee.com/DesolateYH/jjc-guide-releases/raw/master/latest.json"
      ],
      "windows": { "installMode": "passive" }
    }
  }
}
```

Create `src-tauri/tauri.release.conf.json`：

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "bundle": {
    "createUpdaterArtifacts": true,
    "targets": ["nsis"]
  }
}
```

- [ ] **Step 10: 生成更新签名密钥并填入公钥**

先向用户询问一个签名密码，然后运行（不要把密码写进仓库）：

```powershell
$keyPath = Join-Path $env:USERPROFILE ".tauri\jjc-guide-updater.key"
$secure = Read-Host -AsSecureString "Updater signing password"
$plain = [Runtime.InteropServices.Marshal]::PtrToStringAuto(
  [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
)
$output = npx tauri signer generate -p $plain -w $keyPath --ci 2>&1
$publicKey = ($output | Select-String "Public key:").ToString().Split(":", 2)[1].Trim()
node -e "const fs=require('fs');const p='src-tauri/tauri.conf.json';const j=JSON.parse(fs.readFileSync(p));j.plugins.updater.pubkey=process.argv[1];fs.writeFileSync(p,JSON.stringify(j,null,2)+'\n')" $publicKey
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $plain
```

Expected: `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey` 变成实际公钥；私钥文件在 `$keyPath`，不在仓库内。

- [ ] **Step 11: 运行 Rust 测试确认通过**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File tools/test-rust.ps1`

Expected: PASS（1 test），编译成功。

- [ ] **Step 12: 前端类型检查和构建**

Run:
```powershell
npx tsc --noEmit
npm run build:frontend
```

Expected: 都通过。

- [ ] **Step 13: 提交**

```powershell
git add package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/lib.rs src-tauri/capabilities/default.json src-tauri/tauri.conf.json src-tauri/tauri.release.conf.json tools/rust-env.ps1 tools/test-rust.ps1 tools/build-windows.ps1
git commit -m "feat: add Tauri updater plugins and portable detection" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 6: 更新状态机

**Files:**
- Create: `src/update-state.ts`
- Test: `tests/update-state.test.mjs`

**Interfaces:**
- Consumes: 无。
- Produces:
  - `UpdatePhase`、`UpdateState`、`UpdateEvent`
  - `initialUpdateState: UpdateState`
  - `reduceUpdateState(state, event): UpdateState`
  - `progressPercent(state): number`

- [ ] **Step 1: 写失败测试**

Create `tests/update-state.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import {
  initialUpdateState,
  progressPercent,
  reduceUpdateState,
} from "../src/update-state.ts";

test("发现安装版更新进入 available", () => {
  const state = reduceUpdateState(initialUpdateState, {
    type: "update-available",
    version: "0.1.1",
    notes: "notes",
  });
  assert.equal(state.phase, "available");
  assert.equal(state.version, "0.1.1");
  assert.equal(state.notes, "notes");
});

test("便携版进入 portable，不进入下载", () => {
  const state = reduceUpdateState(initialUpdateState, {
    type: "portable-update",
    version: "0.1.1",
  });
  assert.equal(state.phase, "portable");
});

test("下载进度累加并按总大小计算百分比", () => {
  let state = reduceUpdateState(initialUpdateState, { type: "download-started" });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 0,
    contentLength: 100,
  });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 40,
  });
  state = reduceUpdateState(state, {
    type: "download-progress",
    chunkLength: 60,
  });
  assert.equal(state.phase, "downloading");
  assert.equal(state.downloaded, 100);
  assert.equal(state.total, 100);
  assert.equal(progressPercent(state), 100);
});

test("进度在 0-100 之间", () => {
  const state = {
    ...initialUpdateState,
    phase: "downloading",
    downloaded: 150,
    total: 100,
  };
  assert.equal(progressPercent(state), 100);
  assert.equal(progressPercent({ ...state, downloaded: -5 }), 0);
  assert.equal(progressPercent({ ...state, total: 0 }), 0);
});

test("下载完成进入 ready，安装中进入 installing", () => {
  let state = reduceUpdateState(initialUpdateState, { type: "download-finished" });
  assert.equal(state.phase, "ready");
  state = reduceUpdateState(state, { type: "install-started" });
  assert.equal(state.phase, "installing");
});

test("失败和关闭状态", () => {
  const failed = reduceUpdateState(initialUpdateState, {
    type: "failed",
    message: "network",
  });
  assert.equal(failed.phase, "error");
  assert.equal(failed.error, "network");

  const dismissed = reduceUpdateState(
    { ...initialUpdateState, phase: "available", version: "0.1.1" },
    { type: "dismissed" }
  );
  assert.equal(dismissed.phase, "idle");
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/update-state.test.mjs`

Expected: FAIL，模块不存在。

- [ ] **Step 3: 实现 `src/update-state.ts`**

```ts
export type UpdatePhase =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "portable"
  | "error";

export type UpdateState = {
  phase: UpdatePhase;
  version: string;
  notes: string;
  downloaded: number;
  total: number;
  error: string;
};

export type UpdateEvent =
  | { type: "check-started" }
  | { type: "update-available"; version: string; notes?: string }
  | { type: "no-update" }
  | { type: "portable-update"; version: string; notes?: string }
  | { type: "download-started" }
  | { type: "download-progress"; chunkLength: number; contentLength?: number }
  | { type: "download-finished" }
  | { type: "install-started" }
  | { type: "failed"; message: string }
  | { type: "dismissed" };

export const initialUpdateState: UpdateState = {
  phase: "idle",
  version: "",
  notes: "",
  downloaded: 0,
  total: 0,
  error: "",
};

export function reduceUpdateState(state: UpdateState, event: UpdateEvent): UpdateState {
  switch (event.type) {
    case "check-started":
      return { ...initialUpdateState, phase: "checking" };
    case "update-available":
      return {
        ...initialUpdateState,
        phase: "available",
        version: event.version,
        notes: event.notes ?? "",
      };
    case "no-update":
      return { ...initialUpdateState };
    case "portable-update":
      return {
        ...initialUpdateState,
        phase: "portable",
        version: event.version,
        notes: event.notes ?? "",
      };
    case "download-started":
      return { ...state, phase: "downloading", downloaded: 0, total: 0, error: "" };
    case "download-progress":
      return {
        ...state,
        phase: "downloading",
        downloaded: state.downloaded + event.chunkLength,
        total: event.contentLength ?? state.total,
      };
    case "download-finished":
      return { ...state, phase: "ready" };
    case "install-started":
      return { ...state, phase: "installing", error: "" };
    case "failed":
      return { ...state, phase: "error", error: event.message };
    case "dismissed":
      return { ...initialUpdateState };
  }
}

export function progressPercent(state: UpdateState): number {
  if (state.total <= 0) return 0;
  const percent = (state.downloaded / state.total) * 100;
  return Math.max(0, Math.min(100, Math.round(percent)));
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/update-state.test.mjs`

Expected: PASS（6 tests）。

- [ ] **Step 5: 提交**

```powershell
git add src/update-state.ts tests/update-state.test.mjs
git commit -m "feat: add update state machine" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 7: 更新提示 UI

**Files:**
- Create: `src/update-panel.ts`
- Create: `src/update.ts`
- Modify: `src/main.ts`
- Modify: `src/overlay.css`
- Modify: `tsconfig.json`
- Test: `tests/update-panel.test.mjs`

**Interfaces:**
- Consumes: Task 6 的 `UpdateState` / `progressPercent`。
- Produces:
  - `updatePanelHtml(state: UpdateState): string`
  - `initAutoUpdate(): Promise<void>`
  - DOM：`#update` 按钮、`#update-panel` 面板。

- [ ] **Step 0: 允许 TypeScript 使用 .ts 扩展名导入**

Modify `tsconfig.json` 的 `compilerOptions`，加入：

```json
"allowImportingTsExtensions": true
```

原因：Node 的内置测试通过类型剥离直接导入 `src/update-panel.ts`，而
`update-panel.ts` 需要导入 `./update-state.ts`；Node ESM 要求显式扩展名。
Vite 和 tsc 都支持该选项（`noEmit` 已开启）。

- [ ] **Step 1: 写面板 HTML 的失败测试**

Create `tests/update-panel.test.mjs`:

```js
import test from "node:test";
import assert from "node:assert/strict";
import { updatePanelHtml } from "../src/update-panel.ts";
import { initialUpdateState } from "../src/update-state.ts";

test("available 显示版本、说明和下载按钮", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "available",
    version: "0.1.1",
    notes: "fix",
  });
  assert.match(html, /0\.1\.1/);
  assert.match(html, /fix/);
  assert.match(html, /data-action="download"/);
});

test("downloading 显示进度百分比", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "downloading",
    version: "0.1.1",
    downloaded: 50,
    total: 100,
  });
  assert.match(html, /50%/);
  assert.match(html, /width:50%/);
});

test("ready 显示安装按钮，portable 显示下载页按钮", () => {
  const ready = updatePanelHtml({
    ...initialUpdateState,
    phase: "ready",
    version: "0.1.1",
  });
  assert.match(ready, /data-action="install"/);

  const portable = updatePanelHtml({
    ...initialUpdateState,
    phase: "portable",
    version: "0.1.1",
  });
  assert.match(portable, /data-action="open-download"/);
});

test("error 转义错误文本", () => {
  const html = updatePanelHtml({
    ...initialUpdateState,
    phase: "error",
    error: "<boom>",
  });
  assert.match(html, /&lt;boom&gt;/);
  assert.doesNotMatch(html, /<boom>/);
});

test("idle / checking 不渲染内容", () => {
  assert.equal(updatePanelHtml(initialUpdateState), "");
  assert.equal(
    updatePanelHtml({ ...initialUpdateState, phase: "checking" }),
    ""
  );
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `node --disable-warning=ExperimentalWarning --test tests/update-panel.test.mjs`

Expected: FAIL，`src/update-panel.ts` 不存在。

- [ ] **Step 3: 实现 `src/update-panel.ts`**

```ts
import { progressPercent, type UpdateState } from "./update-state.ts";

const HTML_ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

function escapeHtml(value: string): string {
  return value.replace(/[&<>"']/g, (ch) => HTML_ESCAPES[ch] ?? ch);
}

export function updatePanelHtml(state: UpdateState): string {
  switch (state.phase) {
    case "available":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)}</div>${
        state.notes ? `<div class="update-notes">${escapeHtml(state.notes)}</div>` : ""
      }<div class="update-actions"><button type="button" data-action="download">下载更新</button><button type="button" data-action="later">稍后</button></div>`;
    case "downloading": {
      const percent = progressPercent(state);
      return `<div class="update-title">正在下载 ${escapeHtml(state.version)}</div><div class="update-progress"><div class="update-progress-fill" style="width:${percent}%"></div></div><div class="update-hint">${percent}%</div>`;
    }
    case "ready":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)} 已下载</div><div class="update-actions"><button type="button" data-action="install">立即重启</button><button type="button" data-action="later">稍后</button></div>`;
    case "installing":
      return `<div class="update-title">正在安装，请稍候…</div>`;
    case "portable":
      return `<div class="update-title">新版本 ${escapeHtml(state.version)}</div><div class="update-notes">便携版请手动下载新版本。</div><div class="update-actions"><button type="button" data-action="open-download">打开下载页</button><button type="button" data-action="later">稍后</button></div>`;
    case "error":
      return `<div class="update-title">更新失败</div><div class="update-error">${escapeHtml(state.error)}</div><div class="update-actions"><button type="button" data-action="retry">重试</button><button type="button" data-action="later">关闭</button></div>`;
    default:
      return "";
  }
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `node --disable-warning=ExperimentalWarning --test tests/update-panel.test.mjs`

Expected: PASS（5 tests）。

- [ ] **Step 5: 实现 `src/update.ts`**

```ts
import { invoke, isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { updatePanelHtml } from "./update-panel.ts";
import {
  initialUpdateState,
  reduceUpdateState,
  type UpdateState,
} from "./update-state.ts";

const DOWNLOAD_PAGE =
  "https://gitee.com/DesolateYH/jjc-guide-releases/releases/latest";
const CHECK_DELAY_MS = 10_000;
const VISIBLE_PHASES = new Set([
  "available",
  "downloading",
  "ready",
  "installing",
  "portable",
  "error",
]);

export async function initAutoUpdate(): Promise<void> {
  if (!isTauri()) return;

  const button = document.querySelector<HTMLButtonElement>("#update");
  const panel = document.querySelector<HTMLDivElement>("#update-panel");
  if (!button || !panel) return;

  let state: UpdateState = initialUpdateState;
  let update: Update | null = null;
  let panelOpen = false;
  let dismissed = false;

  const visible = (): boolean =>
    !dismissed && VISIBLE_PHASES.has(state.phase);

  const render = (): void => {
    button.hidden = !visible();
    if (state.version) button.title = `新版本 ${state.version}`;

    if (!visible() || !panelOpen) {
      panel.hidden = true;
      return;
    }

    panel.hidden = false;
    panel.innerHTML = updatePanelHtml(state);
    panel
      .querySelectorAll<HTMLButtonElement>("button[data-action]")
      .forEach((el) => {
        el.addEventListener("click", () => {
          void handleAction(el.dataset.action ?? "");
        });
      });
  };

  const handleAction = async (action: string): Promise<void> => {
    if (action === "later") {
      dismissed = true;
      panelOpen = false;
      render();
      return;
    }

    if (action === "open-download") {
      await openUrl(DOWNLOAD_PAGE);
      dismissed = true;
      panelOpen = false;
      render();
      return;
    }

    if (action === "retry") {
      state = initialUpdateState;
      update = null;
      dismissed = false;
      panelOpen = true;
      await checkNow();
      return;
    }

    if (!update) return;

    if (action === "download") {
      state = reduceUpdateState(state, { type: "download-started" });
      render();
      try {
        await update.download((event) => {
          if (event.event === "Started") {
            state = reduceUpdateState(state, {
              type: "download-progress",
              chunkLength: 0,
              contentLength: event.data.contentLength,
            });
          } else if (event.event === "Progress") {
            state = reduceUpdateState(state, {
              type: "download-progress",
              chunkLength: event.data.chunkLength,
            });
          } else if (event.event === "Finished") {
            state = reduceUpdateState(state, { type: "download-finished" });
          }
          render();
        });
        if (state.phase === "downloading") {
          state = reduceUpdateState(state, { type: "download-finished" });
        }
        render();
      } catch (error) {
        state = reduceUpdateState(state, { type: "failed", message: String(error) });
        render();
      }
      return;
    }

    if (action === "install") {
      state = reduceUpdateState(state, { type: "install-started" });
      render();
      try {
        await update.install({ restartAfterInstall: true });
      } catch (error) {
        state = reduceUpdateState(state, { type: "failed", message: String(error) });
        render();
      }
    }
  };

  const checkNow = async (): Promise<void> => {
    state = reduceUpdateState(state, { type: "check-started" });
    render();
    try {
      const portable = await invoke<boolean>("is_portable");
      update = await check();
      if (!update) {
        state = reduceUpdateState(state, { type: "no-update" });
        render();
        return;
      }
      state = reduceUpdateState(
        state,
        portable
          ? {
              type: "portable-update",
              version: update.version,
              notes: update.body,
            }
          : {
              type: "update-available",
              version: update.version,
              notes: update.body,
            }
      );
      render();
    } catch (error) {
      console.warn("update check failed", error);
      state = reduceUpdateState(state, { type: "no-update" });
      render();
    }
  };

  button.addEventListener("mousedown", (event) => event.stopPropagation());
  button.addEventListener("click", () => {
    if (!visible()) return;
    panelOpen = !panelOpen;
    dismissed = false;
    render();
  });

  window.setTimeout(() => {
    void checkNow();
  }, CHECK_DELAY_MS);
}
```

- [ ] **Step 6: 在 `src/main.ts` 加入按钮、面板和初始化**

Modify the `root.innerHTML` dragbar actions: 在 `#fontsize` 之前加入：

```html
<button id="update" class="collapse-btn update-btn" type="button" title="检查更新" aria-label="检查更新" hidden>↑</button>
```

Modify the overlay body: 在 `#picker` 之前加入：

```html
<div id="update-panel" class="update-panel" hidden aria-live="polite"></div>
```

在文件顶部加入：

```ts
import { initAutoUpdate } from "./update";
```

在折叠/字体初始化 IIFE 之后加入：

```ts
void initAutoUpdate();
```

- [ ] **Step 7: 增加 CSS**

在 `src/overlay.css` 的折叠/字体区域附近加入：

```css
.update-btn { width: 24px; font-size: 12px; font-weight: 700; color: #ffd479; }
.update-btn[hidden] { display: none; }
.update-panel {
  margin: 0 0 8px;
  padding: 8px;
  background: rgba(18, 20, 26, .94);
  border: 1px solid rgba(255, 212, 121, .38);
  border-radius: 8px;
  color: #e7ebf2;
  font-size: 11px;
  line-height: 1.5;
}
.update-panel[hidden] { display: none; }
.update-title { color: #ffd479; font-weight: 700; }
.update-notes { margin-top: 4px; color: #b9c3d2; white-space: pre-wrap; }
.update-hint { margin-top: 3px; color: #9aa0aa; font-size: 10px; }
.update-error { margin-top: 4px; color: #ff9e64; }
.update-progress {
  height: 5px;
  margin-top: 6px;
  background: rgba(255, 255, 255, .1);
  border-radius: 3px;
  overflow: hidden;
}
.update-progress-fill {
  height: 100%;
  background: #8ecbff;
  transition: width .15s linear;
}
.update-actions { display: flex; gap: 6px; margin-top: 8px; flex-wrap: wrap; }
.update-actions button {
  padding: 3px 8px;
  background: rgba(58, 110, 165, .5);
  color: #cfe4ff;
  border: 1px solid rgba(142, 203, 255, .3);
  border-radius: 4px;
  font-size: 11px;
  cursor: pointer;
}
.update-actions button:hover { background: rgba(58, 110, 165, .75); }
.overlay .update-panel { font-size: calc(11px * var(--font-scale)); }
.overlay .update-actions button { font-size: calc(11px * var(--font-scale)); }
```

- [ ] **Step 8: 类型检查和构建**

Run:
```powershell
npx tsc --noEmit
npm run build:frontend
```

Expected: 通过；Vite 产物包含 update 模块。

- [ ] **Step 9: 提交**

```powershell
git add src/update-panel.ts src/update.ts src/main.ts src/overlay.css tests/update-panel.test.mjs
git commit -m "feat: add in-overlay update prompt" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 8: 便携版打包脚本与 marker

**Files:**
- Create: `tools/package-portable.ps1`
- Modify: `tools/build-windows.ps1`

**Interfaces:**
- Consumes: 构建产物目录（含 `jjc-guide.exe`、`WebView2Loader.dll`、`data/`）。
- Produces: `dist-portable/jjc-guide/`（含 `portable.marker`、`README.txt`）和 `jjc-guide_<version>_portable.zip`。

- [ ] **Step 1: 创建 `tools/package-portable.ps1`**

```powershell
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
```

- [ ] **Step 2: 让 `tools/build-windows.ps1` 调用它**

把 `build-windows.ps1` 中从 `# 同时生成免安装便携版` 到 `Write-Host "Portable zip: ..."` 的整段逻辑替换为：

```powershell
  $portableRoot = Join-Path $projectRoot "dist-portable"
  $version = (Get-Content (Join-Path $projectRoot "package.json") -Raw | ConvertFrom-Json).version
  & (Join-Path $PSScriptRoot "package-portable.ps1") `
    -TargetDir $target `
    -OutputRoot $portableRoot `
    -Version $version
```

保留 `$target` 的定义和 exe 存在性检查。

- [ ] **Step 3: 用假产物验证脚本**

Run:
```powershell
$root = Join-Path $env:TEMP "jjc-portable-test"
Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path (Join-Path $root "target\data") -Force | Out-Null
Set-Content (Join-Path $root "target\jjc-guide.exe") ""
Set-Content (Join-Path $root "target\WebView2Loader.dll") ""
Set-Content (Join-Path $root "target\data\quickref.json") "{}"
./tools/package-portable.ps1 -TargetDir (Join-Path $root "target") -OutputRoot (Join-Path $root "out") -Version 0.1.1
Test-Path (Join-Path $root "out\jjc-guide\portable.marker")
Test-Path (Join-Path $root "out\jjc-guide_0.1.1_portable.zip")
Remove-Item $root -Recurse -Force
```

Expected: 两个 `True`。

- [ ] **Step 4: 提交**

```powershell
git add tools/package-portable.ps1 tools/build-windows.ps1
git commit -m "build: share portable packaging and add portable marker" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 9: GitHub Actions 发布流水线

**Files:**
- Create: `.github/workflows/release.yml`
- Modify: `package.json`（测试脚本加入新测试、增加 `test:rust`）

**Interfaces:**
- Consumes: Task 1-8 的脚本、配置和测试。
- Produces: tag `v*` 触发的构建/签名/发布流水线。

- [ ] **Step 1: 更新 `package.json` 脚本**

把 `test` 改为：

```json
"test": "node --disable-warning=ExperimentalWarning --test tests/skill-chips.test.mjs tests/skill-text.test.mjs tests/skill-info.test.mjs tests/skill-cd.test.mjs tests/version.test.mjs tests/latest-json.test.mjs tests/gitee.test.mjs tests/publish-gitee.test.mjs tests/update-state.test.mjs tests/update-panel.test.mjs",
```

增加：

```json
"test:rust": "powershell -NoProfile -ExecutionPolicy Bypass -File tools/test-rust.ps1",
```

- [ ] **Step 2: 创建 workflow**

Create `.github/workflows/release.yml`:

```yaml
name: release

on:
  push:
    tags: ["v*"]
  workflow_dispatch:
    inputs:
      version:
        description: "版本 tag，例如 v0.1.1"
        required: true
        type: string
      dry_run:
        description: "只构建，不发布到 Gitee"
        required: false
        type: boolean
        default: false

concurrency:
  group: release
  cancel-in-progress: false

permissions:
  contents: read

jobs:
  release:
    runs-on: windows-latest
    timeout-minutes: 30
    env:
      RUSTUP_TOOLCHAIN: stable-x86_64-pc-windows-msvc
    steps:
      - uses: actions/checkout@v4

      - uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: npm

      - name: Install Rust (MSVC)
        uses: dtolnay/rust-toolchain@stable
        with:
          toolchain: stable-x86_64-pc-windows-msvc

      - name: Install dependencies
        run: npm ci

      - name: Set version
        shell: pwsh
        run: |
          $version = if ("${{ github.event_name }}" -eq "push") { "${{ github.ref_name }}" } else { "${{ inputs.version }}" }
          node tools/set-version.mjs $version

      - name: Test
        run: |
          npm test
          npm run verify:quickref
          npx tsc --noEmit

      - name: Build installer and updater artifacts
        shell: pwsh
        env:
          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
        run: npx tauri build --bundles nsis --config src-tauri/tauri.release.conf.json

      - name: Package portable zip
        shell: pwsh
        run: |
          $version = (Get-Content package.json -Raw | ConvertFrom-Json).version
          ./tools/package-portable.ps1 -TargetDir src-tauri/target/release -OutputRoot dist-portable -Version $version

      - name: Publish to Gitee
        if: ${{ github.event_name == 'push' || inputs.dry_run == false }}
        shell: pwsh
        env:
          GITEE_TOKEN: ${{ secrets.GITEE_TOKEN }}
          GITEE_OWNER: DesolateYH
          GITEE_REPO: jjc-guide-releases
          VERSION: ${{ github.event_name == 'push' && github.ref_name || inputs.version }}
        run: node tools/publish-gitee.mjs
```

- [ ] **Step 3: 本地验证脚本和 YAML 语法**

Run:
```powershell
npm test
npx tsc --noEmit
node -e "const fs=require('fs');const y=fs.readFileSync('.github/workflows/release.yml','utf8');if(!y.includes('name: release'))process.exit(1);console.log('workflow present')"
```

Expected: tests/tsc 通过，workflow 文件存在。

- [ ] **Step 4: 提交**

```powershell
git add package.json package-lock.json .github/workflows/release.yml
git commit -m "ci: add signed release workflow" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 10: 更新维护文档

**Files:**
- Create: `docs/auto-update.md`
- Modify: `docs/build-windows.md`（增加自动更新相关说明）

**Interfaces:**
- Consumes: Task 1-9 的命令、Secrets、Gitee 仓库约定。
- Produces: 可执行的发布/排障文档。

- [ ] **Step 1: 写 `docs/auto-update.md`**

内容至少包含：

```markdown
# 自动更新

## 架构
GitHub Actions 构建 → Gitee 公开仓库 → app 只访问 Gitee。

## 前置条件
- Gitee 公开仓库 `DesolateYH/jjc-guide-releases`（master 分支 + README）。
- Gitee 私人令牌（projects 权限）→ GitHub Secret `GITEE_TOKEN`。
- Tauri 更新签名密钥：
  - 私钥 `~/.tauri/jjc-guide-updater.key`
  - GitHub Secrets `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
  - 公钥在 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`

## 发布
1. 更新 `release-notes.md`（可选）。
2. `git tag v0.1.1`
3. `git push origin v0.1.1`
4. 观察 GitHub Actions 的 `release` workflow。
5. 验证 Gitee Release 和 `latest.json`。

## 手动 dry run
`gh workflow run release.yml -f version=v0.1.1 -f dry_run=true`
只构建，不创建 Release、不改 latest.json。

## 0.1.0 基线
0.1.0 不含 updater，必须手动安装一次 0.1.1；从 0.1.1 起自动更新生效。

## 便携版
便携目录含 `portable.marker`，只提示新版本并打开下载页，不自动替换文件。

## 排障
- 检查更新失败：确认 `latest.json` 可匿名访问。
- 下载 401/403：Gitee Release 附件可能限制匿名下载，改用 raw 托管。
- 签名错误：确认 CI 使用的私钥和 app 内公钥是同一对。
```

- [ ] **Step 2: 在 `docs/build-windows.md` 增加一段**

说明：

- 本机普通构建不带 updater 产物；CI 用 `tauri.release.conf.json` 生成 `.sig`。
- 便携版由 `tools/package-portable.ps1` 生成，必须包含 `portable.marker`。
- 签名私钥不在仓库内；本机测试用单独的测试密钥。

- [ ] **Step 3: 提交**

```powershell
git add docs/auto-update.md docs/build-windows.md
git commit -m "docs: document auto-update release process" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 11: 本地端到端更新测试

**Files:**
- Create: `tools/mock-update-server.mjs`
- Create (temporary, not committed): `src-tauri/tauri.updater-test.conf.json`
- Create (temporary): `dist-update-test/`

**Interfaces:**
- Consumes: Task 5 的 updater 配置、Task 7 的 UI、Task 8 的便携打包。
- Produces: 不依赖 Gitee 的本地更新验证。

- [ ] **Step 1: 创建 mock server**

Create `tools/mock-update-server.mjs`:

```js
import { createServer } from "node:http";
import { existsSync, readFileSync } from "node:fs";
import { extname, join } from "node:path";

const [dir = "dist-update-test", port = "1422"] = process.argv.slice(2);
const types = {
  ".json": "application/json",
  ".exe": "application/octet-stream",
  ".sig": "text/plain",
  ".zip": "application/zip",
};

const server = createServer((req, res) => {
  const path = req.url === "/latest.json" ? "latest.json" : req.url.slice(1);
  const file = join(dir, path);
  if (!existsSync(file)) {
    res.writeHead(404);
    res.end("not found");
    return;
  }
  res.writeHead(200, {
    "Content-Type": types[extname(file)] ?? "application/octet-stream",
  });
  res.end(readFileSync(file));
});

server.listen(Number(port), "127.0.0.1", () => {
  console.log(`http://127.0.0.1:${port}/latest.json`);
});
```

- [ ] **Step 2: 生成测试签名密钥**

Run:
```powershell
$testKey = Join-Path $env:USERPROFILE ".tauri\jjc-guide-test.key"
$output = npx tauri signer generate -p "test" -w $testKey --ci 2>&1
$testPub = ($output | Select-String "Public key:").ToString().Split(":", 2)[1].Trim()
```

- [ ] **Step 3: 创建临时测试配置**

Create `src-tauri/tauri.updater-test.conf.json`（不要提交）：

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "bundle": {
    "createUpdaterArtifacts": true,
    "targets": ["nsis"]
  },
  "plugins": {
    "updater": {
      "pubkey": "<TEST_PUBLIC_KEY>",
      "endpoints": ["http://127.0.0.1:1422/latest.json"],
      "dangerousInsecureTransportProtocol": true,
      "windows": { "installMode": "passive" }
    }
  }
}
```

用上一步的 `$testPub` 替换 `<TEST_PUBLIC_KEY>`。

- [ ] **Step 4: 构建 0.1.1 和 0.1.2**

Run（使用本机 gnullvm 环境）：
```powershell
. ./tools/rust-env.ps1
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $testKey -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "test"
New-Item -ItemType Directory -Path dist-update-test -Force | Out-Null

node tools/set-version.mjs 0.1.1
npx tauri build --bundles nsis --config src-tauri/tauri.updater-test.conf.json
Copy-Item src-tauri/target/x86_64-pc-windows-gnullvm/release/bundle/nsis/jjc-guide_0.1.1_x64-setup.exe dist-update-test/
Copy-Item src-tauri/target/x86_64-pc-windows-gnullvm/release/bundle/nsis/jjc-guide_0.1.1_x64-setup.exe.sig dist-update-test/

node tools/set-version.mjs 0.1.2
npx tauri build --bundles nsis --config src-tauri/tauri.updater-test.conf.json
Copy-Item src-tauri/target/x86_64-pc-windows-gnullvm/release/bundle/nsis/jjc-guide_0.1.2_x64-setup.exe dist-update-test/
Copy-Item src-tauri/target/x86_64-pc-windows-gnullvm/release/bundle/nsis/jjc-guide_0.1.2_x64-setup.exe.sig dist-update-test/
```

- [ ] **Step 5: 生成测试 latest.json**

Run:
```powershell
$sig = (Get-Content dist-update-test/jjc-guide_0.1.2_x64-setup.exe.sig -Raw).Trim()
@{
  version = "0.1.2"
  notes = "local test"
  pub_date = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = @{
    "windows-x86_64" = @{
      signature = $sig
      url = "http://127.0.0.1:1422/jjc-guide_0.1.2_x64-setup.exe"
    }
  }
} | ConvertTo-Json -Depth 5 | Set-Content dist-update-test/latest.json -Encoding UTF8
```

- [ ] **Step 6: 安装 0.1.1 并启动 mock server**

Run（先手动双击 `dist-update-test/jjc-guide_0.1.1_x64-setup.exe` 安装）：
```powershell
node tools/mock-update-server.mjs
```

Expected: 输出 `http://127.0.0.1:1422/latest.json`。

- [ ] **Step 7: 验证更新流程**

打开已安装的 0.1.1：
- 等约 10 秒，顶栏出现更新按钮。
- 点击按钮 → 显示 0.1.2 和「下载更新」。
- 下载进度到 100% → 「立即重启」。
- 点击后安装器运行，重启后版本为 0.1.2。

- [ ] **Step 8: 清理测试状态**

Run:
```powershell
Remove-Item dist-update-test -Recurse -Force
Remove-Item src-tauri/tauri.updater-test.conf.json -Force
git restore package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
```

Expected: 工作区回到测试前状态。

- [ ] **Step 9: 提交 mock server**

```powershell
git add tools/mock-update-server.mjs
git commit -m "test: add local update server helper" -m "Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

---

### Task 12: Gitee 上线与真实端到端

**Files:**
- 无新增代码；配置 GitHub Secrets、Gitee 仓库并发布。

**Interfaces:**
- Consumes: Task 1-11。
- Produces: 可用的自动更新线上链路。

- [ ] **Step 1: 创建 Gitee 公开仓库（用户操作）**

在 Gitee 创建 `DesolateYH/jjc-guide-releases`，公开，初始化 `master` 分支和 `README.md`。

- [ ] **Step 2: 创建 Gitee 私人令牌（用户操作）**

Gitee → 设置 → 私人令牌，勾选 `projects` 权限。不要把令牌贴到聊天里。

- [ ] **Step 3: 配置 GitHub Secrets（用户操作）**

Run（按提示粘贴令牌）：
```powershell
gh secret set GITEE_TOKEN --repo DesolateYH/jjc-guide
Get-Content "$env:USERPROFILE\.tauri\jjc-guide-updater.key" | gh secret set TAURI_SIGNING_PRIVATE_KEY --repo DesolateYH/jjc-guide
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo DesolateYH/jjc-guide
```

Expected: 三个 secret 设置成功。

- [ ] **Step 4: 推送代码和 workflow**

Run:
```powershell
git push origin impl/jjc-guide
```

Expected: GitHub Actions 能看到 `release` workflow。

- [ ] **Step 5: dry run**

Run:
```powershell
gh workflow run release.yml --repo DesolateYH/jjc-guide -f version=v0.1.1 -f dry_run=true
gh run watch --repo DesolateYH/jjc-guide
```

Expected: 构建成功；Gitee 没有新 Release，`latest.json` 未改变。

- [ ] **Step 6: 发布 0.1.1**

Run:
```powershell
git tag v0.1.1
git push origin v0.1.1
gh run watch --repo DesolateYH/jjc-guide
```

Expected:
- Gitee Release `v0.1.1` 含 setup.exe、setup.exe.sig、portable zip。
- `latest.json` 的 `version` 为 `0.1.1`，signature/url 正确。
- 未登录 `curl` 能下载 setup.exe 和 `latest.json`。

- [ ] **Step 7: 手动安装 0.1.1**

运行 Gitee Release 里的 `jjc-guide_0.1.1_x64-setup.exe`。这是 0.1.0 用户唯一一次手动安装。

- [ ] **Step 8: 发布 0.1.2 验证自动更新**

Run:
```powershell
gh workflow run release.yml --repo DesolateYH/jjc-guide -f version=v0.1.2 -f dry_run=false
gh run watch --repo DesolateYH/jjc-guide
```

打开已安装的 0.1.1：
- 10 秒内出现更新提示。
- 下载 0.1.2 并安装。
- 重启后版本为 0.1.2。

- [ ] **Step 9: 验收清单**

- [ ] 安装版自动更新成功。
- [ ] 便携版只显示「打开下载页」，不自动替换文件。
- [ ] 断网/Gitee 不可达时 app 正常启动、不显示错误面板。
- [ ] 签名错误时安装被拒绝并显示错误。
- [ ] `latest.json` 可匿名访问。
- [ ] `npm test` / `npm run verify:quickref` / `npx tsc --noEmit` / `npm run build:frontend` 全部通过。

---

## Self-Review

### Spec coverage

| Spec 章节 | 实现任务 |
|---|---|
| 更新源/Gitee 仓库 | Task 3、4、12 |
| 安装版 updater | Task 5、6、7、11 |
| 便携版只提示 | Task 5（marker）、7、8 |
| 顶栏提示/下载/安装 | Task 6、7、11 |
| 签名与 Secrets | Task 5、10、12 |
| 版本同步 | Task 1、9 |
| latest.json / Gitee API | Task 2、3、4 |
| GitHub Actions | Task 9 |
| 文档 | Task 10 |
| 本地/真实 E2E | Task 11、12 |

### 类型/接口一致性

- `UpdateState` / `UpdateEvent` / `initialUpdateState` / `reduceUpdateState` / `progressPercent` 在 Task 6 定义，Task 7 使用。
- `updatePanelHtml(state)` 在 Task 7 定义，`src/update.ts` 使用。
- `publishRelease` 在 Task 4 定义，CLI 和测试使用。
- `buildLatestJson`、`normalizeVersion`、Gitee helpers 在 Task 1-3 定义，Task 4 使用。
- `portable.marker` 由 Task 8 写入，Task 5 的 `is_portable` 读取。

### 运行时的必要人工值

- Tauri updater 公钥由 Task 5 Step 10 生成后写入配置；不是占位符。
- `GITEE_TOKEN`、`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 由用户在 Task 12 写入 GitHub Secrets；不进入仓库。
- 测试公钥在 Task 11 生成后写入临时测试配置；该配置不提交。

### 最终验证命令

```powershell
npm test
npm run verify:quickref
npm run test:rust
npx tsc --noEmit
npm run build:frontend
```

Expected: 全部通过。
