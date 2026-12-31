import test from "node:test";
import assert from "node:assert/strict";
import { nativeJoinView, type NativeJoinInput } from "./native-join-view.ts";

const base: NativeJoinInput = { invite: "", host: "", displayName: "Rowan", reviewing: false, joining: false, busy: false, reviewed: false, error: "" };
const view = (over: Partial<NativeJoinInput>) => nativeJoinView({ ...base, ...over });

test("an empty form waits for an invite and cannot be submitted", () => {
  const v = view({});
  assert.equal(v.phase, "idle");
  assert.equal(v.status, "waiting for an invite");
  assert.equal(v.route.label, "paste an invite and press Review");
  assert.deepEqual(v.button, { label: "Review invite", disabled: true });
  assert.deepEqual(view({ invite: "   " }).button, { label: "Review invite", disabled: true });
});

test("a pasted invite is reviewed first and never joins directly", () => {
  const v = view({ invite: "abcd" });
  assert.deepEqual(v.button, { label: "Review invite", disabled: false });
  assert.equal(v.route.state, "idle");
});

test("a review in flight blocks a second press and shows the invite check", () => {
  const v = view({ invite: "abcd", reviewing: true });
  assert.equal(v.phase, "dialling");
  assert.equal(v.status, "reading invite");
  assert.equal(v.route.state, "active");
  assert.deepEqual(v.button, { label: "Reviewing invite…", disabled: true });
});

test("a reviewed invite needs the founder's IP address and a display name before joining", () => {
  assert.deepEqual(view({ invite: "abcd", reviewed: true }).button, { label: "Join directly", disabled: true });
  assert.equal(view({ invite: "abcd", reviewed: true }).status, "needs the founder's IP address");
  assert.deepEqual(view({ invite: "abcd", reviewed: true, host: "203.0.113.4", displayName: " " }).button.disabled, true);
  const ready = view({ invite: "abcd", reviewed: true, host: "203.0.113.4" });
  assert.deepEqual(ready.button, { label: "Join directly", disabled: false });
  assert.equal(ready.status, "ready to join");
  assert.equal(ready.route.label, "direct to the founder's IP address");
});

test("a join in flight is shown as dialling the founder and cannot be repeated", () => {
  const v = view({ invite: "abcd", reviewed: true, host: "203.0.113.4", joining: true, busy: true });
  assert.equal(v.phase, "dialling");
  assert.equal(v.route.state, "active");
  assert.deepEqual(v.button, { label: "Joining…", disabled: true });
});

test("another start-surface operation holding busy disables the button", () => {
  assert.equal(view({ invite: "abcd", busy: true }).button.disabled, true);
});

test("a review failure is attributed to the invite, a join failure to the dial", () => {
  const unread = view({ invite: "abcd", error: "Enter a Chat V2 invitation." });
  assert.equal(unread.phase, "failed");
  assert.equal(unread.failedOnInvite, true);
  assert.equal(unread.headline, "This invite could not be read");
  assert.equal(unread.route.state, "failed");
  assert.deepEqual(unread.button, { label: "Review invite", disabled: false });
  const refused = view({ invite: "abcd", reviewed: true, host: "203.0.113.4", error: "This Chat V2 invite has expired." });
  assert.equal(refused.failedOnInvite, false);
  assert.equal(refused.headline, "The join did not complete");
  assert.deepEqual(refused.button, { label: "Join directly", disabled: false });
});

test("an in-flight operation outranks a stale error", () => {
  assert.equal(view({ invite: "abcd", error: "old", reviewing: true }).phase, "dialling");
  assert.equal(view({ invite: "abcd", reviewed: true, host: "h", error: "old", joining: true }).phase, "dialling");
});

test("no state claims a connection the app never observed", () => {
  for (const over of [{}, { invite: "a" }, { invite: "a", reviewing: true }, { invite: "a", reviewed: true, host: "h" }, { invite: "a", joining: true }, { invite: "a", error: "x" }]) {
    assert.notEqual(view(over).phase as string, "connected");
  }
});
