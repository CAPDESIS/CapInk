import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

// Build-time only. A stable URL can retain a cached error even after a deploy.
const icon = readFileSync("public/favicon.svg");
const version = createHash("sha256").update(icon).digest("hex").slice(0, 12);
export const faviconURL = `/favicon.svg?v=${version}`;
