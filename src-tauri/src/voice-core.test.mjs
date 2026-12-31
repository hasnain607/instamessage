import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const code = readFileSync(new URL("./voice-core.js", import.meta.url), "utf8");
const ctx = vm.createContext({
  btoa,
  atob,
  Uint8Array,
  DataView,
  Float32Array,
  Math,
  ArrayBuffer,
});
vm.runInContext(code, ctx);
const core = ctx.__imVoiceCore;

test("detectLanguage recognizes English, Urdu, Hindi", () => {
  assert.equal(core.detectLanguage("Hello there"), "en");
  assert.equal(core.detectLanguage("السلام علیکم"), "ur");
  assert.equal(core.detectLanguage("नमस्ते"), "hi");
  assert.equal(core.detectLanguage("hello سلام"), "ur");
  assert.equal(core.detectLanguage(""), "en");
});

test("float32ToPcmBase64 encodes clamped little-endian int16", () => {
  const b64 = core.float32ToPcmBase64([0, 0.5, -0.5, 1, -1, 2, -2]);
  const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  const got = [];
  for (let i = 0; i < bytes.length; i += 2) got.push(view.getInt16(i, true));
  assert.deepEqual(got, [0, 16384, -16384, 32767, -32768, 32767, -32768]);
});

test("float32ToPcmBase64 handles large buffers without spread overflow", () => {
  const samples = new Float32Array(40000);
  const b64 = core.float32ToPcmBase64(samples);
  assert.equal(atob(b64).length, 80000);
});
