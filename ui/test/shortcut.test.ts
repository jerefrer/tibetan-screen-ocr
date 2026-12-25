import assert from "node:assert/strict";
import { test } from "node:test";
import { shortcutKeys } from "../src/i18n";
import { acceleratorFrom } from "../src/shortcut";

const press = (code: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  code, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...mods,
});

test("should show the default keys in the order each OS writes them", () => {
  assert.deepEqual(shortcutKeys("Command+Control+Alt+T", true), ["⌃", "⌥", "⌘", "T"]);
  assert.deepEqual(shortcutKeys("CommandOrControl+Alt+Shift+T", true), ["⌥", "⇧", "⌘", "T"]);
  assert.deepEqual(shortcutKeys("Control+Alt+Shift+T", false), ["Ctrl", "Alt", "Shift", "T"]);
});

test("should record the physical key when Option changes the letter it types", () => {
  assert.equal(acceleratorFrom(press("KeyT", { metaKey: true, ctrlKey: true, altKey: true })), "Command+Control+Alt+T");
});

test("should refuse keys that would steal ordinary typing", () => {
  assert.equal(acceleratorFrom(press("KeyT", { shiftKey: true })), "bare");
});

test("should wait when only modifiers are down", () => {
  assert.equal(acceleratorFrom(press("MetaLeft", { metaKey: true })), null);
});
