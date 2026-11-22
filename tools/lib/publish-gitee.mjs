import { existsSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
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

export function selectSetupArtifact(artifactsDir, version) {
  const setupPath = join(artifactsDir, `jjc-guide_${version}_x64-setup.exe`);
  if (!existsSync(setupPath)) throw new Error(`未找到安装包: ${setupPath}`);
  return setupPath;
}

export function assertSignatureVersion(sigPath, version) {
  const decoded = Buffer.from(readFileSync(sigPath, "utf8"), "base64").toString(
    "utf8"
  );
  if (!decoded.includes(`version:${version}`)) {
    throw new Error("签名版本与发布版本不一致");
  }
}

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
  const res = await fetchImpl(url, { method: "GET" });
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
  const getRes = await fetchImpl(`${base}?access_token=${encodeURIComponent(token)}`, {
    method: "GET",
  });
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
  assertSignatureVersion(sigPath, normalized);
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
