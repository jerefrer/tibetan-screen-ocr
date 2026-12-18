// Bundles ui/src/*.ts (one per window; i18n.ts is shared, not an entry) into ui/dist/ and copies the static files
// (pages, images, styles, strings) next to them.
import { build } from "esbuild";
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// fileURLToPath, not URL.pathname: on Windows the pathname is "/D:/…", which no file call accepts.
const root = fileURLToPath(new URL(".", import.meta.url));
const dist = join(root, "dist");
const src = join(root, "src");

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist, { recursive: true });

const entries = existsSync(src)
  ? readdirSync(src).filter((f) => f.endsWith(".ts") && f !== "i18n.ts").map((f) => join(src, f))
  : [];
if (entries.length > 0) {
  await build({ entryPoints: entries, outdir: dist, bundle: true, format: "iife", target: "es2022" });
}

for (const f of readdirSync(root)) {
  if (f.endsWith(".html") || f.endsWith(".png") || f === "style.css") cpSync(join(root, f), join(dist, f));
}
cpSync(join(root, "locales"), join(dist, "locales"), { recursive: true });
