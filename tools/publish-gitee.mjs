import { existsSync, readFileSync } from "node:fs";
import { normalizeVersion } from "./lib/version.mjs";
import { publishRelease, selectSetupArtifact } from "./lib/publish-gitee.mjs";

async function main() {
  const token = process.env.GITEE_TOKEN;
  const owner = process.env.GITEE_OWNER || "DesolateYH";
  const repo = process.env.GITEE_REPO || "jjc-guide-releases";
  const version = normalizeVersion(
    process.env.VERSION || process.env.GITHUB_REF_NAME || ""
  );
  const artifactsDir =
    process.env.ARTIFACTS_DIR || "src-tauri/target/release/bundle/nsis";
  const setupPath = selectSetupArtifact(artifactsDir, version);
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
