// FIN-008: salary split and emergency fund page.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";
import { salaryPlanHtml } from "../static/salary-plan.js";

// Same versioned URL as the page uses, so this is the same module instance.
const { setLang } = await import(`../static/${readStatic("salary-plan.js").match(/i18n\.js[^"]*/)[0]}`);
const deps = { fmt: v => `€${Number(v).toFixed(2)}`, esc: s => String(s).replace(/</g, "&lt;"), accounts: [{ id: "a", name: "ING", is_active: true }, { id: "b", name: "<b>x", is_active: true }] };
const data = {
  plan: { need: 3, want: 5, saving: 2, need_account_id: "a", want_account_id: "b", saving_account_id: null, salary_payer: "", emergency_target: 6000, emergency_account_id: "b" },
  salary: { amount: 3000, booked_at: "2026-12-28", merchant_name: "ACME", account_id: "a", account_name: "ING", arrived: true },
  allocation: [
    { bucket: "need", percent: 30, amount: 900, account_id: "a", account_name: "ING", stays: true },
    { bucket: "want", percent: 50, amount: 1500, account_id: "b", account_name: "<b>x", stays: false },
    { bucket: "saving", percent: 20, amount: 600, account_id: null, account_name: null, stays: false },
  ],
  payers: ["ACME"],
  emergency: { target: 6000, saved: 2500, gap: 3500, progress_pct: 41.7, monthly_cost: 1000 },
};

test("the page shows each amount, where it goes and the fund status", () => {
  setLang("en");
  const html = salaryPlanHtml(data, deps);
  for (const text of ["€900.00", "€1500.00", "€600.00", "€3500.00", "€3000.00", "€6000.00"]) assert.ok(html.includes(text), text);
  assert.ok(!html.includes("<b>x"), "account names are escaped");
});

test("the page follows a language switch", () => {
  setLang("zh");
  assert.match(salaryPlanHtml(data, deps), /紧急备用金/);
  setLang("nl");
  assert.match(salaryPlanHtml(data, deps), /Noodfonds/);
  setLang("en");
});

test("an empty ledger still renders with settings", () => {
  const html = salaryPlanHtml({ ...data, salary: null, allocation: [], payers: [], emergency: { target: 0, saved: null, gap: null, progress_pct: 0, monthly_cost: null } }, deps);
  assert.match(html, /id="f-salary-plan"/);
  assert.doesNotMatch(html, /undefined|null|NaN/);
});

test("the page is reachable from the Plan menu and saves through the API", () => {
  const app = readStatic("app.js");
  assert.match(app, /\["salary", "Salary split"\]/);
  assert.match(app, /api\("\/api\/salary-plan", \{\s*method: "PUT"/);
});

test("local modules are imported with one shared version, so the language is shared", async () => {
  const { readdirSync } = await import("node:fs");
  const versions = new Set();
  for (const f of readdirSync(new URL("../static/", import.meta.url)).filter(n => n.endsWith(".js") || n === "index.html")) {
    for (const m of readStatic(f).matchAll(/["'](?:\.\/|\/static\/|\/)?[\w-]+\.(?:js|css)(\?v=[\d.]+)?["']/g)) versions.add(m[1] || `${f}: ${m[0]}`);
  }
  assert.equal(versions.size, 1, [...versions].join(", "));
});
