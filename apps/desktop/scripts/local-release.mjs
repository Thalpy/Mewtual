// Fast Windows-only manual-update preview release. No CI dispatch.
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { resolve, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
const desktop = fileURLToPath(new URL("../", import.meta.url));
const root = resolve(desktop, "../..");
const repo = "Thalpy/Mewtual";
const args = new Set(process.argv.slice(2));
const allowed = ["--skip-tests", "--publish", "--help"];
function run(cmd, argv, cwd = root, capture = false) {
  const r = spawnSync(cmd, argv, { cwd, encoding: "utf8", stdio: capture ? ["ignore", "pipe", "pipe"] : "inherit" });
  if (r.error || r.status !== 0) throw new Error(cmd + " failed: " + (r.error?.message ?? r.stderr ?? r.status));
  return capture ? r.stdout.trim() : "";
}
const git = (...a) => run("git", a, root, true);
const gh = (...a) => run("gh", a, root, true);
const read = p => readFileSync(join(root, p), "utf8");
const json = p => JSON.parse(read(p));
function clean() {
  if (git("status", "--porcelain", "--untracked-files=all")) throw new Error("Commit or remove working-tree changes before releasing.");
}
function main() {
  if (args.has("--help")) {
    console.log("npm --prefix apps/desktop run local-release -- [--skip-tests] [--publish]\nBuild current committed Windows preview version; upload a draft unless --publish is supplied.");
    return;
  }
  for (const arg of args) if (!allowed.includes(arg)) throw new Error("Unknown option: " + arg);
  if (process.platform !== "win32") throw new Error("This release path builds Windows NSIS installers only.");
  clean();
  const sha = git("rev-parse", "HEAD");
  gh("auth", "status");
  const remote = git("remote", "get-url", "origin");
  if (!/^(https:\/\/github\.com\/|git@github\.com:)Thalpy\/Mewtual(?:\.git)?$/i.test(remote)) throw new Error("Unexpected origin: " + remote);
  git("fetch", "origin", "main");
  if (git("rev-parse", "FETCH_HEAD") !== sha) throw new Error("Release requires HEAD to equal origin/main. Push or update first.");
  const conf = json("apps/desktop/src-tauri/tauri.conf.json");
  const version = conf.version;
  if (!/^0\.3\.0-alpha\.(0|[1-9]\d*)$/.test(version)) throw new Error("Expected a 0.3.0 alpha preview version.");
  if (conf.productName !== "Mewtual Chat V2 Preview" || conf.identifier !== "com.catcoms.desktop.chat-v2-preview" || conf.mainBinaryName !== "mewtual-chat-v2-preview" || conf.bundle?.windows?.bundleVCRuntime !== true || conf.bundle?.createUpdaterArtifacts === true || conf.plugins?.updater?.pubkey !== "" || !Array.isArray(conf.plugins?.updater?.endpoints) || conf.plugins.updater.endpoints.length) throw new Error("Unexpected preview identity or updater policy.");
  const pkg = json("apps/desktop/package.json");
  const lock = json("apps/desktop/package-lock.json");
  const cargo = read("apps/desktop/src-tauri/Cargo.toml").match(/^version = "([^"]+)"/m)?.[1];
  const cargoLock = read("apps/desktop/src-tauri/Cargo.lock").match(/^name = "mewtual-desktop"\r?\nversion = "([^"]+)"/m)?.[1];
  if ([pkg.version, lock.version, lock.packages[""]?.version, cargo, cargoLock].some(v => v !== version)) throw new Error("Version files disagree.");
  for (const p of ["Cargo.lock", "apps/desktop/src-tauri/Cargo.lock"]) {
    const versions = [...read(p).matchAll(/^name = "snow"\r?\nversion = "([^"]+)"/gm)].map(m => m[1]);
    if (versions.length !== 1 || versions[0] !== "0.10.2") throw new Error("Unexpected snow dependency in " + p);
  }
  if (!read("apps/desktop/src-tauri/src/native_text.rs").split(/\r?\n/).includes("const ENABLED: bool = true;")) throw new Error("Native preview is disabled.");
  const tag = "v" + version;
  function unclaimed() {
    const releases = gh("api", "repos/" + repo + "/releases", "--paginate", "--jq", ".[] | .tag_name").split(/\r?\n/);
    if (releases.includes(tag) || git("ls-remote", "--tags", "origin", "refs/tags/" + tag)) throw new Error("Release or tag already exists: " + tag);
  }
  unclaimed();
  // Invoke npm through cmd.exe on Windows; all arguments here are fixed literals.
  const npm = (...a) => run("cmd.exe", ["/d", "/s", "/c", "npm " + a.join(" ")], desktop);
  npm("ci");
  if (!args.has("--skip-tests")) { npm("test"); npm("run", "check"); }
  // Keep Rust target cache, but remove stale installers before bundling.
  const metadata = JSON.parse(run("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1", "--manifest-path", join(desktop, "src-tauri", "Cargo.toml")], desktop, true));
  const bundle = join(metadata.target_directory, "release", "bundle", "nsis");
  rmSync(bundle, { recursive: true, force: true });
  npm("run", "tauri", "--", "build", "--bundles", "nsis", "--", "--locked");
  const installers = readdirSync(bundle).filter(n => n.endsWith("-setup.exe") && n.includes(version));
  if (installers.length !== 1) throw new Error("Expected exactly one freshly built installer for " + version);
  const installer = join(bundle, installers[0]);
  if (!statSync(installer).isFile() || !statSync(installer).size) throw new Error("Empty installer.");
  clean();
  if (git("rev-parse", "HEAD") !== sha) throw new Error("HEAD changed during build.");
  unclaimed();
  const digest = createHash("sha256").update(readFileSync(installer)).digest("hex");
  const notes = "Windows-only manual-update Chat V2 preview.\nSource commit: " + sha + "\nInstaller SHA-256: " + digest + "\nBuilt locally; full cross-platform release CI was not run.";
  console.log(gh("release", "create", tag, installer, "--repo", repo, "--target", sha, "--title", "Mewtual " + tag + " (Windows Preview)", "--notes", notes, "--draft", "--prerelease", "--latest=false"));
  const release = JSON.parse(gh("release", "view", tag, "--repo", repo, "--json", "isDraft,isPrerelease,targetCommitish,assets,url"));
  if (!release.isDraft || !release.isPrerelease || release.targetCommitish !== sha || release.assets.length !== 1 || release.assets[0].name !== installers[0] || release.assets[0].size !== statSync(installer).size) throw new Error("Draft verification failed; inspect the draft before publishing.");
  if (args.has("--publish")) gh("release", "edit", tag, "--repo", repo, "--draft=false", "--prerelease", "--latest=false");
  console.log(release.url);
}
try { main(); } catch (e) { console.error(e.message); process.exitCode = 1; }
