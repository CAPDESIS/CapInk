import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

// Build-time only. Files in public/ keep a stable name, so the URL carries a
// hash of their bytes: a change is a new URL for every cache on the way, and a
// stable URL can retain a cached error even after a deploy.
export function versionedURL(file: string, publicDir = "public"): string {
  const version = createHash("sha256").update(readFileSync(`${publicDir}/${file}`)).digest("hex").slice(0, 12);
  return `/${file}?v=${version}`;
}
