import test from "node:test";
import assert from "node:assert/strict";
import {initialServerProfile,memberProfile} from "./native-server-profile.ts";

test("profiles require a matching admission, full device identity and projected signer", () => {
  const record = {admission:"ab".repeat(32),identity:"cd".repeat(32),signer:"ef".repeat(32),version:"01".repeat(32),profile:initialServerProfile("Meower")};
  assert.equal(memberProfile(record, record, record.signer)?.name,"Meower");
  assert.equal(memberProfile(record,{...record, admission:"00".repeat(32)},record.signer),undefined);
  assert.equal(memberProfile(record,{...record, identity:record.identity.slice(0,16)},record.signer),undefined);
  assert.equal(memberProfile(record,record,record.signer.slice(0,16)),undefined);
  assert.equal(memberProfile(record,undefined),undefined);
});
