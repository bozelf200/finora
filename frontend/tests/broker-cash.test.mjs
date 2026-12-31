// FIN-025: money at a broker is imported and shown apart from money at the bank.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";

const app = readStatic("app.js");
const mobile = readStatic("mobile.js");
const { setLang, t } = await import("../static/i18n.js");
const between = (a, b) => app.slice(app.indexOf(a), app.indexOf(b));

test("the wealth page splits bank cash and broker cash, each with a subtotal", () => {
  const page = between("function renderWealthAccounts", "function renderReceivables");
  assert.match(page, /filter\(c => !c\.is_broker\)/);
  assert.match(page, /filter\(c => c\.is_broker\)/);
  assert.match(page, /wealth\.cash_bank[^\n]*w\.cash_total - w\.broker_cash_total/);
  assert.match(page, /wealth\.cash_broker[^\n]*w\.broker_cash_total/);
});

test("connecting, syncing and importing a file all tell what happened to the cash", () => {
  assert.match(between("const showBrokerResult", "const openBrokerModal"), /cashLine\(res\.sync, provider\)/);
  assert.match(between("const openHoldingsCsvModal", "const openExternally"), /cashLine\(r\)/);
  assert.match(app, /broker\.synced"[^\n]*cashLine\(res, provider\)/);
});

test("the phone shows which part of the cash is at brokers", () => {
  assert.match(mobile, /broker_cash_total[\s\S]*mob\.cash_at_brokers/);
});

test("no text still claims that cash is left out", () => {
  for (const [lang, claim] of [["en", /cash is not included/i], ["zh", /不包含现金/], ["nl", /niet inbegrepen/i]]) {
    setLang(lang);
    for (const key of ["hcsv.no_live_price", "hcsv.no_cost"]) assert.doesNotMatch(t(key), claim, `${lang} ${key}`);
  }
  setLang("en");
});
