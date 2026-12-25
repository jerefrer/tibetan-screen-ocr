import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_HEIGHT, MIN_HEIGHT, openingHeight } from "../src/height";

test("should open at the default height when none was kept", () => {
  assert.equal(openingHeight(null, 1000), DEFAULT_HEIGHT);
});

test("should open at the user's height when one was kept", () => {
  assert.equal(openingHeight("850", 1000), 850);
});

test("should fit the screen when the wanted height is too tall for it", () => {
  assert.equal(openingHeight("850", 700), 640);
  assert.equal(openingHeight(null, 700), 640);
});

test("should not go under the smallest height when the screen is tiny or the kept value is", () => {
  assert.equal(openingHeight(null, 400), MIN_HEIGHT);
  assert.equal(openingHeight("12", 1000), MIN_HEIGHT);
});

test("should open at the default height when the kept value is not a number", () => {
  assert.equal(openingHeight("tall", 1000), DEFAULT_HEIGHT);
});
