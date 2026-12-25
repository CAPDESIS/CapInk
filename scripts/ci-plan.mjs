import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";

function target(label, os, triple, rosetta = false) {
  const ext = os.startsWith("windows-") ? ".exe" : "";
  return { label, os, target: triple, ext, asset: "capink-" + label + ext, rosetta };
}

export function plan(event, paths, headRef) {
  if (event !== "push" && (event !== "pull_request" || !Array.isArray(paths))) {
    throw new Error("Missing PR diff or unknown event");
  }
  if (event === "pull_request" && (typeof headRef !== "string" || !headRef.trim())) {
    throw new Error("Missing PR head ref");
  }
  const mac = target("macos-arm64", "macos-latest", "aarch64-apple-darwin");
  if (event === "push" || headRef.startsWith("fleet-release/") || paths.some((path) =>
    path === ".github/workflows/ci.yml" || path.startsWith(".github/actions/ci-build/") ||
    path.startsWith("scripts/ci-plan."))) {
    mac.extra = target("macos-x86_64", mac.os, "x86_64-apple-darwin", true);
  }
  return [
    target("windows-x86_64", "windows-latest", "x86_64-pc-windows-msvc"),
    target("windows-arm64", "windows-11-arm", "aarch64-pc-windows-msvc"),
    target("linux-x86_64", "ubuntu-latest", "x86_64-unknown-linux-gnu"),
    target("linux-arm64", "ubuntu-24.04-arm", "aarch64-unknown-linux-gnu"),
    mac,
  ];
}

// The macOS coverage worker also runs Clippy and the planned binaries.
export function partition(legs) {
  const matrix = legs.filter((leg) => !leg.os.startsWith("macos-"));
  const apple = legs.filter((leg) => leg.os === "macos-latest");
  if (legs.length !== 5 || matrix.length !== 4 || apple.length !== 1 ||
      apple[0].target !== "aarch64-apple-darwin") {
    throw new Error("Incomplete CI matrix");
  }
  return { matrix, mac: apple[0] };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const event = process.env.GITHUB_EVENT_NAME;
  let paths;
  if (event === "pull_request") {
    // Compare the actual merge result to its first parent. Include deleted/renamed inputs.
    const git = (...args) => execFileSync("git", args, { encoding: "utf8" });
    if (git("rev-parse", "HEAD^1").trim() !== process.env.PR_BASE ||
        git("rev-parse", "HEAD^2").trim() !== process.env.PR_HEAD) {
      throw new Error("PR merge parents changed");
    }
    paths = git("diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD").split("\0");
  }
  const { matrix, mac } = partition(plan(event, paths, process.env.GITHUB_HEAD_REF));
  console.log("matrix=" + JSON.stringify(matrix));
  console.log("mac=" + JSON.stringify(mac));
}
