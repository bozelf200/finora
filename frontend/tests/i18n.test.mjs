// FIN-004: once a language is chosen, no other language may appear in the interface.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";
import { uiPhrases } from "./ui-text.mjs";

const { setLang, translatePhrase, translateError, dictKeys, countryName, tr } = await import("../static/i18n.js");

// Names, sample values and code that read the same in every language.
const SAME_EVERYWHERE = new Set([
  "Argon2id · AES-256-GCM", "AES-256-GCM", "SQLCipher AES-256", "FINANCE_API_TOKEN", "Enable Banking", "MCP", "Finora", "Escape", "Enter",
  "http://192.168.1.50:17420", "https://192.168.1.20:17421", "finora-rk-XXXX-...", "finora-sec:...", "finora-pub:<64 hex chars>",
  "-----BEGIN PRIVATE KEY-----", "VWCE.DE", "Vanguard All-World", "AAPL", "EUR", "USD", "GBP", "CHF",
  "2026-12-28,Albert Heijn,Groceries weekly shop,-42.50,EUR,demo-001",
  "2026-12-27,Employer BV,Monthly salary,3200.00,EUR,demo-002",
  "2026-12-26,NS Groep,Train ticket Utrecht-Amsterdam,-12.80,EUR,",
  "Enable Banking · {0} ({1}/{2})", "Open Banking PSD2", "eToro", "Trading 212", "OKX", "Bitvavo", "SHA-256: {0}…", "BarcodeDetector", "Android",
  "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx", "127.0.0.1:17422/mcp", "finora-bak-... / passphrase", ".fosbak / .json", "TLS SHA-256 Pin", "https://...?code=...", "Mobile Restore",
  // Dutch halves of inline zh/nl/en choices
  "Gekozen periode", "Gebruikersnaam", "Geavanceerd: Versleutelingsmodus", "Toepassen", "Vernieuwen", "Annuleren", "Sluiten", "Automatische regels",
]);

for (const file of ["app.js", "mobile.js"]) {
  for (const lang of ["zh", "nl"]) {
    test(`${file}: every hard-coded phrase has a ${lang} translation`, () => {
      setLang(lang);
      const missing = [...uiPhrases(readStatic(file))].filter(p => !SAME_EVERYWHERE.has(p) && translatePhrase(p) === null);
      assert.deepEqual(missing, []);
    });
  }
}

test("all languages define the same keys", () => {
  const en = dictKeys("en");
  for (const lang of ["zh", "nl"]) assert.deepEqual(en.filter(k => !dictKeys(lang).includes(k)), [], lang);
});

test("live values are carried into the translation", () => {
  setLang("zh");
  assert.equal(translatePhrase("Cap €300.00"), "上限 €300.00");
  assert.equal(translatePhrase("Implemented (18)"), "已实现（18）");
  assert.equal(translatePhrase("KEK mode: password"), "解锁模式：密码");
  assert.equal(translatePhrase("Categorize 1 uncategorized transaction"), "给 1 笔未分类交易分类");
  assert.equal(translatePhrase("Categorize 3 uncategorized transactions"), "给 3 笔未分类交易分类");
});

test("user data that resembles a short phrase is left alone", () => {
  setLang("zh");
  for (const name of ["Trip Advisor", "Left Bank Cafe", "Open Kitchen", "Fixed Gear Shop"]) assert.equal(translatePhrase(name), null, name);
  assert.equal(translatePhrase("Remove VWCE.DE", true), "移除 VWCE.DE");
});

test("English is the source language and stays untouched", () => {
  setLang("en");
  assert.equal(translatePhrase("Settings"), null);
  assert.equal(tr("Settings"), "Settings");
});

test("backend errors follow the chosen language", () => {
  setLang("zh");
  assert.equal(translateError("Incorrect password"), "密码不正确");
  assert.equal(translateError("eToro API error 401: Unauthorized"), "eToro 返回错误 401：Unauthorized");
  assert.equal(translateError("some new failure"), "操作失败。技术详情：some new failure");
  setLang("en");
  assert.equal(translateError("some new failure"), "some new failure");
});

test("bank countries show one language only", () => {
  assert.doesNotMatch(readStatic("app.js"), /Netherlands \/ 荷兰/);
  setLang("zh"); assert.equal(countryName("NL"), "荷兰");
  setLang("nl"); assert.equal(countryName("NL"), "Nederland");
  setLang("en"); assert.equal(countryName("NL"), "Netherlands");
});

test("the language switcher is reachable from every page", () => {
  const app = readStatic("app.js");
  const chrome = app.slice(app.indexOf("function renderChrome"), app.indexOf("/* ================= Views"));
  assert.match(chrome, /data-lang-switch/);
});
