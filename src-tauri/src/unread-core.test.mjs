import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const code = readFileSync(new URL("./unread-core.js", import.meta.url), "utf8");
const ctx = vm.createContext({});
vm.runInContext(code, ctx);
const core = ctx.__imUnreadCore;

function node(text, children = []) {
  return { textContent: text, children };
}

function row({ hasImage = true, markers = [] } = {}) {
  return {
    querySelector(selector) {
      return hasImage && selector === "img" ? {} : null;
    },
    querySelectorAll() {
      return markers;
    },
  };
}

test("shouldScanPath covers inbox and threads but not requests", () => {
  assert.equal(core.shouldScanPath("/direct/inbox/"), true);
  assert.equal(core.shouldScanPath("/direct/inbox"), true);
  assert.equal(core.shouldScanPath("/direct/t/17848346265289079/"), true);
  assert.equal(core.shouldScanPath("/direct/requests/"), false);
  assert.equal(core.shouldScanPath("/direct/requests"), false);
  assert.equal(core.shouldScanPath("/explore/"), false);
  assert.equal(core.shouldScanPath(undefined), false);
});

test("countUnreadRows counts rows with an image and the Unread marker", () => {
  const rows = [
    row({ markers: [node("MUSA SHER"), node("Unread")] }),
    row({ markers: [node("Read thread"), node("2h")] }),
    row({ markers: [node(" Unread ")] }),
  ];
  assert.equal(core.countUnreadRows(rows), 2);
});

test("countUnreadRows ignores rows without an image or with nested marker nodes", () => {
  const rows = [
    row({ hasImage: false, markers: [node("Unread")] }),
    row({ markers: [node("Unread", [node("nested")])] }),
    row({ markers: [node("Unread messages")] }),
    row({ markers: [] }),
  ];
  assert.equal(core.countUnreadRows(rows), 0);
});

test("countUnreadRows handles empty and missing input", () => {
  assert.equal(core.countUnreadRows([]), 0);
  assert.equal(core.countUnreadRows(null), 0);
  assert.equal(core.countUnreadRows([null, {}]), 0);
});
