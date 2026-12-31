// FIN-018: fixed costs beside the salary split.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";
import { fixedCostsHtml } from "../static/fixed-costs.js";

const { setLang } = await import(`../static/${readStatic("fixed-costs.js").match(/i18n\.js[^"]*/)[0]}`);
const deps = { fmt: v => `€${Number(v).toFixed(2)}`, esc: s => String(s).replace(/</g, "&lt;") };
const data = {
  items: [
    { id: 1, name: "Rent", amount: 600, period: "month", due_month: null, monthly: 600 },
    { id: 2, name: "<b>Insurer", amount: 240, period: "year", due_month: 3, monthly: 20 },
  ],
  suggestions: [{ name: "Phone", amount: 20, period: "month", due_month: null }],
  monthly_total: 620,
};

test("monthly and yearly costs are listed with the monthly total", () => {
  setLang("en");
  const html = fixedCostsHtml(data, 900, deps);
  for (const text of ["Rent", "€600.00", "€240.00", "€20.00", "€620.00", "€280.00"]) assert.ok(html.includes(text), text);
  assert.ok(!html.includes("<b>Insurer"));
  assert.match(html, /data-fixed-accept="0"/);
});

test("it says so when fixed costs are higher than the needs amount", () => {
  assert.ok(fixedCostsHtml(data, 500, deps).includes("€120.00"));
  assert.doesNotMatch(fixedCostsHtml({ items: [], suggestions: [], monthly_total: 0 }, null, deps), /undefined|null|NaN/);
});

test("both the salary and the recurring page show the same list", () => {
  assert.equal(readStatic("app.js").match(/fixedCostsHtml\(state\.fixedCosts/g).length, 1);
  assert.equal(readStatic("app.js").match(/\$\{fixedCostsPanel\(/g).length, 2);
});
