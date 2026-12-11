import test from "node:test";
import assert from "node:assert/strict";
import { NativeRemovalRecovery } from "./native-removal-recovery.ts";

test("only the current native pending removal runs, with a cooldown after an actual attempt", t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let now = 500, current = true, attempts = 0;
  const recovery = new NativeRemovalRecovery(() => now);
  const schedule = (admission = "ab".repeat(32)) =>
    recovery.schedule(admission, () => current, () => { attempts++; });
  for (const invalid of ["", "local", "00".repeat(32), "AB".repeat(32)]) assert.equal(schedule(invalid), undefined);
  const cancel = schedule();
  cancel?.();
  current = false;
  schedule();
  t.mock.timers.tick(0);
  assert.equal(attempts, 0, "locking or replacing the roster cancels its pending work");
  current = true;
  schedule();
  t.mock.timers.tick(0);
  assert.equal(attempts, 1);
  now += 1000;
  schedule();
  t.mock.timers.tick(13999);
  assert.equal(attempts, 1, "rereading a pending journal cannot spin after a busy reply");
  now += 14000;
  t.mock.timers.tick(1);
  assert.equal(attempts, 2);
  recovery.reset();
  schedule();
  t.mock.timers.tick(0);
  assert.equal(attempts, 3);
});
