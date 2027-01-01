// Test-harness ownership: normal completion and signals share an actual exit join.
import { spawnSync } from "node:child_process";
import { readFileSync, readdirSync, rmSync } from "node:fs";
import { basename, dirname, resolve } from "node:path";
const live = child => child?.pid && child.exitCode === null && child.signalCode === null;
// Keep Chromium in the launcher's POSIX group for its outer killpg
// fallback. On Linux walk only this child's descendants, including children
// forked by non-main threads. Recheck the parent and birth tick before
// signalling a descendant so an exited process does not leave a stale PID.
function linuxDescendants(pid) {
  const read = (operation, absent) => {
    try { return operation(); } catch (error) {
      if (error.code === "ENOENT" || error.code === "ESRCH") return absent;
      throw error;
    }
  };
  const identity = child => read(() => {
    const stat = readFileSync(`/proc/${child}/stat`, "utf8");
    const fields = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
    return { parent: Number(fields[1]), start: fields[19] };
  }, null);
  const tasks = `/proc/${pid}/task`;
  for (const tid of read(() => readdirSync(tasks), [])) {
    const children = read(() => readFileSync(`${tasks}/${tid}/children`, "utf8"), "");
    for (const child of children.trim().split(/\s+/).map(Number)) {
      if (!Number.isSafeInteger(child) || child <= 1) continue;
      const owned = identity(child);
      if (owned?.parent !== pid || !owned.start) continue;
      linuxDescendants(child);
      const current = identity(child);
      if (current?.parent === pid && current.start === owned.start) {
        read(() => process.kill(child, "SIGKILL"), false);
      }
    }
  }
}

function terminate(child) {
  if (!live(child)) return;
  if (process.platform === "win32") {
    const result = spawnSync("taskkill", ["/F", "/T", "/PID", String(child.pid)], {
      windowsHide: true, stdio: "ignore", timeout: 10_000,
    });
    if (result.error || result.status !== 0) throw new Error("Owned RTC browser kill failed");
  } else {
    try {
      if (process.platform === "linux") linuxDescendants(child.pid);
    } finally {
      if (!child.kill("SIGKILL")) throw new Error("Owned RTC browser kill refused");
    }
  }
}
function exited(child, milliseconds) {
  if (!live(child)) return Promise.resolve();
  return new Promise((yes, no) => {
    const finish = () => { clearTimeout(timer); child.removeListener("exit", finish); yes(); };
    const timer = setTimeout(() => { child.removeListener("exit", finish); no(new Error("Owned RTC browser did not exit")); }, milliseconds);
    child.once("exit", finish);
  });
}
export function ownedRtcBrowserCleanup({ getChild, getSocket, server, profile, target,
    kill = terminate, remove = path => rmSync(path, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 }), waitMs = 5000 }) {
  let completion = null;
  return function cleanup() {
    // Publish before any socket/child/server callback can reenter.
    return completion ??= Promise.resolve().then(async () => {
      let failure = null;
      try { getSocket()?.close(); } catch (error) { failure = error; }
      const child = getChild();
      if (live(child)) {
        const joined = exited(child, waitMs); // Register BEFORE requesting termination.
        let refused = null;
        try { kill(child); } catch (error) { refused = error; }
        try { await joined; } catch (error) { failure ??= refused ?? error; }
        // A racing normal exit can make taskkill refuse. Actual exit, rather than
        // command submission, is the oracle; never retry against that old PID.
      }
      try {
        server.closeAllConnections();
        await new Promise((yes, no) => {
          const timer = setTimeout(() => no(new Error("Owned RTC server did not close")), Math.min(waitMs, 2000));
          server.close(error => { clearTimeout(timer); error && error.code !== "ERR_SERVER_NOT_RUNNING" ? no(error) : yes(); });
        });
      } catch (error) { failure ??= error; }
      if (!failure) {
        if (dirname(resolve(profile)) !== resolve(target) || !basename(profile).startsWith("voice-rtc-edge-"))
          throw new Error("RTC profile cleanup escaped its owned target");
        remove(profile);
      }
      if (failure) throw failure;
    });
  };
}
export function installRtcBrowserSignals(cleanup, host = process, report = console.error) {
  let ending = false;
  const end = code => {
    if (ending) return;
    ending = true;
    Promise.resolve().then(cleanup).then(() => host.exit(code), error => { report(error); host.exit(1); });
  };
  const interrupt = () => end(130), terminate = () => end(143);
  host.on("SIGINT", interrupt); host.on("SIGTERM", terminate);
  return () => { host.removeListener("SIGINT", interrupt); host.removeListener("SIGTERM", terminate); };
}

// The parent may abort when no command is being read, including during a
// hung Runtime.evaluate. Do not depend on another relay call or page event.
// Exit only after the same idempotent cleanup used by normal shutdown.
export function watchRtcBrowserParent({ input, output, cleanup, timeoutMs, host = process }) {
  let aborted = false;
  function abort() {
    if (aborted) return;
    aborted = true;
    Promise.resolve().then(cleanup).then(() => host.exit(1), () => {
      console.error("Owned RTC browser cleanup failed");
      host.exit(1);
    });
  }
  input.on("end", abort);
  input.on("close", abort);
  input.on("error", abort);
  output.on("error", abort);
  const timer = timeoutMs ? setTimeout(abort, timeoutMs) : null;
  if (input.readableEnded || input.destroyed || output.destroyed) abort();
  return {
    get aborted() { return aborted; },
    dispose() {
      clearTimeout(timer);
      input.off("end", abort);
      input.off("close", abort);
      input.off("error", abort);
      output.off("error", abort);
    },
  };
}
