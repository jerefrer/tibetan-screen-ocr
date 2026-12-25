import assert from "node:assert/strict";
import { test } from "node:test";
import { type Situation, firstStep, mustResumeDownload, steps } from "../src/guide";

const mac: Situation = { saved: "welcome", asksPermission: true, permitted: false, modelReady: false, downloading: false, partial: false };

test("should start at the welcome when nothing is installed", () => {
  assert.equal(firstStep(mac), "welcome");
});

test("should move on to the try-out when the restart has settled the permission", () => {
  assert.equal(firstStep({ ...mac, saved: "permission", permitted: true, modelReady: true }), "try");
});

test("should stay on the permission when it is still missing after a restart", () => {
  assert.equal(firstStep({ ...mac, saved: "permission", modelReady: true }), "permission");
});

test("should go back to the model when nothing was ever downloaded", () => {
  assert.equal(firstStep({ ...mac, saved: "permission", permitted: true }), "model");
});

test("should carry on with a download that the restart cut short", () => {
  const cut: Situation = { ...mac, saved: "permission", permitted: true, partial: true };
  assert.equal(mustResumeDownload(cut), true);
  assert.equal(firstStep(cut), "try");
});

test("should not download by itself when the user is still on the model step", () => {
  assert.equal(mustResumeDownload({ ...mac, saved: "model", partial: true }), false);
});

test("should open on the model when a finished guide comes back because the model has gone", () => {
  assert.equal(firstStep({ ...mac, saved: null }), "model");
  assert.equal(firstStep({ ...mac, saved: null, modelReady: true }), "welcome");
});

test("should come back to the notifications when the app quit there", () => {
  assert.equal(firstStep({ ...mac, saved: "notify", permitted: true, modelReady: true }), "notify");
});

test("should have no permission step when the OS asks for none", () => {
  assert.deepEqual(steps(false), ["welcome", "model", "try", "ready"]);
  assert.equal(firstStep({ ...mac, saved: "permission", asksPermission: false, modelReady: true }), "try");
});
