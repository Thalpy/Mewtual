import assert from "node:assert/strict";
import test from "node:test";
import { changeNativeLabel, readNativeLabels, type NativeLocalLabels } from "./native-local-labels.ts";
import { planLegacyReadMarkMigration, sanitizeUiContinuity } from "./ui-continuity.ts";

const a = "ab".repeat(32), b = "cd".repeat(32);

test("server and personal labels survive sealed continuity, migration and independent resets", () => {
  let labels = changeNativeLabel({}, a, "personal", "  Rowan  ");
  labels = changeNativeLabel(labels, b, "server", "Another group");
  labels = changeNativeLabel(labels, a, "server", "Panda Posse");
  for (const version of [1, 4]) {
    const restored = sanitizeUiContinuity({ version, nativeLocalLabels: labels });
    assert.deepEqual(restored.nativeLocalLabels, labels);
    assert.deepEqual(planLegacyReadMarkMigration(restored, '{"1:2":123}').state.nativeLocalLabels, labels);
  }
  const reset = changeNativeLabel(labels, a, "server", "");
  assert.deepEqual(reset[a], { personal: "Rowan" });
  assert.deepEqual(changeNativeLabel(reset, a, "personal", ""), { [b]: { server: "Another group" } });
  assert.equal(labels[a].server, "Panda Posse");
});

test("private labels reject stale row IDs, control characters and oversized records", () => {
  assert.deepEqual(readNativeLabels({ 1: { personal: "Other vault" }, [a]: { server: "a".repeat(65), personal: "Rowan" }, [b]: { server: "hi\nthere" } }), { [a]: { personal: "Rowan" } });
  for (const value of ["a".repeat(65), "ab\rxy", "xy\0a"]) {
    assert.throws(() => changeNativeLabel({}, a, "personal", value));
  }
  assert.throws(() => changeNativeLabel({}, "1", "personal", "Rowan"));
  const full: NativeLocalLabels = Object.fromEntries(Array.from({ length: 256 }, (_, i) => [i.toString(16).padStart(64, "0"), { server: "Kept" }]));
  assert.throws(() => changeNativeLabel(full, a, "server", "Extra"));
  const smaller = changeNativeLabel(full, "0".repeat(64), "server", "");
  assert.equal(changeNativeLabel(smaller, a, "server", "Extra")[a].server, "Extra");
});
