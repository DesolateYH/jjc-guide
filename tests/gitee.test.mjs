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
