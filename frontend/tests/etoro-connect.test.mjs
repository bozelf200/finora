// FIN-006: connecting eToro shows what was imported, and asks about daily updates.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";

const app = readStatic("app.js");
const modal = app.slice(app.indexOf("const showBrokerResult"), app.indexOf("const startBankLink"));

test("the connect form offers daily updates and sends the choice", () => {
  assert.match(modal, /name="auto_sync"/);
  assert.match(modal, /auto_sync: e\.target\.auto_sync\.checked/);
});

test("the result lists imported holdings and links to them", () => {
  assert.match(modal, /res\.sync\.position_count/);
  assert.match(modal, /id="m-et-view"/);
});

test("a failed import keeps the connection and offers a retry", () => {
  assert.match(modal, /res\.sync_error/);
  assert.match(modal, /id="m-et-retry"/);
});

// FIN-019
test("every broker can be added, synced and edited", () => {
  for (const p of ["etoro", "trading212", "okx", "bitvavo"]) assert.match(app, new RegExp(`\\n  ${p}: \\{ name: `));
  assert.match(app, /data-broker-sync="\$\{/);
  assert.match(app, /data-broker-edit="\$\{/);
  assert.match(app, /data-broker-add="\$\{/);
  assert.match(modal, /\/api\/credentials\/\$\{provider\}/);
});

// FIN-020
test("OKX asks for its passphrase and has no demo choice", () => {
  assert.match(app, /\n  okx: \{[^\n]*passphrase: true[^\n]*noDemo: true/);
  assert.match(modal, /broker\.passphrase \? [^\n]*name="passphrase" type="password"/);
  assert.match(modal, /passphrase: e\.target\.passphrase\?\.value \|\| null/);
  assert.match(modal, /broker\.noDemo \? "" : /);
});

test("holdings without a known cost show no profit or loss", () => {
  assert.match(app, /p\.avg_cost > 0 \? [^\n]*unrealized_pnl_base/);
});
