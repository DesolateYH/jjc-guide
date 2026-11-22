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
