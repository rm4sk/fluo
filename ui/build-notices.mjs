import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

// Use the last node_modules segment, including in pnpm's nested store.
// Only modules with code in the emitted JavaScript contribute a package.
export function bundledNotices(bundle) {
  const roots = new Set();
  for (const chunk of Object.values(bundle)) {
    if (chunk.type !== "chunk") continue;
    for (const [file, info] of Object.entries(chunk.modules)) {
      if (!info.renderedLength || file.startsWith("\0")) continue;
      const path = file.replaceAll("\\", "/");
      const marker = "/node_modules/";
      const end = path.lastIndexOf(marker);
      if (end < 0) continue;
      const base = end + marker.length;
      const parts = path.slice(base).split("/");
      const name = parts.slice(0, parts[0].startsWith("@") ? 2 : 1);
      if (name.some(part => !/^@?[\w-][\w.-]*$/.test(part))) throw Error("Unexpected UI module path");
      roots.add(path.slice(0, base) + name.join("/"));
    }
  }

  const notices = new Set();
  for (const root of roots) {
    const { name, version, license } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
    const id = name + " " + version;
    const files = readdirSync(root, { withFileTypes: true })
      .filter(f => f.isFile() && /^(?:licen[cs]e(?:[-_](?:mit|apache-2\.0))?|notice|copyright)(?:\.(?:md|txt))?$/i.test(f.name))
      .map(f => f.name).sort();
    const lines = [id + " " + (license || "")];
    let found = false;
    for (const file of files) {
      const body = readFileSync(join(root, file), "utf8");
      if (!body.trim()) continue;
      if (/^licen[cs]e/i.test(file)) found = true;
      lines.push(body);
    }
    if (!found) throw Error("Missing license text for " + id);
    notices.add(lines.join("\n"));
  }
  if (!notices.size) throw Error("Missing UI dependencies");
  return [...notices].sort().join("\n\n") + "\n";
}
