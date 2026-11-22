import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  assertSignatureVersion,
  publishRelease,
  selectSetupArtifact,
} from "../tools/lib/publish-gitee.mjs";

function response(json, ok = true, status = 200) {
  return {
    ok,
    status,
    json: async () => json,
    text: async () => JSON.stringify(json),
  };
}

function signatureFor(version) {
  const decoded = [
    "untrusted comment: signature from tauri secret key",
    "untrusted-signature",
    `trusted comment: timestamp:1795376333\tfile:jjc-guide_${version}_x64-setup.exe\tversion:${version}`,
    "trusted-signature",
    "",
  ].join("\n");
  return Buffer.from(decoded, "utf8").toString("base64");
}

test("selectSetupArtifact 精确选择版本，不匹配 0.1.10", () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-setup-"));
  writeFileSync(join(dir, "jjc-guide_0.1.1_x64-setup.exe"), "exe");
  writeFileSync(join(dir, "jjc-guide_0.1.10_x64-setup.exe"), "exe");

  assert.equal(
    selectSetupArtifact(dir, "0.1.1"),
    join(dir, "jjc-guide_0.1.1_x64-setup.exe")
  );

  rmSync(dir, { recursive: true, force: true });
});

test("selectSetupArtifact 缺少精确版本时报错，不回退旧安装包", () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-setup-"));
  writeFileSync(join(dir, "jjc-guide_0.1.10_x64-setup.exe"), "exe");

  assert.throws(
    () => selectSetupArtifact(dir, "0.1.1"),
    /未找到安装包: .*jjc-guide_0\.1\.1_x64-setup\.exe/
  );

  rmSync(dir, { recursive: true, force: true });
});

test("assertSignatureVersion 接受匹配的签名版本", () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-sig-"));
  const sig = join(dir, "jjc-guide_0.1.1_x64-setup.exe.sig");
  writeFileSync(sig, signatureFor("0.1.1"));

  assert.doesNotThrow(() => assertSignatureVersion(sig, "0.1.1"));

  rmSync(dir, { recursive: true, force: true });
});

test("assertSignatureVersion 拒绝不匹配的签名版本", () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-sig-"));
  const sig = join(dir, "jjc-guide_0.1.1_x64-setup.exe.sig");
  writeFileSync(sig, signatureFor("0.1.2"));

  assert.throws(
    () => assertSignatureVersion(sig, "0.1.1"),
    /签名版本与发布版本不一致/
  );

  rmSync(dir, { recursive: true, force: true });
});

test("publishRelease 在签名版本不匹配时不发请求", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-publish-"));
  const setup = join(dir, "jjc-guide_0.1.1_x64-setup.exe");
  const sig = `${setup}.sig`;
  const portable = join(dir, "jjc-guide_0.1.1_portable.zip");
  writeFileSync(setup, "exe");
  writeFileSync(sig, signatureFor("0.1.2"));
  writeFileSync(portable, "zip");

  let fetchCalls = 0;
  const fetchImpl = async () => {
    fetchCalls += 1;
    throw new Error("fetch should not be called");
  };

  await assert.rejects(
    publishRelease({
      fetchImpl,
      token: "token",
      owner: "DesolateYH",
      repo: "jjc-guide-releases",
      version: "0.1.1",
      setupPath: setup,
      sigPath: sig,
      portablePath: portable,
    }),
    /签名版本与发布版本不一致/
  );
  assert.equal(fetchCalls, 0);

  rmSync(dir, { recursive: true, force: true });
});

test("创建 Release、上传附件并更新 latest.json", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jjc-publish-"));
  const setup = join(dir, "jjc-guide_0.1.1_x64-setup.exe");
  const sig = `${setup}.sig`;
  const portable = join(dir, "jjc-guide_0.1.1_portable.zip");
  const sigText = signatureFor("0.1.1");
  writeFileSync(setup, "exe");
  writeFileSync(sig, sigText);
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
  assert.equal(
    result.latest.platforms["windows-x86_64"].signature,
    sigText.trim()
  );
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
