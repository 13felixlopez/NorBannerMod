import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { transformWithEsbuild } from "vite";

const source = fileURLToPath(new URL("../src/", import.meta.url));
async function load(file) {
  const filename = path.join(source, file);
  const { code } = await transformWithEsbuild(readFileSync(filename, "utf8"), filename, {
    format: "cjs", jsx: "automatic",
  });
  const module = { exports: {} };
  new Function("require", "module", "exports", code)(createRequire(filename), module, module.exports);
  return module.exports;
}

test("exposes and saves launcher defaultView and customCategories in Settings", () => {
  const app = readFileSync(path.join(source, "App.tsx"), "utf8");
  assert.match(app, /value=\{config\.launcher\.defaultView \?\? "mostUsed"\}/);
  assert.match(app, /change\(\{ launcher: \{ defaultView: defaultView as LauncherView \} \}\)/);
  assert.match(app, /categories=\{config\.launcher\.customCategories \?\? \{\}\}/);
  assert.match(app, /change\(\{ launcher: \{ customCategories \} \}\)/);
  assert.match(app, /checked=\{config\.launcher\.persistClipboard \?\? false\}/);
  assert.match(app, /change\(\{ launcher: \{ persistClipboard \} \}\)/);
  assert.match(app, /<Card id="spaces"/);
});

test("LauncherCategories parses tokens, skips empty entries, and renders sorted categories", async () => {
  const { LauncherCategories, parseCategoryTokens } = await load("LauncherCategories.tsx");
  assert.deepEqual(parseCategoryTokens(" code, , slack , chrome "), ["code", "slack", "chrome"]);

  const t = JSON.parse(readFileSync(path.join(source, "i18n", "en.json"), "utf8"));
  const html = renderToStaticMarkup(React.createElement(LauncherCategories, {
    t,
    categories: { Work: ["code", "wt"], Removed: [], Media: ["spotify"] },
    onChange: () => {},
  }));
  assert.match(html, /Media/);
  assert.match(html, /Work/);
  assert.match(html, /code, wt/);
  assert.doesNotMatch(html, /Removed/);
  assert.ok(html.indexOf("Media") < html.indexOf("Work"));
});
