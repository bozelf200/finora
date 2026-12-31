// Finds hard-coded English UI copy in the static JS so the language test can prove every phrase is translated.
// Interpolations become {0}, {1}… — the same notation UI_PHRASES uses.

// Splits JS source into string literals: { quote, parts: [text…], exprs: [source…] }.
export function stringLiterals(src) {
  const out = [];
  let i = 0, prev = "";
  const readString = q => {
    let s = "";
    for (i++; src[i] !== q; i++) { if (src[i] === "\\") s += src[i++]; s += src[i]; }
    i++;
    return s;
  };
  const readTemplate = () => {
    const parts = [""], exprs = [];
    for (i++; src[i] !== "`";) {
      if (src[i] === "\\") { parts[parts.length - 1] += src[i] + src[i + 1]; i += 2; }
      else if (src[i] === "$" && src[i + 1] === "{") {
        i += 2;
        const from = i;
        scan("}");
        exprs.push(src.slice(from, i));
        i++;
        parts.push("");
      } else parts[parts.length - 1] += src[i++];
    }
    i++;
    return { quote: "`", parts, exprs };
  };
  function scan(end) {
    let depth = 0;
    prev = "";
    while (i < src.length) {
      const c = src[i];
      if (c === end && depth === 0) return;
      if (src.startsWith("//", i)) { while (i < src.length && src[i] !== "\n") i++; continue; }
      if (src.startsWith("/*", i)) { i = src.indexOf("*/", i) + 2; continue; }
      if (c === '"' || c === "'") {
        const at = i, before = src.slice(Math.max(0, at - 60), at);
        const text = readString(c);
        out.push({ quote: c, parts: [text], exprs: [], before, after: src.slice(i, i + 20) });
        prev = '"'; continue;
      }
      if (c === "`") {
        const at = i, before = src.slice(Math.max(0, at - 60), at), slot = out.length;
        out.push(null);
        out[slot] = { ...readTemplate(), before, after: src.slice(i, i + 20) };
        prev = '"'; continue;
      }
      if (c === "/" && (/[(,=:[!&|?{};>]/.test(prev) || prev === "")) { // regex literal
        for (i++; src[i] !== "/"; i++) {
          if (src[i] === "\\") i++;
          else if (src[i] === "[") for (i++; src[i] !== "]"; i++) if (src[i] === "\\") i++;
        }
        i++; prev = '"'; continue;
      }
      if (c === "{") depth++;
      if (c === "}") depth--;
      if (!/\s/.test(c)) prev = c;
      i++;
    }
  }
  scan(null);
  return out;
}

const decode = s => s.replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&nbsp;/g, " ").replace(/\\n/g, " ").replace(/\\(.)/g, "$1");
const renumber = s => { let n = 0; return s.replace(/\{\d+\}/g, () => `{${n++}}`); };
const tidy = s => renumber(decode(s).trim().replace(/\s+/g, " "));
const wordy = s => /[A-Za-z]{2,}/.test(s.replace(/\{\d+\}/g, ""));

export function uiPhrases(src) {
  const found = new Set();
  const add = s => { const p = tidy(s); if (wordy(p)) found.add(p); };
  for (const lit of stringLiterals(src)) {
    if (/data-no-i18n/.test(lit.before) || /\bt\($/.test(lit.before)) continue;
    const joined = lit.parts.reduce((a, p, k) => a + (k ? `{${k - 1}}` : "") + p, "");
    if (/<[a-z!/][^]*>|^\s*[^<]*>/i.test(joined) && /<|>/.test(joined)) {
      for (const m of joined.matchAll(/(?:placeholder|title|aria-label)="([^"]*)"/g)) add(m[1]);
      let skip = null; // element whose subtree is never translated
      let depth = 0;
      for (const m of joined.matchAll(/<(\/?)([a-z0-9]+)((?:[^>"]|"[^"]*")*)>|([^<>]+)/gi)) {
        if (m[4] !== undefined) { if (!skip) add(m[4]); continue; }
        const [, close, tag, attrs] = m;
        if (/^(input|br|hr|img|line|path|circle|rect|stop|meta)$/i.test(tag) || attrs.endsWith("/")) continue;
        if (skip) {
          if (tag === skip) depth += close ? -1 : 1;
          if (!depth) skip = null;
        } else if (!close && (/data-no-i18n/.test(attrs) || /^(code|pre|script|style)$/i.test(tag))) { skip = tag; depth = 1; }
      }
    } else if (/toast\($/.test(lit.before) || /^(e\.g\.|\d) .*[a-z]{3}/.test(joined) || /^[^a-z]*[A-Z✓+←↔●−][^]*[a-z]/.test(joined) && !/^(GET|POST|PUT|DELETE|Bearer|Content-|X-|Mac|M\d)/.test(joined)) {
      add(joined);
    }
  }
  return found;
}
