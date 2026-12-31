import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const app = await readFile(new URL("../static/app.js", import.meta.url), "utf8");
const modal = app.slice(app.indexOf("const openHoldingsCsvModal"), app.indexOf("const openExternally"));

// FIN-022
test("DEGIRO and BUX files are previewed before they are imported", () => {
  assert.match(app, /pick-conn-holdings"\)\.onclick = openHoldingsCsvModal/);
  assert.match(modal, /imports\/holdings/);
  assert.match(modal, /commit: true/);
  assert.match(modal, /id="m-hc-commit" disabled/);
  assert.match(modal, /hcsv\.replaces/);
  assert.match(modal, /hcsv\.no_live_price/);
});

test("a price that came from a file is labelled in the holdings list", () => {
  assert.match(app, /CSV_BROKERS\.includes\(p\.account_name\)[^\n]*hcsv\.price_tag/);
});

const mobile = await readFile(new URL("../static/mobile.js", import.meta.url), "utf8");
const css = await readFile(new URL("../static/cobalt.css", import.meta.url), "utf8");

test("an unknown cost is never shown as a 0% result", () => {
  const top = app.slice(app.indexOf("<h3>Top holdings"), app.indexOf("No holdings yet. Add positions under Holdings."));
  assert.match(top, /p\.avg_cost > 0 \?/);
  assert.match(mobile, /p\.avg_cost === 0 \? "–"/);
  assert.match(app, /noCost \? [^\n]*broker\.no_cost_total/);
});

test("the columns of the holdings table do not touch", () => {
  assert.match(css, /@media \(min-width: \d+px\) \{ \.mobile-hold-table \.r \{ padding-left: 12px; \}/);
});
