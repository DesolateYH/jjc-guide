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
