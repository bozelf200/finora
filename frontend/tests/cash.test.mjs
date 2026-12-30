// FIN-017: cash is optional; without it no cash settings, tab or amounts are shown.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";
import { salaryPlanHtml } from "../static/salary-plan.js";
import { cashHtml } from "../static/cash.js";

const { setLang } = await import(`../static/${readStatic("cash.js").match(/i18n\.js[^"]*/)[0]}`);
const deps = { fmt: v => `€${Number(v).toFixed(2)}`, esc: s => String(s).replace(/</g, "&lt;"), accounts: [], categories: [{ id: "dining", name: "Dining" }], today: "2026-12-30" };
const plan = { need: 3, want: 5, saving: 2, salary_payer: "", emergency_target: 0, has_cash: false, cash_share_pct: null };
const base = {
  plan, payers: [], emergency: { target: 0, saved: null, gap: null, progress_pct: 0, monthly_cost: null },
  salary: { amount: 3000, booked_at: "2026-12-24", merchant_name: "ACME", account_name: "ING", arrived: true },
  allocation: [{ bucket: "want", percent: 50, total: 1600, cash: 200, amount: 1400 }],
  cash: null,
};

test("without cash income only the checkbox is shown", () => {
  setLang("en");
  const html = salaryPlanHtml({ ...base, allocation: [{ bucket: "want", percent: 50, total: 1500, cash: 0, amount: 1500 }] }, deps);
  assert.match(html, /<input type="checkbox" name="has_cash" >/);
  assert.match(html, /id="cash-options" hidden/);
  assert.doesNotMatch(html, /of which cash|data-nav="cash"/);
});

test("with cash income the amounts and the cash / online share appear", () => {
  const html = salaryPlanHtml({ ...base, plan: { ...plan, has_cash: true }, cash: { received: 200, share_pct: 7.8, withdraw: 0, deposit: 72, from: "2026-11-26", to: "2026-12-24" } }, deps);
  assert.match(html, /name="has_cash" checked/);
  assert.doesNotMatch(html, /id="cash-options" hidden/);
  for (const text of ["€1600.00", "€200.00", "€1400.00", "7.8%", "92.2%", "€72.00"]) assert.ok(html.includes(text), text);
});

test("the cash page asks for a first count, then lists entries safely", () => {
  assert.match(cashHtml({ opened: false, balance: 0, month: {}, entries: [] }, deps), /id="f-cash-count"/);
  const html = cashHtml({
    opened: true, balance: 80, month: { income: 200, spent: 210, withdrawn: 100, deposited: 60 },
    entries: [{ id: 7, kind: "withdraw", amount: 100, booked_at: "2026-12-10", label: "<img>", matches: [{ id: 3, merchant_name: "Geldmaat", booked_at: "2026-12-10" }] }],
  }, deps);
  assert.ok(!html.includes("<img>"));
  assert.match(html, /data-cash-match="7" data-tx="3"/);
  assert.match(html, /id="f-cash-entry"/);
});

test("the cash tab only shows when cash income is switched on", () => {
  assert.match(readStatic("app.js"), /id !== "cash" \|\| state\.salaryPlan\?\.plan\?\.has_cash/);
});

test("the starting balance is named in the chosen language", () => {
  setLang("en");
  const html = cashHtml({ opened: true, balance: 5, month: { income: 0, spent: 0, withdrawn: 0, deposited: 0 }, entries: [
    { id: 1, kind: "opening", booked_at: "2026-12-30", label: "初始余额", amount: 5, category_id: "transfer", matches: [] },
  ] }, { ...deps, categories: [], today: "2026-12-30" });
  assert.ok(!html.includes("初始余额"));
  assert.doesNotMatch(html, /data-cash-del/);
});
