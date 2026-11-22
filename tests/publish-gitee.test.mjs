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
