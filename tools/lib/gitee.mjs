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
