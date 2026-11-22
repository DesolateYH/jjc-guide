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
