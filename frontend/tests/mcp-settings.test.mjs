// FIN-003: MCP permission page — staged toggles, localized names, no page jump.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";

const { stageTool, isToolOn, changedTools, enabledToolsForSave, centerTab } = await import("../static/mcp-settings.js");
const { setLang, t } = await import("../static/i18n.js");

const tools = [
  { name: "get_usage_guide", always_on: true, active: true },
  { name: "list_transactions", always_on: false, active: false },
  { name: "categorize_transaction", always_on: false, active: true },
];

test("toggles are staged until saved", () => {
  const draft = stageTool({}, tools, "list_transactions", true);
  assert.equal(isToolOn(draft, tools[1]), true);
  assert.equal(tools[1].active, false);
  assert.deepEqual(changedTools(draft, tools), ["list_transactions"]);
  assert.deepEqual(enabledToolsForSave(draft, tools), ["list_transactions", "categorize_transaction"]);
});

test("toggling back to the saved value leaves nothing to save", () => {
  let draft = stageTool({}, tools, "categorize_transaction", false);
  assert.deepEqual(changedTools(draft, tools), ["categorize_transaction"]);
  draft = stageTool(draft, tools, "categorize_transaction", true);
  assert.deepEqual(changedTools(draft, tools), []);
});

test("always-on tools can never be staged", () => {
  assert.deepEqual(stageTool({}, tools, "get_usage_guide", false), {});
});

test("every backend tool has a name and description in every language", () => {
  const src = readStatic("../../backend-rust/src/mcp.rs");
  const names = [...src.matchAll(/name: "([a-z_]+)"\.into\(\)/g)].map(m => m[1]);
  assert.equal(names.length, 17);
  for (const lang of ["en", "zh", "nl"]) {
    setLang(lang);
    for (const n of names) {
      for (const key of [`mcp.tool.${n}`, `mcp.tool.${n}.desc`]) assert.notEqual(t(key), key, `${lang} ${key}`);
      if (lang === "zh") assert.match(t(`mcp.tool.${n}`), /[\u4e00-\u9fff]/);
    }
  }
});

test("centering the active tab scrolls only the strip, never the page", () => {
  const tab = { offsetLeft: 500, offsetWidth: 100, scrollIntoView() { throw new Error("page scrolled"); } };
  const strip = { offsetLeft: 0, clientWidth: 300, scrollLeft: 0, querySelector: () => tab };
  centerTab(strip);
  assert.equal(strip.scrollLeft, 400);
  assert.doesNotMatch(readStatic("app.js"), /activeTab\.scrollIntoView/);
});

test("toggling a tool does not hit the API or redraw; Save does", () => {
  const app = readStatic("app.js");
  const handler = app.slice(app.indexOf('querySelectorAll("[data-mcp-tool-toggle]")'), app.indexOf('getElementById("btn-mcp-save-tools")'));
  assert.ok(handler.length > 50, "handler and save button exist");
  assert.doesNotMatch(handler, /\bapi\(|\brender\(\)/);
});
