// FIN-005: linking a bank must be reachable in one click, and never greyed out once Enable Banking is set up.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";

const app = readStatic("app.js");
const { setLang, t } = await import("../static/i18n.js");

test("Accounts & connections is a main menu item", () => {
  const nav = app.slice(app.indexOf("const navItems = ["), app.indexOf("];", app.indexOf("const navItems = [")));
  assert.match(nav, /id: "accounts", match: \["accounts"\], label: t\("nav\.accounts"\)/);
  setLang("zh");
  assert.equal(t("nav.accounts"), "账户与连接");
});

test("on wide screens the page no longer lives under Settings", () => {
  assert.match(app, /p === "accounts" && window\.innerWidth > 640\) return null/);
});

test("the page leads with a Link bank button whatever the setup state", () => {
  const page = app.slice(app.indexOf("function renderAccounts"), app.indexOf("function renderCategorySettings"));
  assert.match(page, /id="btn-link-bank"/);
  assert.match(app, /btnLinkBank\.onclick = startBankLink/);
});

test("the bank option in Add connection stays enabled and opens the bank picker once configured", () => {
  const dialog = app.slice(app.indexOf('id="pick-conn-eb"'), app.indexOf('id="pick-conn-et"'));
  assert.doesNotMatch(dialog, /disabled/);
  assert.match(app, /getElementById\("pick-conn-eb"\)\.onclick = startBankLink/);
  assert.match(app, /const startBankLink = \(\) => \(state\.integrations\?\.enable_banking\?\.configured \? openEbLinkWizard : openEbModal\)\(\)/);
});
