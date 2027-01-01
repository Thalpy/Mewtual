import assert from "node:assert/strict";
import test from "node:test";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from "node:fs";
import { PassThrough } from "node:stream";
import { fileURLToPath } from "node:url";
import { EventEmitter, once } from "node:events";
import { resolve } from "node:path";
import { ownedRtcBrowserCleanup, installRtcBrowserSignals, watchRtcBrowserParent } from "./voice-rtc-browser-process.mjs";
const turn = () => new Promise(yes => setImmediate(yes));
function fixture(alreadyExited = false, killHook = () => {}, waitMs = 5000) {
  const child = Object.assign(new EventEmitter(), { pid: 1234, exitCode: alreadyExited ? 0 : null, signalCode: null });
  let killed = 0, removed = 0, closed = 0;
  const target = resolve("target"), profile = resolve(target, "voice-rtc-edge-owned");
  const server = { closeAllConnections() {}, close(done) { closed++; done(); } };
  const cleanup = ownedRtcBrowserCleanup({ getChild: () => child, getSocket: () => ({ close() {} }), server, profile, target,
    kill(original) { assert.equal(original, child); killed++; killHook(); },
    remove() { assert.notEqual(child.exitCode, null, "profile follows actual exit"); removed++; }, waitMs,
  });
  return { child, cleanup, counts: () => ({ killed, removed, closed }), exit() { child.exitCode = 0; child.emit("exit", 0); } };
}
test("RTC cleanup coalesces repeated calls and joins actual child exit before removal", async () => {
  const f = fixture(), first = f.cleanup(); assert.equal(f.cleanup(), first);
  await turn(); assert.deepEqual(f.counts(), { killed: 1, removed: 0, closed: 0 });
  f.exit(); await first; await f.cleanup(); assert.deepEqual(f.counts(), { killed: 1, removed: 1, closed: 1 });
});
test("an already exited browser never causes a kill against its stale PID", async () => {
  const f = fixture(true); await f.cleanup(); assert.deepEqual(f.counts(), { killed: 0, removed: 1, closed: 1 });
});
test("failed kill/exit cleanup fails visibly and preserves the profile", async () => {
  const f = fixture(false, () => { throw new Error("kill refused"); }, 20);
  await assert.rejects(f.cleanup(), /kill refused/); assert.deepEqual(f.counts(), { killed: 1, removed: 0, closed: 1 });
});
for (const signal of ["SIGINT", "SIGTERM"]) test(`${signal} joins SAME cleanup once, including repeated interruption`, async () => {
  const f = fixture(), host = new EventEmitter(), codes = []; host.exit = code => codes.push(code);
  const remove = installRtcBrowserSignals(f.cleanup, host, error => assert.fail(String(error)));
  host.emit(signal); host.emit(signal); await turn();
  assert.deepEqual(f.counts(), { killed: 1, removed: 0, closed: 0 }); assert.deepEqual(codes, []);
  f.exit(); await f.cleanup(); await turn(); assert.deepEqual(codes, [signal === "SIGINT" ? 130 : 143]);
  assert.deepEqual(f.counts(), { killed: 1, removed: 1, closed: 1 });
  remove(); assert.equal(host.listenerCount("SIGINT"), 0); assert.equal(host.listenerCount("SIGTERM"), 0);
});

test("an already closed parent cancels before browser launch, and shutdown joins only once", async () => {
  const f = fixture(true), input = new PassThrough(), output = new PassThrough();
  input.destroy();
  const codes = [];
  const owner = watchRtcBrowserParent({ input, output, cleanup: f.cleanup, host: { exit: code => codes.push(code) } });
  output.emit("error", new Error("pipe closed"));
  await turn();
  assert.ok(owner.aborted);
  assert.deepEqual(codes, [1]);
  assert.deepEqual(f.counts(), { killed: 0, removed: 1, closed: 1 });
  owner.dispose();
  assert.equal(input.listenerCount("end"), 0);
  assert.equal(output.listenerCount("error"), 0);
});

// Use real OS children without requiring a browser installation in the unit
// suite. The fake browser and its renderer have no voluntary shutdown path
// before the test deadline. The renderer outlives a direct-child-only kill.
function processRunning(pid) {
  try {
    process.kill(pid, 0);
    if (process.platform !== "linux") return true;
    const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
    return stat[stat.lastIndexOf(")") + 2] !== "Z";
  } catch (error) {
    if (error.code === "ESRCH" || error.code === "ENOENT") return false;
    throw error;
  }
}

if (["win32", "linux"].includes(process.platform)) {
  for (const trigger of ["parent EOF", "deadline"]) {
    test(`RTC ${trigger} reaps a stalled browser tree and removes its profile`, { timeout: 24000 }, async t => {
      const target = fileURLToPath(new URL("../../../target/", import.meta.url));
      mkdirSync(target, { recursive: true });
      const profile = mkdtempSync(resolve(target, "voice-rtc-edge-"));
      const browser = spawn(process.execPath, ["-e", `
        const renderer = require("node:child_process").spawn(
          process.execPath, ["-e", "setTimeout(() => {}, 30000)"], { windowsHide: true, stdio: "ignore" });
        renderer.once("spawn", () => process.send(renderer.pid));
        setTimeout(() => {}, 30000);
      `], { windowsHide: true, stdio: ["ignore", "ignore", "ignore", "ipc"] });
      const cleanup = ownedRtcBrowserCleanup({
        getChild: () => browser, getSocket: () => undefined, profile, target, waitMs: 15000,
        server: { closeAllConnections() {}, close(done) { done(); } },
      });
      t.after(cleanup);
      const [renderer] = await once(browser, "message", { signal: AbortSignal.timeout(5000) });
      assert.ok(processRunning(browser.pid) && processRunning(renderer));
      const input = new PassThrough(), output = new PassThrough(), exit = Promise.withResolvers();
      input.resume();
      const owner = watchRtcBrowserParent({
        input, output, cleanup, host: { exit: exit.resolve },
        timeoutMs: trigger === "deadline" ? 15 : undefined,
      });
      t.after(() => owner.dispose());
      if (trigger === "parent EOF") input.end();
      assert.equal(await exit.promise, 1);
      assert.ok(owner.aborted);
      assert.equal(processRunning(browser.pid), false);
      assert.equal(processRunning(renderer), false);
      assert.equal(existsSync(profile), false);
    });
  }
}
