import assert from "node:assert/strict";
import test from "node:test";
import { nativeWikiRequests, retryWorkspaceRequest } from "./native-wiki-requests.ts";

test("a newer Wiki save waits for a busy older save and repeated presses share it", async () => {
  const jobs = nativeWikiRequests(), landed: string[] = [];
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  const a = jobs.save("Home", "first", async () => { await gate; landed.push("first"); return false; });
  const b = jobs.save("Home", "last", async () => { landed.push("last"); return false; });
  const repeat = jobs.save("Home", "last", async () => { throw Error("duplicate save"); });
  assert.equal(b, repeat);
  assert.deepEqual(landed, []);
  release();
  await Promise.all([a, b, repeat]);
  assert.deepEqual(landed, ["first", "last"]);
});

test("closing the view abandons queued edits and releases coalesced reads", async () => {
  const jobs = nativeWikiRequests();
  let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  const first = jobs.save("Home", "old", async () => { await gate; return false; });
  const queued = jobs.save("Home", "queued", async () => { throw Error("retired edit executed"); });
  const read = jobs.read("Home", () => gate);
  assert.equal(jobs.read("Home", () => Promise.reject(Error("repeated read"))), read);
  jobs.retire();
  await assert.rejects(queued, /selected Wiki changed/);
  assert.equal(await jobs.read("Home", async () => "new vault"), "new vault");
  release();
  await Promise.all([first, read]);
});

test("remote catch-up reads once plus the latest visible revision and retires on lock", async () => {
  const jobs = nativeWikiRequests();
  let visible = false, reads = 0, release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  const run = async () => { reads++; await held; };
  await jobs.changed(() => visible, run);
  assert.equal(reads, 0);
  visible = true;
  const result = jobs.changed(() => visible, run);
  await Promise.resolve();
  for (let i = 0; i < 64; i++) assert.equal(jobs.changed(() => visible, run), result);
  assert.equal(reads, 1);
  release();
  await result;
  assert.equal(reads, 2);
  const closing = jobs.changed(() => visible, async () => {
    reads++;
    void jobs.changed(() => visible, run);
    jobs.retire();
    visible = false;
  });
  await closing;
  assert.equal(reads, 3);
});

test("busy workspace requests retry the original operation and stop when its membership retires", async () => {
  const calls: string[] = [], delays: number[] = [];
  const send = async () => {
    calls.push("original nonce");
    if (calls.length <= 2) throw new Error("Chat membership is busy. Retry the request.");
    return 7;
  };
  assert.equal(await retryWorkspaceRequest(() => true, send, async ms => { delays.push(ms); }), 7);
  assert.deepEqual(delays, [50, 100]);
  assert.deepEqual(calls, Array(3).fill("original nonce"));
  let current = true, attempts = 0;
  await assert.rejects(retryWorkspaceRequest(() => current, async () => {
    attempts++; throw new Error("Chat membership is busy.");
  }, async () => { current = false; }), /selected workspace changed/);
  assert.equal(attempts, 1);
  await assert.rejects(retryWorkspaceRequest(() => true, async () => {
    throw new Error("invalid Studio frame");
  }, async () => assert.fail("invalid input must not retry")), /invalid Studio frame/);
});

test("opening pages reuses only the current completed Wiki summary", async () => {
  const jobs = nativeWikiRequests();
  let count = 0;
  const load = async () => ++count;
  assert.equal(await jobs.read("vault/1", load, "refresh"), 1);
  assert.equal(await jobs.read("vault/1", load, "reuse"), 1);
  assert.equal(await jobs.read("vault/1", load, "refresh"), 2);
  assert.equal(await jobs.read("vault/2", load, "reuse"), 3);
  await jobs.read("vault/3", load, "refresh", () => false);
  assert.equal(await jobs.read("vault/3", load, "reuse"), 5, "pending review requires a live clock projection");
  await assert.rejects(jobs.read("vault/3", async () => { throw Error("changed"); }, "refresh"));
  assert.equal(await jobs.read("vault/3", load, "reuse"), 6);
  jobs.retire();
  assert.equal(await jobs.read("vault/3", load, "reuse"), 7);
});

test("a lost peer notice cannot extend a completed summary across subsequent visits", async () => {
  let now = 100, body = "first";
  const jobs = nativeWikiRequests(() => now);
  const read = () => Promise.resolve(body);
  assert.equal(await jobs.read("same generation", read, "refresh"), "first");
  body = "peer edit";
  now += 4_999;
  assert.equal(await jobs.read("same generation", read, "reuse"), "first");
  now++;
  assert.equal(await jobs.read("same generation", read, "reuse"), "peer edit");
});
