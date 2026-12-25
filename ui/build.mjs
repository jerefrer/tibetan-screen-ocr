// Bundles one script per page (ui/src/<page>.ts; the other files there are shared) into ui/dist/ and copies the
// static files (pages, images, fonts, styles, strings) next to them.
import { build } from "esbuild";
import { cpSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// fileURLToPath, not URL.pathname: on Windows the pathname is "/D:/…", which no file call accepts.
const root = fileURLToPath(new URL(".", import.meta.url));
const dist = join(root, "dist");
const src = join(root, "src");

rmSync(dist, { recursive: true, force: true });
mkdirSync(dist, { recursive: true });

const pages = readdirSync(root).filter((f) => f.endsWith(".html"));
const entries = pages.map((f) => join(src, f.replace(/\.html$/, ".ts")));
await build({ entryPoints: entries, outdir: dist, bundle: true, format: "iife", target: "es2022" });

for (const f of readdirSync(root)) {
  if (/\.(html|png|svg|css)$/.test(f)) cpSync(join(root, f), join(dist, f));
}
cpSync(join(root, "fonts"), join(dist, "fonts"), { recursive: true });
cpSync(join(root, "locales"), join(dist, "locales"), { recursive: true });
