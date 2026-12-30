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
test("both brokers can be added, synced and edited", () => {
  for (const p of ["etoro", "trading212"]) assert.match(app, new RegExp(`\\n  ${p}: \\{ name: `));
  assert.match(app, /data-broker-sync="\$\{/);
  assert.match(app, /data-broker-edit="\$\{/);
  assert.match(app, /data-broker-add="\$\{/);
  assert.match(modal, /\/api\/credentials\/\$\{provider\}/);
});
