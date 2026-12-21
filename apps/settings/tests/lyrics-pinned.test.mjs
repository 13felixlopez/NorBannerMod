import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
test("exposes and saves the pinned lyrics option in the music panel", () => {
  const app = read("../src/App.tsx");
  assert.match(app, /checked=\{config\.dashboard\.lyricsPinned \?\? true\}/);
  assert.match(app, /change\(\{ dashboard: \{ lyricsPinned \} \}\)/);
  const es = JSON.parse(read("../src/i18n/es.json"));
  assert.equal(es.lyricsPinned, "Fijar isla de letras");
});
