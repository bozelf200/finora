// Minimal browser globals so the static modules can be imported by `node --test`.
import { readFileSync } from "node:fs";

const store = new Map();
globalThis.localStorage = {
  getItem: k => (store.has(k) ? store.get(k) : null),
  setItem: (k, v) => store.set(k, String(v)),
  removeItem: k => store.delete(k),
};
globalThis.document = {
  documentElement: { lang: "en" },
  body: null,
  getElementById: () => null,
  querySelector: () => null,
  querySelectorAll: () => [],
};

export const readStatic = name => readFileSync(new URL(`../static/${name}`, import.meta.url), "utf8");
