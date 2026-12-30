// FIN-007: both connection windows lead straight to the page where the API keys are created.
import test from "node:test";
import assert from "node:assert/strict";
import { readStatic } from "./helpers.mjs";

const app = readStatic("app.js");
const { setLang, t } = await import("../static/i18n.js");

for (const [name, arg] of [["openEbModal", '"enablebanking"'], ["openBrokerModal", "provider"]]) {
  test(`${name} shows the key page helper`, () => {
    const from = app.indexOf(`const ${name} = `);
    const modal = app.slice(from, app.indexOf("\n  };\n", from));
    assert.match(modal, new RegExp(`keyPageHtml\\(${arg}\\)`));
    assert.match(modal, new RegExp(`bindKeyPage\\(${arg}\\)`));
  });
}

test("each provider has numbered steps in every language", () => {
  for (const lang of ["en", "zh", "nl"]) {
    setLang(lang);
    for (const p of ["enablebanking", "etoro", "trading212", "okx", "bitvavo"]) {
      const key = `keypage.${p}.steps`;
      assert.notEqual(t(key), key);
      assert.ok(t(key).split("|").length >= 3, `${lang} ${p}`);
    }
  }
});

// The eToro phone app has no key settings, so its window must not suggest scanning a code.
test("eToro says web only and links there; no QR code", () => {
  const html = app.slice(app.indexOf("const keyPageHtml"), app.indexOf("const bindKeyPage"));
  assert.match(html, /const webOnly = provider === "etoro"/);
  assert.match(html, /isBroker \? "" : `<figure>/);
  assert.match(html, /webOnly \? [^\n]*t\("keypage\.etoro\.web_only"\)/);
  assert.match(html, /isBroker \? [^\n]*id="key-page-link"/);
  for (const [lang, words] of [["en", /web/i], ["zh", /网页版/], ["nl", /website/i]]) {
    setLang(lang);
    assert.match(t("keypage.etoro.web_only"), words, lang);
  }
});

// FIN-019: Trading 212 makes keys on the web and on the phone, so the eToro warning must not appear there.
test("Trading 212 steps ask for reading rights only", () => {
  for (const lang of ["en", "zh", "nl"]) {
    setLang(lang);
    assert.match(t("keypage.trading212.steps"), /API \(Beta\).*Portfolio/, lang);
    assert.match(t("keypage.trading212.steps"), /Invest/, lang);
  }
});
