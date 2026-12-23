import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export function verifyReport(report) {
  if (report.passed !== true || !Array.isArray(report.checks) ||
      !Number.isSafeInteger(report.bench_segments_per_sec) || report.bench_segments_per_sec <= 0) {
    throw new Error("Missing or failed smoke and benchmark report");
  }
  const required = new Set(["P01", "P02", "P03", "P04", "P05", "P06", "P07", "P08", "P09"]);
  for (const row of report.checks) {
    if (!Array.isArray(row) || typeof row[0] !== "string" || row[1] !== true) {
      throw new Error("Invalid or failed smoke check");
    }
    for (const part of row[0].split("_")) {
      if (!/^P\d\d$/.test(part)) break;
      required.delete(part);
    }
  }
  if (required.size) throw new Error("Missing benchmark checks " + [...required].join(", "));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  verifyReport(JSON.parse(readFileSync(process.argv[2], "utf8")));
}
