/* Finora Mobile v3 — Chart-First Bookkeeping Client
 * Offline-first SQLite via `finora-core` + live desktop APIs over pinned TLS 1.3 (`mobile_http_request`).
 * Tabs: Overview (compact SuiShouJi hero + expandable cumulative curve + interactive category donut drilldown),
 * Charts (1M/3M/6M/1Y interactive daily pace, cashflow, category & merchant sheets),
 * Center raised [+] Quick-Add FAB,
 * Wealth (flattened net worth stacked area + investment trends + accounts + collapsible loans),
 * Me (Live Connections sync + Pairing QR/Wi-Fi + Tools/Ledger/Budgets/Recurring + Settings).
 */
import { LANG_OPTIONS, getLang, setLang, getBrandName, getDateLocale, t } from "./i18n.js?v=2.26.69";

const CACHE_KEYS = ["dashboard", "analytics", "wealth", "investments", "receivables", "integrations", "settings", "txmeta"];

const mState = {
  tab: "overview",
  prevTab: "overview",
  chartRange: "6m",
  invRange: "3m",
  invFilter: "all",
  curveExpanded: false,
  selectedOverviewCat: "",
  selectedDailyIdx: -1,
  selectedTrendIdx: -1,
  appLocked: false,
  pendingLockToggle: false,
  summary: { device_id: "", pending_uploads: 0, pending_conflicts: 0, total_transactions: 0, last_sync_at: "", paired_url: "", paired_host: "", paired_cert_fp: "", paired_username: "", paired_vault_fp: "" },
  dashboard: { month: "", income: 0, spending: 0, net_cashflow: 0, tx_count: 0, categories: [] },
  txs: [],
  accounts: [],
  categories: [],
  conflicts: [],
  cache: {},
  discovered: [],
  scanDiag: "",
  scanning: false,
  syncing: false,
  syncingConn: false,
  search: "",
  filter: "all",
  month: "",
  sheetOpen: false,
};

function invoke(cmd, args = {}) {
  const fn = window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke;
  if (!fn) return Promise.reject(new Error("Tauri mobile bridge unavailable"));
  return fn(cmd, args);
}

function esc(v) {
  return String(v ?? "").replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}
function localIsoToday() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
function yesterdayIso() {
  const d = new Date(Date.now() - 86400_000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
function shiftMonth(ym, delta) {
  const [y, m] = String(ym || localIsoToday().slice(0, 7)).split("-").map(Number);
  const d = new Date(y, (m || 1) - 1 + delta, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}
function getThemePref() { return localStorage.getItem("finora_theme") || "system"; }
function resolveTheme(pref = getThemePref()) {
  if (pref === "dark") return "dark";
  if (pref === "light") return "light";
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}
function applyMobileTheme(pref) {
  localStorage.setItem("finora_theme", pref);
  const eff = resolveTheme(pref);
  document.documentElement.setAttribute("data-theme", eff);
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute("content", eff === "dark" ? "#070c16" : "#f4f6fa");
}
function isHiddenAmounts() { return localStorage.getItem("finora_hide_amounts") === "1"; }
function setHiddenAmounts(v) {
  localStorage.setItem("finora_hide_amounts", v ? "1" : "0");
  if (v) document.documentElement.setAttribute("data-privacy", "hidden");
  else document.documentElement.removeAttribute("data-privacy");
}
function curSym(cur = "EUR") {
  const c = String(cur || "EUR").toUpperCase();
  return c === "USD" ? "$" : (c === "GBP" ? "£" : (c === "CNY" ? "¥" : "€"));
}
function fmtMoney(val, showSign = false, cur = "EUR") {
  if (isHiddenAmounts()) return `${curSym(cur)}••••`;
  const n = Number(val || 0);
  const abs = Math.abs(n).toLocaleString(getDateLocale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  if (n < -0.004) return `−${curSym(cur)}${abs}`;
  if (showSign && n > 0.004) return `+${curSym(cur)}${abs}`;
  return `${curSym(cur)}${abs}`;
}
function fmtMoneyCompact(val, cur = "EUR") {
  if (isHiddenAmounts()) return `${curSym(cur)}••••`;
  const n = Number(val || 0);
  const abs = Math.round(Math.abs(n)).toLocaleString(getDateLocale());
  return n < -0.5 ? `−${curSym(cur)}${abs}` : `${curSym(cur)}${abs}`;
}
function fmtShortNum(val, cur = "EUR") {
  if (isHiddenAmounts()) return "••";
  const n = Number(val || 0);
  const abs = Math.abs(n);
  const sign = n < -0.5 ? "−" : "";
  if (abs >= 1000) return `${sign}${curSym(cur)}${(abs / 1000).toFixed(abs >= 10000 ? 0 : 1)}k`;
  return `${sign}${curSym(cur)}${Math.round(abs)}`;
}
function fmtQty(q) {
  const n = Number(q || 0);
  return Number.isFinite(n) ? n.toFixed(2).replace(/\.?0+$/, "") : "0";
}
function shortTime(iso) {
  if (!iso) return t("mob.never");
  const d = new Date(iso);
  if (!Number.isFinite(d.getTime())) return String(iso).slice(0, 16).replace("T", " ");
  const pad = n => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}
function compactSyncTime(iso) {
  if (!iso) return t("mob.never");
  const d = new Date(iso);
  if (!Number.isFinite(d.getTime())) return String(iso).slice(5, 16).replace("T", " ");
  const pad = n => String(n).padStart(2, "0");
  const localDate = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  return localDate === localIsoToday() ? hm : `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${hm}`;
}
function formatDateHeader(iso) {
  const d = String(iso || "").slice(0, 10);
  if (d === localIsoToday()) return t("mob.today");
  if (d === yesterdayIso()) return t("mob.yesterday");
  return d;
}

let mToastTimer;
function mToast(msg) {
  const el = document.getElementById("toast");
  if (!el) return;
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(mToastTimer);
  mToastTimer = setTimeout(() => el.classList.remove("show"), 2600);
}
function catInfo(id) {
  return mState.categories.find(c => c.id === id) || { id: id || "other", name: id || "Uncategorized", color: "#64748b", monthly_budget: 0 };
}
function acctInfo(id) {
  return mState.accounts.find(a => a.id === id) || { id, name: id || "—", currency: "EUR", provider: "manual" };
}

const ICONS = {
  home: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V20a1.5 1.5 0 0 1-1.5 1.5h-5V15h-5v6.5h-5A1.5 1.5 0 0 1 3 20z"/></svg>`,
  homeAct: `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12.64 2.22a1 1 0 0 0-1.28 0l-9 7.5A1 1 0 0 0 2 10.5V20a2.5 2.5 0 0 0 2.5 2.5h4.75a1 1 0 0 0 1-1V16h3.5v5.5a1 1 0 0 0 1 1h4.75A2.5 2.5 0 0 0 22 20v-9.5a1 1 0 0 0-.36-.78z"/></svg>`,
  list: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>`,
  listAct: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>`,
  plan: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v9h9"/><path d="M20.49 15A9 9 0 1 1 9 3.51"/></svg>`,
  planAct: `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M13 2.05v8.95h8.95A10 10 0 0 0 13 2.05zM11 3.05A9.5 9.5 0 1 0 20.95 13H11V3.05z"/></svg>`,
  wealth: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 17l6-6 4 4 8-8"/><path d="M16 7h5v5"/></svg>`,
  wealthAct: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 17l6-6 4 4 8-8"/><path d="M16 7h5v5"/></svg>`,
  more: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`,
  charts: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M4 19V5M4 19h16M8 15v-4M12 15V8M16 15v-6"/></svg>`,
  chartsAct: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"><path d="M4 19V5M4 19h16M8 15v-4M12 15V8M16 15v-6"/></svg>`,
  me: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="12" cy="8" r="3.6"/><path d="M4.8 19.5c1.7-3.3 4.1-4.6 7.2-4.6s5.5 1.3 7.2 4.6"/></svg>`,
  meAct: `<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="12" cy="8" r="4"/><path d="M4.2 19.8c1.5-3.8 4.2-5.4 7.8-5.4s6.3 1.6 7.8 5.4a1 1 0 0 1-.93 1.2H5.13a1 1 0 0 1-.93-1.2z"/></svg>`,
  chevDown: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6l4 4 4-4"/></svg>`,
  sync: `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7v5h-5M4 17v-5h5"/><path d="M18.4 12A7 7 0 0 0 6.3 7.6L4 10M5.6 12a7 7 0 0 0 12.1 4.4L20 14"/></svg>`,
  eye: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M2.2 10c1.3-2.6 4.2-5 7.8-5s6.5 2.4 7.8 5c-1.3 2.6-4.2 5-7.8 5s-6.5-2.4-7.8-5z"/><circle cx="10" cy="10" r="2.3"/></svg>`,
  eyeOff: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 3l14 14M8.5 8.5a2.3 2.3 0 0 0 3.2 3.2M6.2 6.4C4.4 7.6 3 9.3 2.2 10c1.3 2.6 4.2 5 7.8 5 1.3 0 2.5-.3 3.6-.9M10 5c3.6 0 6.5 2.4 7.8 5-.4.9-1 1.7-1.9 2.5"/></svg>`,
  sun: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10" cy="10" r="3.6"/><path d="M10 2.2v1.8M10 16v1.8M2.2 10H4M16 10h1.8M4.5 4.5l1.3 1.3M14.2 14.2l1.3 1.3M15.5 4.5l-1.3 1.3M5.8 14.2l-1.3 1.3"/></svg>`,
  moon: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M16 12A6.5 6.5 0 0 1 8 4a6.8 6.8 0 1 0 8 8z"/></svg>`,
  search: `<svg viewBox="0 0 20 20" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="9" cy="9" r="5.8"/><path d="M13.5 13.5 17 17"/></svg>`,
  plus: `<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>`,
  chev: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3.5L10.5 8 6 12.5"/></svg>`,
  chevL: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3.5L5.5 8 10 12.5"/></svg>`,
  qr: `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><path d="M14 14h3v3h-3zM20 14v3M14 20h6M18 18h2"/></svg>`,
};

async function loadCache() {
  const entries = await Promise.all(CACHE_KEYS.map(async k => {
    const raw = await invoke("mobile_get_config", { key: `cache_${k}` }).catch(() => "");
    if (!raw) return [k, null];
    try { return [k, JSON.parse(raw)]; } catch { return [k, null]; }
  }));
  for (const [k, v] of entries) mState.cache[k] = v;
}
async function saveCache(key, obj) {
  mState.cache[key] = obj;
  await invoke("mobile_set_config", { key: `cache_${key}`, value: JSON.stringify(obj) }).catch(() => {});
}

async function refreshMobileData() {
  const [summary, dashboard, txs, accounts, categories, conflicts] = await Promise.all([
    invoke("mobile_sync_summary"),
    invoke("mobile_dashboard", { month: mState.month }),
    invoke("mobile_list_txs"),
    invoke("mobile_list_accounts"),
    invoke("mobile_list_categories"),
    invoke("mobile_list_conflicts", { includeResolved: false }),
  ]);
  mState.summary = summary || mState.summary;
  mState.dashboard = dashboard || mState.dashboard;
  if (!mState.month && dashboard?.month) mState.month = dashboard.month;
  mState.txs = Array.isArray(txs) ? txs : [];
  mState.accounts = Array.isArray(accounts) ? accounts : [];
  mState.categories = Array.isArray(categories) ? categories : [];
  mState.conflicts = Array.isArray(conflicts) ? conflicts : [];
  await loadCache();
}

async function pinnedFetch(method, url, { token = "", sessionToken = "", expectedCertFp = "", body = null } = {}) {
  const res = await invoke("mobile_http_request", {
    method, url,
    token: token || null,
    sessionToken: sessionToken || null,
    expectedCertFp: expectedCertFp || null,
    body: body !== null ? JSON.stringify(body) : null,
  });
  let json = {};
  try { json = res.body ? JSON.parse(res.body) : {}; } catch {}
  return { status: Number(res.status || 0), ok: res.status >= 200 && res.status < 300, json, peerCertFp: res.peer_cert_fp || "" };
}

function renderStatusPill() {
  const conflicts = Number(mState.summary.pending_conflicts || 0);
  const pending = Number(mState.summary.pending_uploads || 0);
  if (conflicts > 0) return `<button type="button" class="m-pill bad" data-m-tab="more"><span class="m-dot"></span>${esc(t("mob.conflicts_n", { n: conflicts }))}</button>`;
  if (pending > 0) return `<button type="button" class="m-pill warn" data-m-tab="more"><span class="m-dot"></span>${esc(t("mob.pending_n", { n: pending }))}</button>`;
  if (mState.summary.paired_url) {
    const label = mState.syncing
      ? t("mob.syncing")
      : (mState.summary.last_sync_at ? t("mob.last_sync_pill", { time: compactSyncTime(mState.summary.last_sync_at) }) : t("mob.last_sync_pill", { time: t("mob.never") }));
    const aria = `${t("mob.last_sync")}: ${shortTime(mState.summary.last_sync_at)}`;
    return `<button type="button" class="m-pill ok" id="m-quick-sync-pill" aria-label="${esc(aria)}" title="${esc(aria)}"><span class="m-dot"></span>${esc(label)}</button>`;
  }
  return `<button type="button" class="m-pill neutral" data-m-tab="more"><span class="m-dot"></span>${esc(t("mob.offline_ready"))}</button>`;
}

function renderCycleBar() {
  const d = mState.dashboard || {};
  const ym = mState.month || d.month || localIsoToday().slice(0, 7);
  return `<div class="m-cycle-bar">
    <button type="button" class="m-cycle-btn" data-m-cycle="-1" aria-label="Previous">${ICONS.chevL}</button>
    <span class="m-cycle-lbl">${esc(ym)}</span>
    <button type="button" class="m-cycle-btn" data-m-cycle="1" aria-label="Next">${ICONS.chev}</button>
  </div>`;
}

function txMetaKey(tx) {
  const aid = String(tx?.account_id || "");
  const dt = String(tx?.booked_at || "").slice(0, 10);
  const cents = Math.round(Number(tx?.amount || 0) * 100);
  const merch = String(tx?.merchant_name || "").trim().toLowerCase();
  return `${aid}|${dt}|${cents}|${merch}`;
}
function lookupDesktopMeta(tx) {
  const map = mState.cache.txmeta || {};
  return map[txMetaKey(tx)] || null;
}
async function desktopReq(method, path, body = null) {
  const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
  if (!base) { mToast(t("mob.not_paired")); return null; }
  const token = await invoke("mobile_get_config", { key: "paired_token" });
  const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
  const pin = (mState.summary.paired_cert_fp || "").trim();
  const r = await pinnedFetch(method, `${base}${path}`, { token, sessionToken, expectedCertFp: pin, body });
  if (r.status === 401) {
    openDesktopLoginSheet(base, pin);
    return null;
  }
  if (!r.ok) throw new Error(r.json?.error || `HTTP ${r.status}`);
  return r.json;
}

function renderTxRow(tx) {
  const cat = catInfo(tx.category_id);
  const meta = lookupDesktopMeta(tx);
  const badges = [];
  if (tx.sync_state === "conflict") badges.push(`<span class="m-badge conflict">!</span>`);
  else if (tx.sync_state === "pending") badges.push(`<span class="m-badge pending">↑</span>`);
  if (meta?.splits?.length) {
    badges.push(`<span class="m-badge info">${esc(t("mob.split_badge"))}</span>`);
    if (meta.splits.some(s => s.is_loan)) badges.push(`<span class="m-badge pending">${esc(t("mob.loan_badge"))}</span>`);
  }
  if (meta?.repaid_receivables?.length) badges.push(`<span class="m-badge ok">${esc(t("mob.repaid_badge"))}</span>`);
  if (tx.is_hidden) badges.push(`<span class="m-badge muted">${esc(t("mob.hidden_badge"))}</span>`);
  if (tx.is_transfer) badges.push(`<span class="m-badge info">${esc(t("mob.transfer_badge"))}</span>`);
  if (tx.is_recurring) badges.push(`<span class="m-badge muted">${esc(t("mob.seg_recurring"))}</span>`);
  const initial = (tx.merchant_name || "?").trim().slice(0, 1).toUpperCase();
  return `<button type="button" class="m-row" data-m-edit-tx="${esc(tx.sync_id)}" style="${tx.is_hidden ? "opacity:0.52" : ""}">
    <span class="m-ico-sq" style="background:${esc(cat.color)}22;color:${esc(cat.color)}">${esc(initial)}</span>
    <span class="m-row-main">
      <div class="m-row-title">${esc(tx.note || tx.merchant_name)}</div>
      <div class="m-row-sub">
        <span>${esc(cat.name)}</span>
        ${badges.join("")}
      </div>
    </span>
    <span class="m-row-end"><div class="m-amt ${tx.amount >= 0 ? "pos" : "neg"}">${fmtMoney(tx.amount, tx.amount > 0, tx.currency)}</div></span>
  </button>`;
}

function renderGroupedTxList(rows) {
  if (!rows.length) {
    return `<div class="m-card m-empty"><strong>${esc(t("mob.empty_tx"))}</strong><div>${esc(t("mob.empty_tx_sub"))}</div></div>`;
  }
  const groups = new Map();
  for (const tx of rows) {
    const key = String(tx.booked_at || "").slice(0, 10) || "Unknown";
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(tx);
  }
  return Array.from(groups.entries()).map(([date, list]) => {
    const net = list.filter(x => !x.is_transfer && !x.is_hidden).reduce((s, x) => s + Number(x.amount || 0), 0);
    return `<div>
      <div class="m-date-hdr"><span>${esc(formatDateHeader(date))}</span><span>${fmtMoney(net, true)}</span></div>
      <div class="m-card-list">${list.map(renderTxRow).join("")}</div>
    </div>`;
  }).join("");
}

function cycleTxs(dateFrom, dateTo) {
  return mState.txs.filter(tx => {
    if (tx.is_hidden || tx.is_transfer) return false;
    const dt = String(tx.booked_at || "").slice(0, 10);
    if (dateFrom && dt < dateFrom) return false;
    if (dateTo && dt > dateTo) return false;
    return true;
  });
}

function daysBetween(startIso, endIso) {
  const s = new Date(`${startIso}T00:00:00`);
  const e = new Date(`${endIso}T00:00:00`);
  if (!Number.isFinite(s.getTime()) || !Number.isFinite(e.getTime()) || e < s) return [];
  const out = [];
  const cur = new Date(s);
  for (let i = 0; i < 65 && cur <= e; i++) {
    out.push(`${cur.getFullYear()}-${String(cur.getMonth() + 1).padStart(2, "0")}-${String(cur.getDate()).padStart(2, "0")}`);
    cur.setDate(cur.getDate() + 1);
  }
  return out;
}

function renderCumulativeCurveSvg(dateFrom, dateTo, cap, currentSpentTotal) {
  const days = daysBetween(dateFrom, dateTo);
  if (!days.length) return "";
  const today = localIsoToday();
  const rows = cycleTxs(dateFrom, dateTo).filter(x => Number(x.amount) < 0);
  const byDay = Object.create(null);
  let rawSum = 0;
  for (const tx of rows) {
    const dt = String(tx.booked_at || "").slice(0, 10);
    const v = Math.abs(Number(tx.amount || 0));
    byDay[dt] = (byDay[dt] || 0) + v;
    rawSum += v;
  }
  // Align scale gently when split loans reduce net spending relative to raw negative rows
  const scale = rawSum > 0.01 && currentSpentTotal >= 0 ? Math.min(1, currentSpentTotal / rawSum) : 1;

  // Determine prior cycle same-length pace
  const prevYm = shiftMonth(mState.month || dateFrom.slice(0, 7), -1);
  const [py, pm] = prevYm.split("-").map(Number);
  const pStart = new Date(dateFrom + "T00:00:00");
  pStart.setMonth(pStart.getMonth() - 1);
  const pEnd = new Date(dateTo + "T00:00:00");
  pEnd.setMonth(pEnd.getMonth() - 1);
  const pFrom = `${pStart.getFullYear()}-${String(pStart.getMonth() + 1).padStart(2, "0")}-${String(pStart.getDate()).padStart(2, "0")}`;
  const pTo = `${pEnd.getFullYear()}-${String(pEnd.getMonth() + 1).padStart(2, "0")}-${String(pEnd.getDate()).padStart(2, "0")}`;
  const prevRows = cycleTxs(pFrom, pTo).filter(x => Number(x.amount) < 0);
  const prevDays = daysBetween(pFrom, pTo);
  const prevByDay = Object.create(null);
  for (const tx of prevRows) {
    const dt = String(tx.booked_at || "").slice(0, 10);
    prevByDay[dt] = (prevByDay[dt] || 0) + Math.abs(Number(tx.amount || 0));
  }

  let acc = 0;
  const curPts = [];
  let pAcc = 0;
  const prevPts = [];
  const lastIdx = days.reduce((best, dt, i) => (dt <= today ? i : best), -1);
  const drawEndIdx = dateTo < today ? days.length - 1 : Math.max(0, lastIdx);

  for (let i = 0; i < days.length; i++) {
    acc += (byDay[days[i]] || 0) * scale;
    if (i <= drawEndIdx) curPts.push(acc);
    if (i < prevDays.length) {
      pAcc += prevByDay[prevDays[i]] || 0;
      prevPts.push(pAcc);
    }
  }
  const maxVal = Math.max(10, cap || 0, ...curPts, ...prevPts) * 1.12;
  const w = 326, h = 92, top = 12, bot = 74, padX = 6;
  const plotW = w - padX * 2, plotH = bot - top;
  const xAt = i => padX + (days.length > 1 ? (i / (days.length - 1)) * plotW : plotW / 2);
  const yAt = v => bot - (Math.min(maxVal, Math.max(0, v)) / maxVal) * plotH;

  const curLine = curPts.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
  const curArea = curPts.length ? `${xAt(0).toFixed(1)},${bot} ${curLine} ${xAt(curPts.length - 1).toFixed(1)},${bot}` : "";
  const prevLine = prevPts.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
  const capY = cap > 0 ? yAt(cap) : -1;
  const dotX = curPts.length ? xAt(curPts.length - 1) : xAt(0);
  const dotY = curPts.length ? yAt(curPts[curPts.length - 1]) : bot;
  const midIdx = Math.floor(days.length / 2);

  return `
    <svg viewBox="0 0 ${w} ${h}" class="m-chart-svg" style="display:block">
      <defs>
        <linearGradient id="mCumGrad" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="#3b82f6" stop-opacity="0.34"/>
          <stop offset="100%" stop-color="#3b82f6" stop-opacity="0.0"/>
        </linearGradient>
      </defs>
      ${capY >= 0 ? `<line x1="${padX}" y1="${capY.toFixed(1)}" x2="${w - padX}" y2="${capY.toFixed(1)}" stroke="rgba(251,113,133,0.58)" stroke-width="1.1" stroke-dasharray="4 3"/>
        <text x="${padX + 2}" y="${Math.max(9, capY - 3).toFixed(1)}" fill="var(--m-danger)" font-size="9.5" font-weight="600">${esc(t("mob.budget_short"))} ${fmtMoney(cap)}</text>` : ""}
      ${prevPts.length > 1 ? `<polyline points="${prevLine}" fill="none" stroke="rgba(148,163,184,0.42)" stroke-width="1.4" stroke-dasharray="3 3"/>` : ""}
      ${curArea ? `<polygon points="${curArea}" fill="url(#mCumGrad)"/>` : ""}
      ${curPts.length > 1 ? `<polyline points="${curLine}" fill="none" stroke="#3b82f6" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>` : ""}
      <line x1="${dotX.toFixed(1)}" y1="${dotY.toFixed(1)}" x2="${dotX.toFixed(1)}" y2="${bot}" stroke="rgba(59,130,246,0.35)" stroke-width="1" stroke-dasharray="2 2"/>
      <circle cx="${dotX.toFixed(1)}" cy="${dotY.toFixed(1)}" r="6" fill="rgba(59,130,246,0.28)"/>
      <circle cx="${dotX.toFixed(1)}" cy="${dotY.toFixed(1)}" r="3.2" fill="#60a5fa" stroke="var(--m-card)" stroke-width="1.3"/>
      ${curPts.length ? `<text x="${Math.min(w - padX, Math.max(padX + 24, dotX)).toFixed(1)}" y="${Math.max(10, dotY - 7).toFixed(1)}" text-anchor="middle" fill="#60a5fa" font-size="9.5" font-weight="700">${esc(fmtMoneyCompact(curPts[curPts.length - 1]))}</text>` : ""}
      <text x="${padX}" y="${h - 4}" fill="var(--m-ink-3)" font-size="9.5">${esc(days[0].slice(5))}</text>
      <text x="${xAt(midIdx).toFixed(1)}" y="${h - 4}" text-anchor="middle" fill="var(--m-ink-3)" font-size="9.5">${esc(days[midIdx].slice(5))}</text>
      <text x="${w - padX}" y="${h - 4}" text-anchor="end" fill="var(--m-ink-3)" font-size="9.5">${esc(days[days.length - 1].slice(5))}</text>
    </svg>
    <div class="m-curve-legend">
      <span style="display:inline-flex;align-items:center;gap:5px"><i class="m-cat-dot" style="background:#3b82f6"></i>${esc(t("mob.cum_curve"))}</span>
      <span style="display:inline-flex;align-items:center;gap:5px"><i style="width:12px;height:2px;border-top:2px dashed rgba(148,163,184,0.65);display:inline-block"></i>${esc(t("mob.prev_month"))}</span>
    </div>
  `;
}

function renderInteractiveDonutSvg(cats, total, selectedId = "") {
  const r = 56, c = 2 * Math.PI * r;
  let off = 0;
  if (!total || !cats.length) {
    return `<svg viewBox="0 0 146 146"><circle cx="73" cy="73" r="${r}" fill="none" stroke="var(--m-surface)" stroke-width="18"/></svg>`;
  }
  const segs = cats.slice(0, 10).map(item => {
    const val = Math.max(0, Number(item.spent ?? item.amount ?? 0));
    const frac = val / total;
    const len = Math.max(3, frac * c);
    const active = selectedId && selectedId === item.id;
    const dim = selectedId && selectedId !== item.id;
    const dash = `${Math.max(0, len - 2.5).toFixed(2)} ${c.toFixed(2)}`;
    const dOff = (-off).toFixed(2);
    const s = `<circle class="m-donut-seg" cx="73" cy="73" r="${r}" fill="none" stroke="${esc(item.color || "#3b82f6")}" stroke-width="${active ? 22 : 17}" stroke-dasharray="${dash}" stroke-dashoffset="${dOff}" opacity="${dim ? 0.30 : 1}" transform="rotate(-90 73 73)" pointer-events="none"/>`
      + `<circle class="m-donut-hit" data-m-ov-cat="${esc(item.id)}" cx="73" cy="73" r="${r}" fill="none" stroke="transparent" stroke-width="34" stroke-dasharray="${len.toFixed(2)} ${c.toFixed(2)}" stroke-dashoffset="${dOff}" transform="rotate(-90 73 73)" style="cursor:pointer;pointer-events:stroke"/>`;
    off += len;
    return s;
  }).join("");
  return `<svg viewBox="0 0 146 146"><circle cx="73" cy="73" r="${r}" fill="none" stroke="var(--m-surface)" stroke-width="17"/>${segs}</svg>`;
}

/* ============ TAB 1: OVERVIEW (Compact SuiShouJi Hero + Expandable Curve + Category Drilldown) ============ */
function renderOverviewTab() {
  const d = mState.dashboard || {};
  const deskSum = (mState.cache.dashboard?.month === d.month ? mState.cache.dashboard?.summary : null) || {};
  const cap = Number(deskSum.monthly_budget_cap || mState.categories.reduce((s, c) => s + Number(c.monthly_budget || 0), 0));
  const spent = Number(d.spending || 0);
  const income = Number(d.income || 0);
  const net = Number(d.net_cashflow || 0);
  const left = cap - spent;
  const pctUsed = cap > 0 ? (spent / cap) * 100 : 0;
  const overBudget = cap > 0 && left < 0;
  const today = localIsoToday();
  const df = d.date_from || `${(d.month || today.slice(0, 7))}-01`;
  const dt = d.date_to || today;
  const elapsedDays = Math.max(1, daysBetween(df, dt < today ? dt : today).length);
  const dailyAvg = spent / elapsedDays;
  const uncat = Number(d.uncategorized_count || 0);
  const conflicts = Number(mState.summary.pending_conflicts || 0);
  const cats = (d.categories || []).filter(c => Number(c.spent || 0) > 0);
  const maxCat = Math.max(1, ...cats.map(c => Number(c.spent || 0)));

  const selCatObj = mState.selectedOverviewCat ? cats.find(c => c.id === mState.selectedOverviewCat) : null;
  const donutCenterAmt = selCatObj ? Number(selCatObj.spent || 0) : spent;
  const donutCenterLbl = selCatObj ? selCatObj.name : t("mob.spent");

  const periodTxs = cycleTxs(df, dt);
  const catTxMap = Object.create(null);
  for (const tx of periodTxs) {
    if (Number(tx.amount) >= 0) continue;
    const cid = tx.category_id || "other";
    if (!catTxMap[cid]) catTxMap[cid] = [];
    catTxMap[cid].push(tx);
  }

  return `
    <section class="m-compact-hero">
      <button type="button" class="m-ch-trigger" id="m-toggle-curve" aria-expanded="${mState.curveExpanded ? "true" : "false"}">
        <div class="m-ch-top">
          <div class="m-ch-main">
            <small>${esc(t("mob.this_month_spend"))}</small>
            <strong>${fmtMoney(spent)}</strong>
          </div>
          <div class="m-ch-side">
            <span>${esc(t("mob.income"))}</span><b>${fmtMoney(income)}</b>
            <span>${esc(t("mob.net"))}</span><b class="${net >= 0 ? "pos" : "neg"}">${fmtMoney(net, true)}</b>
            <span>${esc(t("mob.daily_avg"))}</span><b>${fmtMoney(dailyAvg)}</b>
          </div>
        </div>
        ${cap > 0 ? `
          <div class="m-ch-budget">
            <div class="m-ch-budget-row">
              <span>${esc(overBudget ? t("mob.budget_over") : t("mob.budget_remain"))} <b class="${overBudget ? "over" : ""}">${fmtMoney(Math.abs(left))}</b></span>
              <span>${pctUsed.toFixed(1)}% / ${fmtMoney(cap)}</span>
            </div>
            <div class="m-ch-bar"><i class="${overBudget ? "over" : ""}" style="width:${Math.min(100, Math.max(0, pctUsed)).toFixed(1)}%"></i></div>
          </div>
        ` : ""}
        <div class="m-ch-toggle-row ${mState.curveExpanded ? "open" : ""}">
          <span>${esc(mState.curveExpanded ? t("mob.collapse_curve") : t("mob.expand_curve"))}</span>
          ${ICONS.chevDown}
        </div>
      </button>
      ${mState.curveExpanded ? `<div class="m-ch-curve-panel">${renderCumulativeCurveSvg(df, dt, cap, spent)}</div>` : ""}
    </section>

    ${conflicts > 0 ? `<button type="button" class="m-alert-strip bad" data-m-tab="more"><span>${esc(t("mob.conflicts_n", { n: conflicts }))}</span>${ICONS.chev}</button>` : ""}
    ${uncat > 0 ? `<button type="button" class="m-alert-strip" id="m-jump-review"><span>${esc(t("mob.needs_review_n", { n: uncat }))}</span>${ICONS.chev}</button>` : ""}

    <section class="m-section">
      <div class="m-section-head">
        <span>${esc(t("mob.category_share"))}</span>
        <button type="button" class="text-link" id="m-open-all-bills">${esc(t("mob.all_bills"))} (${Number(d.tx_count || periodTxs.length)}) ›</button>
      </div>
      <div class="m-card">
        ${cats.length ? `
          <div class="m-cat-donut-hero">
            <div class="m-donut-v3">
              ${renderInteractiveDonutSvg(cats, spent, mState.selectedOverviewCat)}
              <div class="m-donut-v3-center">
                <strong>${fmtMoneyCompact(donutCenterAmt)}</strong>
                <span>${esc(donutCenterLbl)}</span>
              </div>
            </div>
            <div class="m-cat-legend-list">
              ${cats.map(c => {
                const pct = spent > 0 ? Math.round((Number(c.spent || 0) / spent) * 100) : 0;
                const active = mState.selectedOverviewCat === c.id;
                return `<button type="button" class="m-cat-leg-btn ${active ? "active" : ""}" data-m-ov-cat="${esc(c.id)}" style="opacity:${mState.selectedOverviewCat && !active ? 0.45 : 1}" aria-pressed="${active ? "true" : "false"}">
                  <span class="m-cat-leg-l"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i><span>${esc(c.name)}</span></span>
                  <span class="m-cat-leg-r"><small>${pct}%</small><b>${fmtMoneyCompact(c.spent || 0)}</b></span>
                </button>`;
              }).join("")}
            </div>
          </div>

          ${selCatObj ? (() => {
            const subTxs = catTxMap[selCatObj.id] || [];
            return `
              <div class="m-cat-drill-head">
                <span style="display:inline-flex;align-items:center;gap:7px">
                  <i class="m-cat-dot" style="background:${esc(selCatObj.color || "#3b82f6")}"></i>
                  <span>${esc(selCatObj.name)}</span>
                  <small style="color:var(--m-ink-3);font-weight:500">${esc(t("mob.tx_count_n", { n: subTxs.length }))} · ${fmtMoney(selCatObj.spent || 0)}</small>
                </span>
                <button type="button" class="text-link" data-m-ov-cat="${esc(selCatObj.id)}">${esc(t("drawer.cancel"))}</button>
              </div>
              <div class="m-cat-drill-box">
                ${subTxs.length ? subTxs.map(renderTxRow).join("") : `<div class="m-empty" style="padding:14px">${esc(t("mob.no_cat_tx"))}</div>`}
              </div>
            `;
          })() : `<div class="m-sub" style="text-align:center;margin:2px 0 0;font-size:11.5px;color:var(--m-ink-3)">${esc(t("mob.tap_cat_hint"))}</div>`}
        ` : `<div class="m-empty"><strong>${esc(t("mob.empty_tx"))}</strong><div>${esc(t("mob.empty_tx_sub"))}</div></div>`}
      </div>
    </section>
  `;
}

/* ============ TAB 2: ACTIVITY (Date-Grouped Ledger) ============ */
function filteredTxs() {
  const q = mState.search.trim().toLowerCase();
  return mState.txs.filter(tx => {
    if (mState.filter === "hidden") { if (!tx.is_hidden) return false; }
    else if (tx.is_hidden) return false;
    if (mState.filter === "review" && (tx.category_id && tx.category_id !== "other" || tx.is_transfer)) return false;
    if (mState.filter === "pending" && tx.sync_state !== "pending") return false;
    if (mState.filter === "expense" && Number(tx.amount) >= 0) return false;
    if (mState.filter === "income" && Number(tx.amount) <= 0) return false;
    if (!q) return true;
    return `${tx.merchant_name} ${tx.note} ${tx.description} ${catInfo(tx.category_id).name}`.toLowerCase().includes(q);
  });
}

function renderActivityTab() {
  const filters = [
    ["all", t("mob.filter_all")],
    ["review", t("mob.filter_review")],
    ["expense", t("mob.filter_expense")],
    ["income", t("mob.filter_income")],
    ["pending", t("mob.filter_pending")],
    ["hidden", t("mob.filter_hidden")],
  ];
  return `
    <div class="m-search-wrap">
      ${ICONS.search}
      <input class="m-search" id="m-search-input" type="search" placeholder="${esc(t("mob.search_ph"))}" value="${esc(mState.search)}">
    </div>
    <div class="m-chips" role="tablist">
      ${filters.map(([k, lbl]) => `<button type="button" class="m-chip ${mState.filter === k ? "active" : ""}" data-m-filter="${k}">${esc(lbl)}</button>`).join("")}
    </div>
    <div id="m-activity-list">${renderGroupedTxList(filteredTxs())}</div>
  `;
}

/* ============ TAB 2: CHARTS (Chart-First Analytics) ============ */
function renderChartsTab() {
  const d = mState.dashboard || {};
  const an = mState.cache.analytics || {};
  const isSingleMonth = mState.chartRange === "1m";

  // Daily spending pace: prefer synced /api/analytics daily_spend, fallback to local SQLite rows
  let daily = Array.isArray(an.daily_spend) && an.daily_spend.length ? an.daily_spend : [];
  if (!daily.length) {
    const today = localIsoToday();
    const start = new Date(`${today}T00:00:00`);
    start.setDate(start.getDate() - 29);
    const byDay = Object.create(null);
    for (const tx of mState.txs) {
      if (tx.is_hidden || tx.is_transfer || Number(tx.amount) >= 0) continue;
      const dt = String(tx.booked_at || "").slice(0, 10);
      byDay[dt] = (byDay[dt] || 0) + Math.abs(Number(tx.amount || 0));
    }
    daily = [];
    for (let i = 0; i < 30; i++) {
      const cur = new Date(start);
      cur.setDate(start.getDate() + i);
      const ds = `${cur.getFullYear()}-${String(cur.getMonth() + 1).padStart(2, "0")}-${String(cur.getDate()).padStart(2, "0")}`;
      daily.push({ date: ds, spend: byDay[ds] || 0 });
    }
  }
  const maxDaily = Math.max(1, ...daily.map(x => Number(x.spend || 0)));
  const dailyAvg = daily.reduce((s, x) => s + Number(x.spend || 0), 0) / Math.max(1, daily.length);
  let selDailyIdx = mState.selectedDailyIdx;
  if (selDailyIdx < 0 || selDailyIdx >= daily.length) {
    // Highlight the highest spending day by default
    selDailyIdx = daily.reduce((best, item, i) => (Number(item.spend || 0) > Number(daily[best]?.spend || 0) ? i : best), 0);
  }
  const selDay = daily[selDailyIdx] || null;
  const dw = 326, dh = 98, dBot = 80, dTop = 10, step = dw / Math.max(1, daily.length);
  const dailyBars = daily.map((item, i) => {
    const val = Number(item.spend || 0);
    const bh = val > 0 ? Math.max(4, (val / maxDaily) * (dBot - dTop)) : 2;
    const x = i * step + 1;
    const bw = Math.max(3.5, step - 2.6);
    const active = i === selDailyIdx;
    return `<rect data-m-daily-idx="${i}" x="${x.toFixed(1)}" y="${(dBot - bh).toFixed(1)}" width="${bw.toFixed(1)}" height="${bh.toFixed(1)}" rx="2.5" fill="${active ? "#3b82f6" : "rgba(100,116,139,0.42)"}" style="cursor:pointer"/>`;
  }).join("");
  const avgY = dBot - Math.min(dBot - dTop, (dailyAvg / maxDaily) * (dBot - dTop));

  // Category share: use analytics breakdown for multi-month windows, local cycle dashboard for 1m
  const catsRaw = (!isSingleMonth && Array.isArray(an.category_breakdown) && an.category_breakdown.length)
    ? an.category_breakdown.map(c => ({ id: c.id, name: c.name, color: c.color, spent: Number(c.amount || 0), tx_count: Number(c.tx_count || 0) }))
    : (d.categories || []).filter(c => Number(c.spent || 0) > 0);
  const totalSpent = catsRaw.reduce((s, c) => s + Number(c.spent || 0), 0);
  const maxCat = Math.max(1, ...catsRaw.map(c => Number(c.spent || 0)));

  // Monthly trend (only shown when window > 1m!)
  const trend = !isSingleMonth && Array.isArray(an.monthly_trend) ? an.monthly_trend.slice(-6) : [];
  let trendHtml = "";
  if (trend.length > 1) {
    const maxT = Math.max(1, ...trend.map(x => Math.max(Number(x.income || 0), Number(x.spend || x.spending || 0))));
    const barW = 14, pairGap = 4, slotW = 52, baseY = 104, chartH = 74;
    const svgW = Math.max(310, trend.length * slotW + 12);
    let selTIdx = mState.selectedTrendIdx;
    if (selTIdx < 0 || selTIdx >= trend.length) selTIdx = trend.length - 1;
    const selM = trend[selTIdx];
    const netPts = [];
    const bars = trend.map((m, i) => {
      const cx = 6 + i * slotW + slotW / 2;
      const inc = Number(m.income || 0);
      const sp = Number(m.spend || m.spending || 0);
      const hi = Math.max(2, (inc / maxT) * chartH);
      const hs = Math.max(2, (sp / maxT) * chartH);
      const net = Number(m.net ?? (inc - sp));
      const ny = Math.max(14, Math.min(baseY - 4, baseY - ((Math.max(0, net) / maxT) * chartH)));
      netPts.push(`${cx.toFixed(1)},${ny.toFixed(1)}`);
      const lbl = String(m.month || "").slice(5);
      const isAct = i === selTIdx;
      const ix = cx - barW - pairGap / 2;
      const sx = cx + pairGap / 2;
      return `<g data-m-trend-idx="${i}" style="cursor:pointer">
                <rect x="${(cx - slotW / 2 + 2).toFixed(1)}" y="4" width="${(slotW - 4).toFixed(1)}" height="${baseY + 18}" rx="8" fill="${isAct ? "rgba(59,130,246,0.08)" : "transparent"}"/>
                <rect x="${ix.toFixed(1)}" y="${(baseY - hi).toFixed(1)}" width="${barW}" height="${hi.toFixed(1)}" rx="3.5" fill="#10b981" opacity="${isAct ? 1 : 0.78}"/>
                <rect x="${sx.toFixed(1)}" y="${(baseY - hs).toFixed(1)}" width="${barW}" height="${hs.toFixed(1)}" rx="3.5" fill="#3b82f6" opacity="${isAct ? 1 : 0.78}"/>
                <text x="${(ix + barW / 2).toFixed(1)}" y="${Math.max(10, baseY - hi - 3).toFixed(1)}" text-anchor="middle" fill="#34d399" font-size="8.2" font-weight="650">${esc(fmtShortNum(inc))}</text>
                <text x="${(sx + barW / 2).toFixed(1)}" y="${Math.max(10, baseY - hs - 3).toFixed(1)}" text-anchor="middle" fill="#60a5fa" font-size="8.2" font-weight="650">${esc(fmtShortNum(sp))}</text>
                <text x="${cx.toFixed(1)}" y="${baseY + 14}" text-anchor="middle" fill="${isAct ? "var(--m-ink)" : "var(--m-ink-3)"}" font-size="10" font-weight="${isAct ? "700" : "500"}">${esc(lbl)}</text>
              </g>`;
    }).join("");
    const lineSvg = `<polyline points="${netPts.join(" ")}" fill="none" stroke="#f59e0b" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" pointer-events="none"/>`
      + netPts.map((pt, i) => {
        const [px, py] = pt.split(",");
        return `<circle cx="${px}" cy="${py}" r="${i === selTIdx ? 3.8 : 2.8}" fill="#f59e0b" stroke="var(--m-card)" stroke-width="1.3" pointer-events="none"/>`;
      }).join("");
    const selInc = Number(selM?.income || 0), selSp = Number(selM?.spend || selM?.spending || 0), selNet = Number(selM?.net ?? (selInc - selSp));
    trendHtml = `
      <section class="m-section">
        <div class="m-section-head">
          <span>${esc(t("mob.income_vs_spend"))}</span>
          <span style="display:inline-flex;gap:8px;font-size:10.5px;font-weight:550">
            <span style="display:inline-flex;align-items:center;gap:3px"><i class="m-cat-dot" style="background:#10b981;width:6px;height:6px"></i>${esc(t("mob.income"))}</span>
            <span style="display:inline-flex;align-items:center;gap:3px"><i class="m-cat-dot" style="background:#3b82f6;width:6px;height:6px"></i>${esc(t("mob.spent"))}</span>
            <span style="display:inline-flex;align-items:center;gap:3px"><i class="m-cat-dot" style="background:#f59e0b;width:6px;height:6px"></i>${esc(t("mob.net"))}</span>
          </span>
        </div>
        <div class="m-card">
          ${selM ? `<div style="display:flex;justify-content:center;margin-bottom:6px"><span class="m-bar-tooltip">${esc(String(selM.month || "").slice(5))} · <span style="color:var(--m-good)">${fmtMoneyCompact(selInc)}</span> / <span style="color:#60a5fa">${fmtMoneyCompact(selSp)}</span> / <span style="color:#f59e0b">${fmtMoneyCompact(selNet)}</span></span></div>` : ""}
          <svg class="m-chart-svg" viewBox="0 0 ${svgW} 124">${bars}${lineSvg}</svg>
        </div>
      </section>`;
  }

  const merchants = Array.isArray(an.top_merchants) ? an.top_merchants.slice(0, 6) : [];
  const maxMerch = Math.max(1, ...merchants.map(m => Number(m.amount || 0)));

  return `
    <section class="m-section">
      <div class="m-section-head">
        <span>${esc(t("mob.daily_pace"))}</span>
        <span style="font-variant-numeric:tabular-nums">${esc(t("mob.daily_avg"))} ${fmtMoney(dailyAvg)}</span>
      </div>
      <div class="m-card">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px;min-height:24px">
          <span style="font-size:10.5px;color:var(--m-ink-3);font-variant-numeric:tabular-nums">max ${esc(fmtMoneyCompact(maxDaily))}</span>
          ${selDay ? `<span class="m-bar-tooltip">${esc(String(selDay.date || "").slice(5))} · ${fmtMoney(selDay.spend || 0)}</span>` : ""}
        </div>
        <svg class="m-chart-svg" viewBox="0 0 ${dw} ${dh}">
          <line x1="0" y1="${avgY.toFixed(1)}" x2="${dw}" y2="${avgY.toFixed(1)}" stroke="rgba(148,163,184,0.34)" stroke-width="1" stroke-dasharray="3 3"/>
          ${dailyBars}
          <text x="2" y="${dh - 3}" fill="var(--m-ink-3)" font-size="9.5">${esc(String(daily[0]?.date || "").slice(5))}</text>
          <text x="${dw / 2}" y="${dh - 3}" text-anchor="middle" fill="var(--m-ink-3)" font-size="9.5">${esc(String(daily[Math.floor(daily.length / 2)]?.date || "").slice(5))}</text>
          <text x="${dw - 2}" y="${dh - 3}" text-anchor="end" fill="var(--m-ink-3)" font-size="9.5">${esc(String(daily[daily.length - 1]?.date || "").slice(5))}</text>
        </svg>
      </div>
    </section>

    ${trendHtml}

    <section class="m-section">
      <div class="m-section-head">
        <span>${esc(t("mob.category_share"))}</span>
        <button type="button" class="text-link" id="m-open-budget-sheet">${esc(t("mob.budget_short"))} ›</button>
      </div>
      <div class="m-card">
        ${catsRaw.length ? `
          <div class="m-cat-donut-hero" style="margin-bottom:0;grid-template-columns:104px minmax(0,1fr)">
            <div class="m-donut-v3" style="width:104px;height:104px">
              <div style="width:104px;height:104px">${renderInteractiveDonutSvg(catsRaw, totalSpent, "").replace('viewBox="0 0 146 146"', 'viewBox="0 0 146 146" style="width:104px;height:104px"')}</div>
              <div class="m-donut-v3-center" style="padding:0 12px"><strong style="font-size:13px">${fmtMoneyCompact(totalSpent)}</strong><span style="font-size:10px">${esc(mState.chartRange.toUpperCase())}</span></div>
            </div>
            <div style="display:grid;gap:7px">
              ${catsRaw.slice(0, 5).map(c => {
                const pct = totalSpent > 0 ? Math.round((Number(c.spent || 0) / totalSpent) * 100) : 0;
                return `<button type="button" class="m-rank-row" data-m-chart-cat="${esc(c.id)}" style="padding:2px 0">
                  <div class="m-rank-top">
                    <b style="display:flex;align-items:center;gap:6px"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i>${esc(c.name)}</b>
                    <span>${pct}% · ${fmtMoney(c.spent || 0)}</span>
                  </div>
                  <div class="m-bar"><i style="width:${Math.min(100, (Number(c.spent || 0) / maxCat) * 100).toFixed(1)}%;background:${esc(c.color || "#3b82f6")}"></i></div>
                </button>`;
              }).join("")}
            </div>
          </div>
        ` : `<div class="m-empty">${esc(t("mob.empty_tx"))}</div>`}
      </div>
    </section>

    ${merchants.length ? `
    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.top_merchants"))}</span></div>
      <div class="m-card" style="display:grid;gap:8px">
        ${merchants.map(m => `
          <button type="button" class="m-rank-row" data-m-chart-merchant="${esc(m.name)}">
            <div class="m-rank-top">
              <b>${esc(m.name)}</b>
              <span>${esc(t("mob.tx_count_n", { n: Number(m.tx_count || 0) }))} · ${fmtMoney(m.amount || 0)}</span>
            </div>
            <div class="m-bar"><i style="width:${Math.min(100, (Number(m.amount || 0) / maxMerch) * 100).toFixed(1)}%;background:${esc(m.category_color || "#3b82f6")}"></i></div>
          </button>`).join("")}
      </div>
    </section>` : ""}
  `;
}

/* ============ TAB 3: WEALTH (Flattened Chart-First Flow — Zero 4-Tab Header!) ============ */
function renderNetWorthStackedSvg(history) {
  if (!Array.isArray(history) || history.length < 2) {
    return `<div style="height:26px"></div>`;
  }
  const totals = history.map(p => Number(p.net_worth || 0));
  const cashes = history.map(p => Number(p.cash_total || 0));
  const maxV = Math.max(10, ...totals, ...cashes) * 1.12;
  const w = 326, h = 110, top = 12, bot = 92, pad = 6;
  const xAt = i => pad + (i / (history.length - 1)) * (w - pad * 2);
  const yAt = v => bot - (Math.max(0, v) / maxV) * (bot - top);
  const topLine = totals.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
  const invArea = `${pad},${bot} ${topLine} ${w - pad},${bot}`;
  const cashLine = cashes.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
  const cashArea = `${pad},${bot} ${cashLine} ${w - pad},${bot}`;
  const lastX = xAt(history.length - 1).toFixed(1), lastY = yAt(totals[totals.length - 1]).toFixed(1);
  const midIdx = Math.floor(history.length / 2);
  return `<svg class="m-chart-svg" viewBox="0 0 ${w} ${h}" style="margin-top:8px;display:block">
    <defs>
      <linearGradient id="mNwInv" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#3b82f6" stop-opacity="0.52"/><stop offset="100%" stop-color="#3b82f6" stop-opacity="0.10"/></linearGradient>
      <linearGradient id="mNwCash" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#60a5fa" stop-opacity="0.30"/><stop offset="100%" stop-color="#334155" stop-opacity="0.22"/></linearGradient>
    </defs>
    <polygon points="${invArea}" fill="url(#mNwInv)"/>
    <polygon points="${cashArea}" fill="url(#mNwCash)"/>
    <polyline points="${topLine}" fill="none" stroke="rgba(248,250,252,0.85)" stroke-width="1.8" stroke-dasharray="4 3"/>
    <circle cx="${lastX}" cy="${lastY}" r="3.4" fill="var(--m-ink)"/>
    <text x="${pad}" y="11" fill="var(--m-ink-3)" font-size="9">${esc(fmtMoneyCompact(maxV))}</text>
    <text x="${Math.min(w - pad, Number(lastX) - 4).toFixed(1)}" y="${Math.max(11, Number(lastY) - 6).toFixed(1)}" text-anchor="end" fill="var(--m-ink)" font-size="9.5" font-weight="700">${esc(fmtMoneyCompact(totals[totals.length - 1]))}</text>
    <text x="${pad}" y="${h - 4}" fill="var(--m-ink-3)" font-size="9.5">${esc(String(history[0].snapshot_date || "").slice(5))}</text>
    <text x="${xAt(midIdx).toFixed(1)}" y="${h - 4}" text-anchor="middle" fill="var(--m-ink-3)" font-size="9.5">${esc(String(history[midIdx].snapshot_date || "").slice(5))}</text>
    <text x="${w - pad}" y="${h - 4}" text-anchor="end" fill="var(--m-ink)" font-size="9.5" font-weight="600">${esc(String(history[history.length - 1].snapshot_date || "").slice(5))}</text>
  </svg>`;
}

function renderInvTrendSvg(points, filterKey = "all", metaList = []) {
  if (!Array.isArray(points) || points.length < 2) return "";
  const matchKeys = filterKey === "all"
    ? null
    : new Set(metaList.filter(p => p.account_name === filterKey || p.asset_class === filterKey).map(p => p.key));
  const vals = points.map(p => {
    if (!matchKeys) return Number(p.total || 0);
    let s = 0;
    const map = p.values || {};
    for (const k of matchKeys) s += Number(map[k] || 0);
    return s;
  });
  const min = Math.min(...vals), max = Math.max(...vals), span = Math.max(1, max - min);
  const w = 326, h = 88, pad = 10;
  const pts = vals.map((v, i) => {
    const x = pad + (i / (vals.length - 1)) * (w - pad * 2);
    const y = pad + (1 - (v - min) / span) * (h - pad * 2);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const area = `${pad},${h - pad} ${pts.join(" ")} ${w - pad},${h - pad}`;
  const up = vals[vals.length - 1] >= vals[0];
  const color = up ? "#10b981" : "#fb7185";
  const last = pts[pts.length - 1].split(",");
  return `<svg class="m-chart-svg" viewBox="0 0 ${w} ${h}" style="margin-bottom:8px;display:block">
    <defs><linearGradient id="mInvG" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="${color}" stop-opacity="0.30"/><stop offset="100%" stop-color="${color}" stop-opacity="0"/></linearGradient></defs>
    <polygon points="${area}" fill="url(#mInvG)"/>
    <polyline points="${pts.join(" ")}" fill="none" stroke="${color}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
    <circle cx="${last[0]}" cy="${last[1]}" r="3.4" fill="${color}" stroke="var(--m-card)" stroke-width="1.3"/>
    <text x="${pad}" y="10" fill="var(--m-ink-3)" font-size="9">${esc(fmtMoneyCompact(max))}</text>
    <text x="${pad}" y="${h - 2}" fill="var(--m-ink-3)" font-size="9">${esc(fmtMoneyCompact(min))}</text>
    <text x="${Math.max(pad + 34, Number(last[0]) - 6).toFixed(1)}" y="${Math.max(11, Number(last[1]) - 6).toFixed(1)}" text-anchor="end" fill="${color}" font-size="9.5" font-weight="700">${esc(fmtMoneyCompact(vals[vals.length - 1]))}</text>
  </svg>`;
}

function renderWealthTab() {
  const w = mState.cache.wealth || null;
  const inv = mState.cache.investments || null;
  const recv = mState.cache.receivables || null;
  const paired = Boolean(mState.summary.paired_url);

  // Align strictly with backend-rust WealthDashboard & investments_trends JSON fields
  const cashTotal = Number(w?.cash_total ?? mState.accounts.reduce((s, a) => s + Number(a.balance || 0), 0));
  const investTotal = Number(w?.investment_total ?? ((Number(w?.etf_total || 0)) + Number(w?.stock_total || 0) + Number(w?.crypto_total || 0) + Number(w?.other_total || 0)));
  const debtTotal = Number(w?.liability_total ?? w?.liabilities_total ?? 0);
  const netWorth = Number(w?.net_worth ?? (cashTotal + investTotal - debtTotal));
  const history = Array.isArray(w?.history) ? w.history : [];

  const trendPoints = Array.isArray(inv?.points) ? inv.points : [];
  const trendMeta = Array.isArray(inv?.positions) ? inv.positions : [];
  const rawPositions = (Array.isArray(w?.positions) && w.positions.length) ? w.positions : trendMeta;

  // Build dynamic filter chips (All + distinct accounts & asset classes)
  const filterSet = new Set();
  for (const p of rawPositions) {
    if (p.account_name) filterSet.add(p.account_name);
    if (p.asset_class) filterSet.add(p.asset_class);
  }
  const filters = ["all", ...Array.from(filterSet).slice(0, 6)];
  const activeFilter = filters.includes(mState.invFilter) ? mState.invFilter : "all";
  const shownPositions = activeFilter === "all"
    ? rawPositions
    : rawPositions.filter(p => p.account_name === activeFilter || p.asset_class === activeFilter);
  const shownTotal = activeFilter === "all"
    ? (investTotal || shownPositions.reduce((s, p) => s + Number(p.value_base ?? p.latest_value ?? 0), 0))
    : shownPositions.reduce((s, p) => s + Number(p.value_base ?? p.latest_value ?? 0), 0);

  const curveSvg = renderInvTrendSvg(trendPoints, activeFilter, trendMeta);
  const loanItems = Array.isArray(recv?.receivables) ? recv.receivables : (Array.isArray(recv?.items) ? recv.items : []);
  const openLoanTotal = loanItems.filter(r => r.status !== "repaid").reduce((s, r) => s + Number(r.amount || 0), 0);

  const firstNw = history.length >= 2 ? Number(history[0].net_worth || 0) : netWorth;
  const nwDelta = netWorth - firstNw;
  const nwPct = firstNw > 0.01 ? (nwDelta / firstNw) * 100 : 0;

  return `
    <section class="m-hero" style="margin-bottom:12px">
      <div class="m-hero-top">
        <div>
          <div class="m-hero-kicker">${esc(t("mob.net_worth_excl_loans"))}</div>
          <div class="m-hero-num">${fmtMoney(netWorth)}</div>
        </div>
        ${history.length >= 2 ? `<span class="m-pill ${nwDelta >= 0 ? "ok" : "bad"}">${fmtMoney(nwDelta, true)} (${nwPct >= 0 ? "+" : ""}${nwPct.toFixed(1)}%)</span>` : renderStatusPill()}
      </div>
      ${renderNetWorthStackedSvg(history)}
      <div class="m-hero-stats">
        <div><small><i class="m-cat-dot" style="display:inline-block;background:#60a5fa;margin-right:4px"></i>${esc(t("mob.cash"))}</small><strong>${fmtMoney(cashTotal)}</strong>${w?.broker_cash_total ? `<small>${esc(t("mob.cash_at_brokers", { amount: fmtMoney(w.broker_cash_total) }))}</small>` : ""}</div>
        <div><small><i class="m-cat-dot" style="display:inline-block;background:#3b82f6;margin-right:4px"></i>${esc(t("mob.investments"))}</small><strong>${fmtMoney(investTotal)}</strong></div>
        <div><small><i class="m-cat-dot" style="display:inline-block;background:#fb7185;margin-right:4px"></i>${esc(t("mob.debt"))}</small><strong>${fmtMoney(debtTotal)}</strong></div>
      </div>
    </section>

    <section class="m-section">
      <div class="m-card">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px">
          <span class="m-section-head" style="padding:0">${esc(t("mob.invest_trend"))}</span>
          <strong class="num" style="font-size:13.5px;color:${Number(w?.unrealized_pnl ?? inv?.summary?.total_pnl ?? 0) >= 0 ? "var(--m-good)" : "var(--m-danger)"}">${fmtMoney(shownTotal)}</strong>
        </div>
        ${filters.length > 1 ? `<div class="m-chip-row">${filters.map(f => `<button type="button" class="m-inv-chip ${activeFilter === f ? "active" : ""}" data-m-inv-filter="${esc(f)}">${esc(f === "all" ? t("mob.filter_all_inv") : f)}</button>`).join("")}</div>` : ""}
        ${curveSvg}
        ${shownPositions.length ? `<div>${shownPositions.map(p => {
          const val = Number(p.value_base ?? p.latest_value ?? p.market_value ?? 0);
          const pnl = Number(p.unrealized_pnl_base ?? p.pnl_base ?? p.unrealized_pnl ?? 0);
          const pnlPct = Number(p.unrealized_pnl_pct ?? p.pnl_pct ?? 0);
          return `<div class="m-pos-row">
            <div class="m-pos-l">
              <b>${esc(p.symbol || p.name)}</b>
              <small>${fmtQty(p.quantity)} sh · ${esc(p.asset_class || "Stock")}${p.account_name ? ` · ${esc(p.account_name)}` : ""}</small>
            </div>
            <div class="m-pos-r">
              <b>${fmtMoney(val)}</b>
              <small class="${pnl >= 0 ? "up" : "dn"}">${p.avg_cost === 0 ? "–" : `${fmtMoney(pnl, true)} (${pnlPct >= 0 ? "+" : ""}${pnlPct.toFixed(1)}%)`}</small>
            </div>
          </div>`;
        }).join("")}</div>` : `<div class="m-empty" style="padding:18px 10px">${esc(t("mob.no_holdings"))}</div>`}
      </div>
    </section>

    <section class="m-section">
      <div class="m-section-head">
        <span>${esc(t("mob.accounts_loans"))} (${mState.accounts.length})</span>
        <button type="button" class="text-link" id="m-add-acct-btn">+ ${esc(t("mob.add_account"))}</button>
      </div>
      ${mState.accounts.length ? `
        <div class="m-acct-grid">
          ${mState.accounts.map(a => {
            const isBank = a.provider !== "manual";
            const paused = Boolean(a.sync_paused);
            const canDelete = !isBank && Number(a.tx_count || 0) === 0;
            return `<div class="m-acct-item">
              <div class="m-acct-item-l">
                <b>${esc(a.name)}</b>
                <small><i class="m-cat-dot" style="background:${isBank ? (paused ? "var(--m-warn)" : "var(--m-good)") : "var(--m-ink-3)"}"></i>${esc(isBank ? (paused ? t("mob.paused") : t("mob.acct_synced")) : t("mob.acct_manual"))} · ${esc(t("mob.acct_txs", { n: a.tx_count || 0 }))}</small>
              </div>
              <div class="m-acct-item-r">
                <b>${fmtMoney(a.balance || 0, false, a.currency)}</b>
                ${isBank && paired ? `<div style="display:flex;gap:4px">
                  <button type="button" class="m-btn sm" data-m-acct-pause="${esc(a.id)}" data-paused="${paused ? "1" : "0"}">${esc(paused ? t("mob.resume_sync") : t("mob.pause_sync"))}</button>
                  <button type="button" class="m-btn sm primary" data-m-acct-sync="${esc(a.id)}">${esc(t("mob.sync_one"))}</button>
                </div>` : (canDelete ? `<button type="button" class="m-btn sm danger" data-m-acct-del="${esc(a.id)}">${esc(t("mob.delete_account"))}</button>` : "")}
              </div>
            </div>`;
          }).join("")}
        </div>
      ` : `
        <div class="m-card m-empty" style="display:grid;gap:10px">
          <strong>${esc(t("mob.no_accts_title"))}</strong>
          <div>${esc(t("mob.no_accts_sub"))}</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-top:4px">
            <button type="button" class="m-btn primary sm" id="m-empty-create-acct">${esc(t("mob.add_account"))}</button>
            <button type="button" class="m-btn sm" id="m-empty-sync-acct">${esc(paired ? t("mob.sync_now") : t("mob.pair_manage"))}</button>
          </div>
        </div>
      `}
    </section>

    <section class="m-section">
      <details class="m-card m-details-card" ${loanItems.some(r => r.status !== "repaid") ? "open" : ""}>
        <summary>
          <span>${esc(t("mob.seg_loans"))} (${loanItems.length})</span>
          <span style="display:inline-flex;align-items:center;gap:6px;font-variant-numeric:tabular-nums;color:${openLoanTotal > 0 ? "var(--m-warn)" : "var(--m-ink-2)"}">${openLoanTotal > 0 ? esc(t("mob.rec_open_sum", { amt: fmtMoney(openLoanTotal) })) : fmtMoney(0)} ${ICONS.chevDown}</span>
        </summary>
        <div style="margin-top:10px;display:grid;gap:8px">
          <div style="display:flex;align-items:center;justify-content:space-between;gap:8px">
            <div class="m-note-banner" style="flex:1;padding:7px 10px;font-size:11.5px">${esc(t("mob.loans_note"))}</div>
            ${paired ? `<button type="button" class="m-btn sm primary" id="m-add-rec-btn">+ ${esc(t("mob.rec_add"))}</button>` : ""}
          </div>
          ${loanItems.length ? `<div class="m-card-list" style="background:var(--m-bg)">${loanItems.map(r => {
            const repaid = r.status === "repaid";
            return `<button type="button" class="m-row" data-m-rec-id="${r.id}">
              <div class="m-row-main">
                <div class="m-row-title">${esc(r.borrower_name || "Loan")}</div>
                <div class="m-row-sub">${esc(r.lent_date || "")}${r.note ? ` · ${esc(r.note)}` : ""} · <span class="m-badge ${repaid ? "ok" : "pending"}">${esc(repaid ? t("mob.repaid_badge") : t("mob.loan_badge"))}</span></div>
              </div>
              <div class="m-row-end" style="display:inline-flex;align-items:center;gap:6px"><div class="m-amt">${fmtMoney(r.amount || 0, false, r.currency)}</div>${ICONS.chev}</div>
            </button>`;
          }).join("")}</div>` : `<div class="m-empty" style="padding:12px">${esc(t("mob.no_loans"))}</div>`}
        </div>
      </details>
    </section>
  `;
}

const BROKERS = [["etoro", "eToro"], ["trading212", "Trading 212"], ["okx", "OKX"], ["bitvavo", "Bitvavo"]];

/* ============ TAB 4: ME (Ergonomic Profile/Sync Hub, Tools Grid & Grouped Inset Prefs) ============ */
function renderMoreTab() {
  const s = mState.summary;
  const paired = Boolean(s.paired_url);
  const intg = mState.cache.integrations || {};
  const eb = intg.enable_banking || {};
  const pref = getThemePref();
  const lang = getLang();
  const langLabel = LANG_OPTIONS.find(o => o.id === lang)?.label || lang;
  const conflicts = mState.conflicts || [];
  const pending = Number(s.pending_uploads || 0);
  const liveTxs = mState.txs.filter(x => !x.is_hidden).length;
  const recCount = mState.txs.filter(x => x.is_recurring && !x.is_hidden).length;
  const connActiveCount = (eb.configured ? 1 : 0) + BROKERS.filter(([id]) => intg[id]?.configured).length;

  return `
    <section class="m-me-hero">
      <div class="m-me-id">
        <div class="m-me-id-l">
          <span class="m-me-avatar" aria-hidden="true">
            <svg viewBox="0 0 64 64" fill="none"><rect width="64" height="64" rx="16" fill="#f2ece1"/><path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="4" stroke-linejoin="round" stroke-linecap="round"/><path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="4" stroke-linecap="round"/><path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="4" stroke-linecap="round"/></svg>
          </span>
          <div style="min-width:0;flex:1">
            <div class="m-me-name">${esc(getBrandName())}</div>
            <div class="m-me-meta">${esc(paired ? `${s.paired_host || s.paired_url} · ${shortTime(s.last_sync_at)}` : t("mob.not_paired_sub"))}</div>
          </div>
        </div>
      </div>
      <div class="m-me-stats">
        <div class="m-me-stat"><b>${liveTxs}</b><small>${esc(t("mob.stat_txs"))}</small></div>
        <div class="m-me-stat"><b>${mState.accounts.length}</b><small>${esc(t("mob.stat_accts"))}</small></div>
        <div class="m-me-stat">
          <b class="${conflicts.length ? "bad" : (pending > 0 ? "warn" : "")}">${conflicts.length || pending}</b>
          <small>${esc(conflicts.length ? t("mob.stat_conflicts") : t("mob.stat_pending"))}</small>
        </div>
      </div>
      ${paired
        ? `<button type="button" class="m-btn primary" id="m-sync-now-btn" ${mState.syncing ? "disabled" : ""}>${esc(mState.syncing ? t("mob.syncing") : t("mob.sync_desktop_btn"))}</button>`
        : `<button type="button" class="m-btn primary" id="m-me-pair-cta">${ICONS.qr}<span>${esc(t("mob.scan_qr"))}</span></button>`}
    </section>

    ${conflicts.length ? `
    <section class="m-section">
      <div class="m-section-head"><span style="color:var(--m-danger)">${esc(t("mob.conflicts_title"))} (${conflicts.length})</span></div>
      <div class="m-card-list">${conflicts.map(c => {
        const merch = c.local_snapshot?.merchant_name || c.remote_snapshot?.merchant_name || "Transaction";
        return `<button type="button" class="m-row" data-m-conflict="${c.id}">
          <span class="m-ico-sq" style="background:var(--m-danger-soft);color:var(--m-danger)">!</span>
          <div class="m-row-main"><div class="m-row-title">${esc(merch)}</div><div class="m-row-sub">${esc(c.conflict_kind)}</div></div>
          ${ICONS.chev}
        </button>`;
      }).join("")}</div>
    </section>` : ""}

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.shortcuts"))}</span></div>
      <div class="m-me-grid">
        <button type="button" class="m-me-tile" id="m-me-all-bills">
          <span class="m-me-tile-ico" style="background:var(--m-accent-soft);color:var(--m-accent)">${ICONS.list}</span>
          <b>${esc(t("mob.all_bills"))}</b>
          <small>${esc(t("mob.tx_count_n", { n: liveTxs }))}</small>
        </button>
        <button type="button" class="m-me-tile" id="m-me-budget">
          <span class="m-me-tile-ico" style="background:var(--m-good-soft);color:var(--m-good)">${ICONS.plan}</span>
          <b>${esc(t("mob.budget_short"))}</b>
          <small>${esc(mState.month || "")}</small>
        </button>
        <button type="button" class="m-me-tile" id="m-me-recurring">
          <span class="m-me-tile-ico" style="background:var(--m-warn-soft);color:var(--m-warn)">${ICONS.sync}</span>
          <b>${esc(t("mob.recurring_title"))}</b>
          <small>${esc(t("mob.tx_count_n", { n: recCount }))}</small>
        </button>
      </div>
    </section>

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.data_and_sync"))}</span></div>
      <div class="m-card-list">
        <div class="m-row" id="m-me-conn-row" style="cursor:pointer">
          <span class="m-ico-sq" style="background:var(--m-good-soft);color:var(--m-good)">${ICONS.wealth}</span>
          <div class="m-row-main">
            <div class="m-row-title">${esc(t("mob.conn_short"))}</div>
            <div class="m-row-sub">${esc(paired ? `Enable Banking · ${BROKERS.map(b => b[1]).join(" · ")} (${connActiveCount}/${BROKERS.length + 1})` : t("mob.pair_first_conn"))}</div>
          </div>
          ${paired ? `<button type="button" class="m-btn sm primary" id="m-sync-conn-btn" ${mState.syncingConn ? "disabled" : ""}>${esc(mState.syncingConn ? t("mob.syncing") : t("mob.sync_online_btn"))}</button>` : ICONS.chev}
        </div>
        <button type="button" class="m-row" id="m-me-pair-row">
          <span class="m-ico-sq" style="background:var(--m-accent-soft);color:var(--m-accent)">${ICONS.qr}</span>
          <div class="m-row-main">
            <div class="m-row-title">${esc(t("mob.paired_desktop"))}</div>
            <div class="m-row-sub">${esc(paired ? (s.paired_host || s.paired_url) : t("mob.not_paired"))}</div>
          </div>
          <span class="m-me-row-end">
            ${paired && s.paired_cert_fp ? `<span class="m-badge ok">${esc(t("mob.pin_verified"))}</span>` : ""}
            ${ICONS.chev}
          </span>
        </button>
      </div>
    </section>

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.prefs"))}</span></div>
      <div class="m-card-list">
        <label class="m-toggle-switch" style="padding:10px 14px">
          <span style="display:inline-flex;align-items:center;gap:10px;font-weight:550">
            <span class="m-ico-sq" style="width:32px;height:32px;border-radius:9px;background:var(--m-surface);color:var(--m-ink-2)">${isHiddenAmounts() ? ICONS.eyeOff : ICONS.eye}</span>
            <span>${esc(t("mob.hide_amounts"))}</span>
          </span>
          <span class="m-switch"><input type="checkbox" id="m-privacy-switch" ${isHiddenAmounts() ? "checked" : ""}><span></span></span>
        </label>
        <label class="m-toggle-switch" style="padding:10px 14px">
          <span style="display:inline-flex;align-items:center;gap:10px;font-weight:550">
            <span class="m-ico-sq" style="width:32px;height:32px;border-radius:9px;background:var(--m-accent-soft);color:var(--m-accent)"><svg viewBox="0 0 20 20" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><rect x="4" y="9" width="12" height="8" rx="2.2"/><path d="M6.8 9V6.8a3.2 3.2 0 1 1 6.4 0V9"/></svg></span>
            <span style="display:grid"><span>${esc(t("mob.app_lock"))}</span><small style="font-size:11px;color:var(--m-ink-3);font-weight:450">${esc(t("mob.app_lock_sub"))}</small></span>
          </span>
          <span class="m-switch"><input type="checkbox" id="m-applock-switch" ${isAppLockEnabled() ? "checked" : ""}><span></span></span>
        </label>
        <div class="m-row plain" style="justify-content:space-between;min-height:56px">
          <span style="display:inline-flex;align-items:center;gap:10px;font-weight:550;font-size:15px">
            <span class="m-ico-sq" style="width:32px;height:32px;border-radius:9px;background:var(--m-surface);color:var(--m-ink-2)">${resolveTheme() === "dark" ? ICONS.moon : ICONS.sun}</span>
            <span>${esc(t("mob.appearance"))}</span>
          </span>
          <div class="m-theme-mini">
            ${["system", "light", "dark"].map(k => `<button type="button" class="${pref === k ? "active" : ""}" data-m-theme="${k}">${esc(t(`mob.theme_${k}`))}</button>`).join("")}
          </div>
        </div>
        <button type="button" class="m-row" id="m-me-lang-row">
          <span class="m-ico-sq" style="width:32px;height:32px;border-radius:9px;background:var(--m-surface);color:var(--m-ink-2);font-size:12px;font-weight:700">${esc(lang.toUpperCase())}</span>
          <div class="m-row-main"><div class="m-row-title" style="font-size:15px">${esc(t("mob.language"))}</div></div>
          <span class="m-me-row-end"><span>${esc(langLabel)}</span>${ICONS.chev}</span>
        </button>
      </div>
    </section>

    <div class="m-me-foot">
      <div>${esc(getBrandName())} · v0.3.0</div>
      <div>${esc(t("mob.local_first_note"))}</div>
    </div>
  `;
}

function openConnectionsSheet() {
  const paired = Boolean(mState.summary.paired_url);
  const intg = mState.cache.integrations || {};
  const eb = intg.enable_banking || {};
  openMobileSheet(
    t("mob.conn_short"),
    paired ? `
      <div class="m-card-list">
        <div class="m-row plain"><div class="m-row-main"><div class="m-row-title">Enable Banking</div><div class="m-row-sub">Open Banking PSD2</div></div><span class="m-badge ${eb.configured ? "ok" : "muted"}">${esc(eb.configured ? t("mob.connected") : t("mob.not_configured"))}</span></div>
        ${BROKERS.map(([id, name]) => [name, intg[id] || {}]).map(([name, c]) => `<div class="m-row plain"><div class="m-row-main"><div class="m-row-title">${name}</div><div class="m-row-sub">Broker & Portfolio</div></div><span class="m-badge ${c.configured ? "ok" : "muted"}">${esc(c.configured ? t("mob.connected") : t("mob.not_configured"))}</span></div>`).join("")}
      </div>
    ` : `<div class="m-note-banner">${esc(t("mob.pair_first_conn"))}</div>`,
    paired ? `<button type="button" class="m-btn primary" id="m-sheet-sync-conn">${esc(t("mob.sync_connections"))}</button>` : `<button type="button" class="m-btn primary" id="m-sheet-go-pair">${esc(t("mob.pair_manage"))}</button>`,
    () => {
      const sc = document.getElementById("m-sheet-sync-conn");
      if (sc) sc.onclick = async () => { closeMobileSheet(); await syncDesktopConnections(); };
      const gp = document.getElementById("m-sheet-go-pair");
      if (gp) gp.onclick = openPairingSheet;
    }
  );
}

function openPairingSheet() {
  const s = mState.summary;
  const paired = Boolean(s.paired_url);
  openMobileSheet(
    t("mob.pair_manage"),
    `
      <div class="m-card" style="background:var(--m-bg);display:grid;gap:6px">
        <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
          <strong style="font-size:15px">${esc(paired ? (s.paired_host || s.paired_url) : t("mob.not_paired"))}</strong>
          ${paired && s.paired_cert_fp ? `<span class="m-badge ok">${esc(t("mob.pin_verified"))}</span>` : ""}
        </div>
        <div class="m-sub" style="margin:0">${esc(paired ? `${t("mob.last_sync")}: ${shortTime(s.last_sync_at)}` : t("mob.not_paired_sub"))}</div>
        ${s.paired_username ? `<div class="m-sub" style="margin:0;color:var(--m-accent);font-weight:600">${esc(t("mob.bound_account", { user: s.paired_username }))}</div>` : ""}
        ${paired && s.paired_cert_fp ? `<div class="m-fp">SHA-256: ${esc(s.paired_cert_fp.slice(0, 24))}…</div>` : ""}
      </div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px">
        <button type="button" class="m-btn" id="m-sheet-qr-btn">${ICONS.qr}<span>${esc(t("mob.scan_qr"))}</span></button>
        <button type="button" class="m-btn" id="m-sheet-scan-btn">${esc(mState.scanning ? t("mob.scanning") : t("mob.scan_wifi"))}</button>
      </div>
      <div id="m-sheet-scan-res">${mState.discovered.length ? `<div class="m-card-list">${mState.discovered.map((srv, i) => `
        <button type="button" class="m-row plain" data-m-pick-srv="${i}">
          <div class="m-row-main"><div class="m-row-title">${esc(srv.instance_name || srv.host)}</div><div class="m-row-sub">${esc(srv.url)}</div></div>
          ${ICONS.chev}
        </button>`).join("")}</div>` : (mState.scanDiag ? `<div class="m-fp">${esc(mState.scanDiag)}</div>` : "")}</div>
      <details>
        <summary style="cursor:pointer;font-size:13px;font-weight:600;color:var(--m-ink-2);padding:6px 0">${esc(t("mob.pair_manual"))}</summary>
        <form id="m-sheet-pair-form" style="display:grid;gap:10px;margin-top:8px">
          <input class="m-input" name="url" type="url" placeholder="https://192.168.1.20:17421" value="${esc(s.paired_url)}" required>
          <input class="m-input" name="pin" type="text" placeholder="${esc(t("mob.pin_ph"))}" value="${esc(s.paired_cert_fp)}">
          <button class="m-btn primary" type="submit">${esc(t("mob.pair_save"))}</button>
        </form>
      </details>
    `,
    paired ? `<button type="button" class="m-btn danger" id="m-sheet-disconnect-btn">${esc(t("mob.disconnect"))}</button>` : "",
    sheet => {
      document.getElementById("m-sheet-qr-btn").onclick = openQrScannerSheet;
      document.getElementById("m-sheet-scan-btn").onclick = async () => {
        const btn = document.getElementById("m-sheet-scan-btn");
        btn.disabled = true; btn.textContent = t("mob.scanning");
        let list = [], diag = "";
        try {
          const rep = await invoke("mobile_probe_lan", { port: 17421 });
          if (rep && Array.isArray(rep.servers)) { list = rep.servers; diag = `IP ${rep.local_ip || "?"} · open: ${(rep.open_hosts || []).join(",") || "none"}${(rep.errors || []).length ? ` · ${rep.errors[0]}` : ""}`; }
        } catch (e) { diag = String(e); }
        if (!list.length) { const mdns = await invoke("discover_lan_servers").catch(() => []); if (Array.isArray(mdns) && mdns.length) list = mdns; }
        mState.discovered = list; mState.scanDiag = list.length ? "" : diag;
        openPairingSheet();
      };
      sheet.querySelectorAll("[data-m-pick-srv]").forEach(btn => {
        btn.onclick = async () => {
          const srv = mState.discovered[Number(btn.dataset.mPickSrv)]; if (!srv) return;
          await invoke("mobile_set_config", { key: "paired_url", value: srv.url || "" });
          await invoke("mobile_set_config", { key: "paired_cert_fp", value: srv.tls_cert_fingerprint || "" });
          await invoke("mobile_set_config", { key: "paired_host", value: srv.host || srv.url || "" });
          closeMobileSheet(); await refreshMobileData(); renderMobileApp(); await runDesktopSync();
        };
      });
      document.getElementById("m-sheet-pair-form").onsubmit = async e => {
        e.preventDefault();
        const url = e.target.url.value.trim().replace(/\/+$/, ""), pin = e.target.pin.value.trim();
        let host = url; try { host = new URL(url).host; } catch {}
        await invoke("mobile_set_config", { key: "paired_url", value: url });
        await invoke("mobile_set_config", { key: "paired_cert_fp", value: pin });
        await invoke("mobile_set_config", { key: "paired_host", value: host });
        closeMobileSheet(); await refreshMobileData(); renderMobileApp(); await runDesktopSync();
      };
      const db = document.getElementById("m-sheet-disconnect-btn");
      if (db) db.onclick = async () => {
        const keys = ["paired_url", "paired_token", "paired_session_token", "paired_cert_fp", "paired_host"];
        // Only unlock account binding if this phone has no local transactions yet.
        if (Number(mState.summary.total_transactions || 0) === 0) {
          keys.push("paired_username", "paired_vault_fp");
        }
        for (const k of keys) {
          await invoke("mobile_set_config", { key: k, value: "" });
        }
        closeMobileSheet(); await refreshMobileData(); renderMobileApp(); mToast(t("mob.disconnect_confirm"));
      };
    }
  );
}

function openLanguageSheet() {
  const cur = getLang();
  openMobileSheet(
    t("mob.language"),
    `<div class="m-card-list" style="background:var(--m-bg)">${LANG_OPTIONS.map(o => `
      <button type="button" class="m-lang-opt ${o.id === cur ? "active" : ""}" data-m-pick-lang="${esc(o.id)}">
        <span>${esc(o.label)}</span>
        ${o.id === cur ? `<span>✓</span>` : ""}
      </button>`).join("")}</div>`,
    "",
    sheet => {
      sheet.querySelectorAll("[data-m-pick-lang]").forEach(btn => {
        btn.onclick = () => { setLang(btn.dataset.mPickLang); closeMobileSheet(); renderMobileApp(); };
      });
    }
  );
}

function renderTopBar() {
  const eff = resolveTheme();
  if (mState.tab === "activity") {
    return `<header class="m-topbar-v3">
      <button type="button" class="m-back-btn" id="m-back-btn">${ICONS.chevL}<span>${esc(t("mob.back"))}</span></button>
      <h1 class="m-topbar-title" style="font-size:17px">${esc(t("mob.all_bills"))}</h1>
      ${renderStatusPill()}
    </header>`;
  }
  if (mState.tab === "charts") {
    return `<header class="m-topbar-v3">
      ${renderCycleBar()}
      <div class="m-range-seg" role="group" aria-label="Range">
        ${["1m", "3m", "6m", "1y"].map(r => `<button type="button" class="${mState.chartRange === r ? "active" : ""}" data-m-chart-range="${r}">${r.toUpperCase()}</button>`).join("")}
      </div>
    </header>`;
  }
  if (mState.tab === "wealth") {
    return `<header class="m-topbar-v3">
      <h1 class="m-topbar-title">${esc(t("mob.tab_wealth"))}</h1>
      <div style="display:flex;align-items:center;gap:6px">
        <div class="m-range-seg" role="group" aria-label="Range">
          ${["1m", "3m", "6m", "1y"].map(r => `<button type="button" class="${mState.invRange === r ? "active" : ""}" data-m-inv-range="${r}">${r.toUpperCase()}</button>`).join("")}
        </div>
        <button type="button" class="m-icon-btn" style="width:36px;height:36px" id="m-btn-privacy" aria-pressed="${isHiddenAmounts() ? "true" : "false"}" aria-label="${esc(t("mob.hide_amounts"))}">${isHiddenAmounts() ? ICONS.eyeOff : ICONS.eye}</button>
      </div>
    </header>`;
  }
  if (mState.tab === "more") {
    return `<header class="m-topbar-v3">
      <h1 class="m-topbar-title">${esc(t("mob.tab_more"))}</h1>
      <div style="display:flex;align-items:center;gap:4px">
        ${renderStatusPill()}
        <button type="button" class="m-icon-btn" style="width:36px;height:36px" id="m-btn-theme" aria-label="${esc(t("mob.appearance"))}">${eff === "dark" ? ICONS.sun : ICONS.moon}</button>
      </div>
    </header>`;
  }
  // Overview minimal top bar
  return `<header class="m-topbar-v3">
    ${renderCycleBar()}
    <div style="display:flex;align-items:center;gap:6px">
      ${renderStatusPill()}
      <button type="button" class="m-icon-btn" style="width:36px;height:36px" id="m-btn-privacy" aria-pressed="${isHiddenAmounts() ? "true" : "false"}" aria-label="${esc(t("mob.hide_amounts"))}">${isHiddenAmounts() ? ICONS.eyeOff : ICONS.eye}</button>
    </div>
  </header>`;
}

function renderMobileApp() {
  const root = document.getElementById("mobile-shell");
  if (!root) return;
  const badge = Number(mState.summary.pending_conflicts || 0) || Number(mState.summary.pending_uploads || 0) || 0;
  const body = mState.tab === "activity" ? renderActivityTab()
    : (mState.tab === "charts" ? renderChartsTab()
    : (mState.tab === "wealth" ? renderWealthTab()
    : (mState.tab === "more" ? renderMoreTab()
    : renderOverviewTab())));

  const navTab = mState.tab === "activity" ? mState.prevTab : mState.tab;
  root.innerHTML = `
    ${renderTopBar()}
    <main class="m-main">${body}</main>
    <nav class="m-tabbar" aria-label="Navigation">
      <button type="button" class="m-tab ${navTab === "overview" ? "active" : ""}" data-m-tab="overview" aria-current="${navTab === "overview" ? "page" : "false"}">
        ${navTab === "overview" ? ICONS.homeAct : ICONS.home}<span>${esc(t("mob.tab_overview"))}</span>
      </button>
      <button type="button" class="m-tab ${navTab === "charts" ? "active" : ""}" data-m-tab="charts" aria-current="${navTab === "charts" ? "page" : "false"}">
        ${navTab === "charts" ? ICONS.chartsAct : ICONS.charts}<span>${esc(t("mob.tab_charts"))}</span>
      </button>
      <div class="m-tab-fab-slot">
        <button type="button" class="m-fab-center" id="m-fab-add" aria-label="${esc(t("mob.new_tx"))}">${ICONS.plus}</button>
      </div>
      <button type="button" class="m-tab ${navTab === "wealth" ? "active" : ""}" data-m-tab="wealth" aria-current="${navTab === "wealth" ? "page" : "false"}">
        ${navTab === "wealth" ? ICONS.wealthAct : ICONS.wealth}<span>${esc(t("mob.tab_wealth"))}</span>
      </button>
      <button type="button" class="m-tab ${navTab === "more" ? "active" : ""}" data-m-tab="more" aria-current="${navTab === "more" ? "page" : "false"}">
        ${navTab === "more" ? ICONS.meAct : ICONS.me}<span>${esc(t("mob.tab_more"))}</span>${badge ? `<span class="m-tab-badge">${badge}</span>` : ""}
      </button>
    </nav>
    <div class="m-scrim" id="m-scrim"></div>
    <section class="m-sheet" id="m-sheet" role="dialog" aria-modal="true" aria-hidden="true"></section>
    <div class="m-lock-overlay" id="m-lock-screen" ${mState.appLocked ? "" : "hidden"}>
      <span class="m-lock-logo" aria-hidden="true">
        <svg viewBox="0 0 64 64" fill="none"><rect width="64" height="64" rx="16" fill="#f2ece1"/><path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="3.8" stroke-linejoin="round" stroke-linecap="round"/><path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/><path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/></svg>
      </span>
      <h2>${esc(getBrandName())}</h2>
      <p>${esc(t("mob.app_lock_locked"))}</p>
      <button type="button" class="m-lock-btn" id="m-unlock-bio-btn">${esc(t("mob.app_lock_unlock"))}</button>
    </div>
  `;
  bindMobileEvents(root);
}

/* ============ DETAIL SHEETS (Budget, Recurring, Category/Merchant Drilldown) ============ */
function openBudgetSheet() {
  const d = mState.dashboard || {};
  const spentMap = Object.fromEntries((d.categories || []).map(c => [c.id, Number(c.spent || 0)]));
  const rows = mState.categories.filter(c => c.id !== "income" && c.id !== "transfer");
  openMobileSheet(
    t("mob.cat_budget_overview"),
    rows.length ? `<div class="m-card-list">${rows.map(c => {
      const sp = spentMap[c.id] || 0;
      const b = Number(c.monthly_budget || 0);
      const pct = b > 0 ? Math.min(100, (sp / b) * 100) : (sp > 0 ? 100 : 0);
      const over = b > 0 && sp > b;
      return `<div class="m-prog-row">
        <div class="m-prog-top">
          <strong style="display:flex;align-items:center;gap:7px"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i>${esc(c.name)}</strong>
          <span class="m-prog-meta">${fmtMoney(sp)}${b > 0 ? ` / ${fmtMoney(b)}` : ""}</span>
        </div>
        <div class="m-bar"><i style="width:${pct}%;background:${over ? "var(--m-danger)" : esc(c.color || "#3b82f6")}"></i></div>
      </div>`;
    }).join("")}</div>` : `<div class="m-empty">${esc(t("mob.empty_tx"))}</div>`
  );
}

function openRecurringSheet() {
  const rec = mState.txs.filter(x => x.is_recurring && !x.is_hidden);
  openMobileSheet(
    t("mob.recurring_title"),
    rec.length ? `<div class="m-card-list">${rec.map(renderTxRow).join("")}</div>` : `<div class="m-empty">${esc(t("mob.no_recurring"))}</div>`,
    "",
    sheet => {
      sheet.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
        btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
      });
    }
  );
}

function openCategoryTxSheet(catId) {
  const cat = catInfo(catId);
  const rows = mState.txs.filter(x => !x.is_hidden && !x.is_transfer && Number(x.amount) < 0 && (x.category_id || "other") === catId);
  const total = rows.reduce((s, x) => s + Math.abs(Number(x.amount || 0)), 0);
  openMobileSheet(
    `${cat.name}`,
    `<div class="m-kpi-row"><div class="m-kpi-box"><small>${esc(t("mob.spent"))}</small><strong>${fmtMoney(total)}</strong></div><div class="m-kpi-box"><small>${esc(t("mob.local_txs"))}</small><strong>${rows.length}</strong></div></div>
     ${rows.length ? `<div class="m-card-list">${rows.slice(0, 60).map(renderTxRow).join("")}</div>` : `<div class="m-empty">${esc(t("mob.no_cat_tx"))}</div>`}`,
    "",
    sheet => {
      sheet.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
        btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
      });
    }
  );
}

function openMerchantTxSheet(merchantName) {
  const key = String(merchantName || "").toLowerCase();
  const rows = mState.txs.filter(x => !x.is_hidden && String(x.merchant_name || "").toLowerCase() === key);
  const total = rows.reduce((s, x) => s + Math.abs(Number(x.amount || 0)), 0);
  openMobileSheet(
    merchantName,
    `<div class="m-kpi-row"><div class="m-kpi-box"><small>${esc(t("mob.spent"))}</small><strong>${fmtMoney(total)}</strong></div><div class="m-kpi-box"><small>${esc(t("mob.local_txs"))}</small><strong>${rows.length}</strong></div></div>
     ${rows.length ? `<div class="m-card-list">${rows.slice(0, 60).map(renderTxRow).join("")}</div>` : `<div class="m-empty">${esc(t("mob.empty_tx"))}</div>`}`,
    "",
    sheet => {
      sheet.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
        btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
      });
    }
  );
}

/* ============ BOTTOM SHEETS (Quick Add, Edit, Login, QR, Conflict, Account) ============ */
let qrStream = null, qrScanTimer = null;
function stopQrScanner() {
  if (qrScanTimer) { clearInterval(qrScanTimer); qrScanTimer = null; }
  if (qrStream) { try { qrStream.getTracks().forEach(tr => tr.stop()); } catch {} qrStream = null; }
}
function closeMobileSheet() {
  stopQrScanner();
  const s = document.getElementById("m-sheet"), sc = document.getElementById("m-scrim");
  if (!s || !sc) return;
  sc.classList.remove("open"); s.classList.remove("open"); s.setAttribute("aria-hidden", "true"); s.style.transform = ""; mState.sheetOpen = false;
}
function openMobileSheet(title, bodyHtml, footHtml = "", onBind = null) {
  const s = document.getElementById("m-sheet"), sc = document.getElementById("m-scrim");
  if (!s || !sc) return;
  s.innerHTML = `<div class="m-grabber-zone" id="m-grabber"><span class="m-grabber"></span></div>
    <div class="m-sheet-head"><button type="button" class="m-sheet-cancel" id="m-sheet-cancel">${esc(t("drawer.cancel"))}</button><h2>${esc(title)}</h2><span></span></div>
    <div class="m-sheet-body">${bodyHtml}</div>${footHtml ? `<div class="m-sheet-foot">${footHtml}</div>` : ""}`;
  requestAnimationFrame(() => { sc.classList.add("open"); s.classList.add("open"); s.setAttribute("aria-hidden", "false"); });
  mState.sheetOpen = true;
  sc.onclick = closeMobileSheet;
  document.getElementById("m-sheet-cancel").onclick = closeMobileSheet;
  const g = document.getElementById("m-grabber");
  let sy = 0, dy = 0;
  g.addEventListener("touchstart", e => { sy = e.touches[0].clientY; dy = 0; s.style.transition = "none"; }, { passive: true });
  g.addEventListener("touchmove", e => { dy = Math.max(0, e.touches[0].clientY - sy); s.style.transform = `translateY(${dy}px)`; }, { passive: true });
  g.addEventListener("touchend", () => { s.style.transition = ""; if (dy > 90) closeMobileSheet(); else s.style.transform = ""; });
  if (onBind) onBind(s);
}

function openNoAccountSheet() {
  openMobileSheet(
    t("mob.no_accts_title"),
    `<div class="m-note-banner warn">${esc(t("mob.no_accts_sub"))}</div>`,
    `<button type="button" class="m-btn primary" id="m-noacct-create">${esc(t("mob.add_account"))}</button>`,
    () => {
      document.getElementById("m-noacct-create").onclick = openNewAccountSheet;
    }
  );
}

function openTxSheet(existing = null) {
  const isEdit = Boolean(existing);
  const manualAccts = mState.accounts.filter(a => a.provider === "manual");
  if (!isEdit && manualAccts.length === 0) {
    return openNoAccountSheet();
  }
  const isAutoSynced = isEdit && !String(existing.external_id || "").startsWith("manual-");
  let signMode = isEdit && Number(existing.amount) > 0 ? "income" : "expense";
  let pickedCat = existing?.category_id || "other";
  const absVal = isEdit ? Math.abs(Number(existing.amount || 0)).toFixed(2) : "";
  const accts = manualAccts;
  const cats = mState.categories.length ? mState.categories : [{ id: "other", name: "Uncategorized", color: "#64748b" }];

  openMobileSheet(
    isEdit ? t("mob.edit_tx") : t("mob.new_tx"),
    `
      ${isAutoSynced ? "" : `<div class="m-seg" style="margin-bottom:4px">
        <button type="button" data-tx-sign="expense" class="${signMode === "expense" ? "active" : ""}">${esc(t("mob.expense"))}</button>
        <button type="button" data-tx-sign="income" class="${signMode === "income" ? "active" : ""}">${esc(t("mob.income"))}</button>
      </div>`}
      <input class="m-amount-hero" id="m-tx-amt" type="text" inputmode="decimal" placeholder="0.00" value="${esc(absVal)}" ${isAutoSynced ? "readonly disabled style=\"opacity:0.75\"" : ""} aria-label="${esc(t("mob.amount"))}">
      ${isAutoSynced ? `<div class="m-note-banner warn">${esc(t("mob.synced_amt_locked"))}</div>` : ""}
      <form id="m-tx-form" style="display:grid;gap:12px">
        <label class="m-field">${esc(t("mob.merchant"))}
          <input class="m-input" name="merchant" placeholder="${esc(t("mob.merchant_ph"))}" value="${esc(existing?.merchant_name || "")}" ${isEdit ? "readonly" : "required"}>
        </label>
        <div class="m-field"><span>${esc(t("mob.category"))}</span>
          <div class="m-cat-grid" id="m-cat-grid">
            ${cats.slice(0, 9).map(c => `<button type="button" class="m-cat-pill ${pickedCat === c.id ? "active" : ""}" data-pick-cat="${esc(c.id)}"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i><span>${esc(c.name)}</span></button>`).join("")}
          </div>
          <select class="m-select" name="category_id" id="m-cat-sel" style="margin-top:6px;${cats.length <= 9 ? "display:none" : ""}">
            ${cats.map(c => `<option value="${esc(c.id)}" ${pickedCat === c.id ? "selected" : ""}>${esc(c.name)}</option>`).join("")}
          </select>
        </div>
        <div style="display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:10px">
          <label class="m-field">${esc(t("mob.date"))}
            <input class="m-input" name="booked_at" type="date" value="${esc((existing?.booked_at || localIsoToday()).slice(0, 10))}" ${isAutoSynced ? "readonly disabled" : "required"}>
          </label>
          ${!isEdit ? `<label class="m-field">${esc(t("mob.account"))}
            <select class="m-select" name="account_id">${accts.map(a => `<option value="${esc(a.id)}">${esc(a.name)}</option>`).join("")}</select>
          </label>` : `<label class="m-field">${esc(t("mob.note"))}<input class="m-input" name="note" value="${esc(existing?.note || "")}" placeholder="${esc(t("mob.note_ph"))}"></label>`}
        </div>
        ${!isEdit ? `<label class="m-field">${esc(t("mob.note"))}<input class="m-input" name="note" placeholder="${esc(t("mob.note_ph"))}"></label>` : ""}
        <label class="m-toggle-switch" style="padding:2px">
          <span>${esc(t("mob.recurring"))}</span>
          <span class="m-switch"><input type="checkbox" name="is_recurring" ${existing?.is_recurring ? "checked" : ""}><span></span></span>
        </label>
      </form>
    `,
    `
      <button type="submit" form="m-tx-form" class="m-btn primary">${esc(isEdit ? t("mob.save_changes") : t("mob.save_offline"))}</button>
      ${isEdit && Number(existing.amount) < 0 ? `<button type="button" class="m-btn" id="m-tx-split-btn">${esc((lookupDesktopMeta(existing)?.splits?.length || 0) > 0 ? t("mob.split_edit_n", { n: lookupDesktopMeta(existing).splits.length }) : t("mob.split_bill"))}</button>` : ""}
      ${isEdit ? `<button type="button" class="m-btn" id="m-tx-hide-btn">${esc(existing.is_hidden ? t("mob.unhide_tx") : t("mob.hide_tx"))}</button>` : ""}
      ${isEdit ? `<button type="button" class="m-btn danger" id="m-tx-del-btn">${esc(t("mob.delete_tx"))}</button>` : ""}
    `,
    sheet => {
      sheet.querySelectorAll("[data-tx-sign]").forEach(btn => {
        btn.onclick = () => { signMode = btn.dataset.txSign; sheet.querySelectorAll("[data-tx-sign]").forEach(b => b.classList.toggle("active", b.dataset.txSign === signMode)); };
      });
      const sel = document.getElementById("m-cat-sel");
      sheet.querySelectorAll("[data-pick-cat]").forEach(btn => {
        btn.onclick = () => {
          pickedCat = btn.dataset.pickCat;
          if (sel) sel.value = pickedCat;
          sheet.querySelectorAll("[data-pick-cat]").forEach(b => b.classList.toggle("active", b.dataset.pickCat === pickedCat));
        };
      });
      if (sel) sel.onchange = () => {
        pickedCat = sel.value;
        sheet.querySelectorAll("[data-pick-cat]").forEach(b => b.classList.toggle("active", b.dataset.pickCat === pickedCat));
      };
      document.getElementById("m-tx-form").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        try {
          if (isEdit) {
            const patch = { category_id: f.category_id.value, note: f.note.value.trim(), is_recurring: f.is_recurring.checked };
            if (!isAutoSynced) {
              const rawAmt = Number(String(document.getElementById("m-tx-amt").value || "").replace(",", "."));
              if (!Number.isFinite(rawAmt) || rawAmt <= 0) return mToast(t("mob.amount"));
              patch.amount = signMode === "income" ? Math.abs(rawAmt) : -Math.abs(rawAmt);
              patch.booked_at = f.booked_at.value;
            }
            await invoke("mobile_update_tx", { syncId: existing.sync_id, patch });
          } else {
            const rawAmt = Number(String(document.getElementById("m-tx-amt").value || "").replace(",", "."));
            if (!Number.isFinite(rawAmt) || rawAmt <= 0) return mToast(t("mob.amount"));
            const signed = signMode === "income" ? Math.abs(rawAmt) : -Math.abs(rawAmt);
            const acct = acctInfo(f.account_id.value);
            await invoke("mobile_create_tx", { input: { account_id: f.account_id.value, booked_at: f.booked_at.value, merchant_name: f.merchant.value.trim(), note: f.note.value.trim(), amount: signed, currency: acct.currency || "EUR", category_id: f.category_id.value, is_recurring: f.is_recurring.checked } });
          }
          closeMobileSheet();
          await refreshMobileData();
          renderMobileApp();
          mToast(isEdit ? t("mob.save_changes") : t("mob.save_offline"));
        } catch (err) { mToast(String(err)); }
      };
      const spb = document.getElementById("m-tx-split-btn");
      if (spb && isEdit) spb.onclick = () => {
        const meta = lookupDesktopMeta(existing);
        if (!mState.summary.paired_url || !meta?.id) return mToast(t("mob.split_pair_req"));
        openSplitSheet(existing, meta);
      };
      const hb = document.getElementById("m-tx-hide-btn");
      if (hb && isEdit) hb.onclick = async () => {
        try { await invoke("mobile_update_tx", { syncId: existing.sync_id, patch: { is_hidden: !existing.is_hidden } }); closeMobileSheet(); await refreshMobileData(); renderMobileApp(); } catch (err) { mToast(String(err)); }
      };
      const db = document.getElementById("m-tx-del-btn");
      if (db && isEdit) db.onclick = async () => {
        try { await invoke("mobile_delete_tx", { syncId: existing.sync_id }); closeMobileSheet(); await refreshMobileData(); renderMobileApp(); } catch (err) { mToast(String(err)); }
      };
      if (!isAutoSynced) setTimeout(() => document.getElementById("m-tx-amt")?.focus(), 180);
    }
  );
}

function openSplitSheet(tx, meta) {
  const cats = mState.categories.length ? mState.categories : [{ id: "other", name: "Uncategorized", color: "#64748b" }];
  const parentAbs = Math.abs(Number(tx.amount || 0));
  const cur = tx.currency || "EUR";
  const sign = Number(tx.amount) < 0 ? -1 : 1;
  let rows = (meta?.splits && meta.splits.length)
    ? meta.splits.map(s => ({
      amount: Math.abs(Number(s.amount || 0)).toFixed(2),
      category_id: s.category_id || "other",
      note: s.note || "",
      is_loan: Boolean(s.is_loan),
      borrower_name: s.borrower_name || "",
    }))
    : [
      { amount: (parentAbs / 2).toFixed(2), category_id: tx.category_id || "other", note: "", is_loan: false, borrower_name: "" },
      { amount: (parentAbs - Number((parentAbs / 2).toFixed(2))).toFixed(2), category_id: "other", note: "", is_loan: true, borrower_name: "" },
    ];

  const calcRem = () => {
    const sum = rows.reduce((s, r) => s + (Number(String(r.amount || "").replace(",", ".")) || 0), 0);
    return parentAbs - sum;
  };

  const renderBody = () => {
    const rem = calcRem();
    const balanced = Math.abs(rem) < 0.01;
    openMobileSheet(
      t("mob.split_bill"),
      `
        <div class="m-split-sum">
          <span><strong>${esc(tx.merchant_name)}</strong> · ${fmtMoney(tx.amount, false, cur)}</span>
          <span class="m-badge ${balanced ? "ok" : "warn"}" id="m-sp-rem">${balanced ? esc(t("mob.split_balanced")) : esc(`${t("mob.split_remaining")}: ${fmtMoney(rem, true, cur)}`)}</span>
        </div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px">
          <button type="button" class="m-btn sm" id="m-sp-add">+ ${esc(t("mob.split_add_line"))}</button>
          <button type="button" class="m-btn sm" id="m-sp-even">${esc(t("mob.split_even"))}</button>
        </div>
        <div style="display:grid;gap:10px" id="m-sp-rows">
          ${rows.map((r, i) => `
            <div class="m-split-row" data-sp-idx="${i}">
              <div class="m-split-row-head">
                <span>#${i + 1}</span>
                ${rows.length > 1 ? `<button type="button" class="m-split-del" data-sp-del="${i}" aria-label="Remove">×</button>` : ""}
              </div>
              <div class="m-split-grid2">
                <input class="m-input" type="text" inputmode="decimal" data-sp-amt="${i}" value="${esc(r.amount)}" placeholder="0.00">
                <select class="m-select" data-sp-cat="${i}">${cats.map(c => `<option value="${esc(c.id)}" ${r.category_id === c.id ? "selected" : ""}>${esc(c.name)}</option>`).join("")}</select>
              </div>
              <input class="m-input" type="text" data-sp-note="${i}" value="${esc(r.note)}" placeholder="${esc(t("mob.note_ph"))}">
              <label class="m-toggle-switch" style="min-height:36px;padding:0 2px;font-size:13.5px">
                <span>${esc(t("mob.split_is_loan"))}</span>
                <span class="m-switch"><input type="checkbox" data-sp-loan="${i}" ${r.is_loan ? "checked" : ""}><span></span></span>
              </label>
              ${r.is_loan ? `<input class="m-input" type="text" data-sp-bor="${i}" value="${esc(r.borrower_name)}" placeholder="${esc(t("mob.split_borrower_ph"))}" required>` : ""}
            </div>
          `).join("")}
        </div>
      `,
      `
        <button type="button" class="m-btn primary" id="m-sp-save">${esc(t("mob.split_save"))}</button>
        ${(meta?.splits?.length || 0) > 0 ? `<button type="button" class="m-btn danger" id="m-sp-clear">${esc(t("mob.split_clear"))}</button>` : ""}
      `,
      sheet => {
        const updateRemBadge = () => {
          const b = document.getElementById("m-sp-rem");
          if (!b) return;
          const r2 = calcRem();
          const ok = Math.abs(r2) < 0.01;
          b.className = `m-badge ${ok ? "ok" : "warn"}`;
          b.textContent = ok ? t("mob.split_balanced") : `${t("mob.split_remaining")}: ${fmtMoney(r2, true, cur)}`;
        };
        sheet.querySelectorAll("[data-sp-amt]").forEach(el => {
          el.oninput = () => { rows[Number(el.dataset.spAmt)].amount = el.value; updateRemBadge(); };
        });
        sheet.querySelectorAll("[data-sp-cat]").forEach(el => {
          el.onchange = () => { rows[Number(el.dataset.spCat)].category_id = el.value; };
        });
        sheet.querySelectorAll("[data-sp-note]").forEach(el => {
          el.oninput = () => { rows[Number(el.dataset.spNote)].note = el.value; };
        });
        sheet.querySelectorAll("[data-sp-loan]").forEach(el => {
          el.onchange = () => { rows[Number(el.dataset.spLoan)].is_loan = el.checked; renderBody(); };
        });
        sheet.querySelectorAll("[data-sp-bor]").forEach(el => {
          el.oninput = () => { rows[Number(el.dataset.spBor)].borrower_name = el.value; };
        });
        sheet.querySelectorAll("[data-sp-del]").forEach(el => {
          el.onclick = () => { rows.splice(Number(el.dataset.spDel), 1); renderBody(); };
        });
        document.getElementById("m-sp-add").onclick = () => {
          const rem2 = Math.max(0, calcRem());
          rows.push({ amount: rem2 > 0 ? rem2.toFixed(2) : "", category_id: "other", note: "", is_loan: false, borrower_name: "" });
          renderBody();
        };
        document.getElementById("m-sp-even").onclick = () => {
          const each = Math.floor((parentAbs / rows.length) * 100) / 100;
          rows.forEach((r, idx) => { r.amount = (idx === rows.length - 1 ? (parentAbs - each * (rows.length - 1)) : each).toFixed(2); });
          renderBody();
        };
        document.getElementById("m-sp-save").onclick = async () => {
          const rem2 = calcRem();
          if (Math.abs(rem2) >= 0.01) return mToast(`${t("mob.split_remaining")}: ${fmtMoney(rem2, true, cur)}`);
          const payload = rows.map(r => {
            const v = Number(String(r.amount || "").replace(",", "."));
            return {
              category_id: r.category_id || "other",
              amount: Number((sign * Math.abs(v)).toFixed(2)),
              note: (r.note || "").trim(),
              is_loan: Boolean(r.is_loan),
              borrower_name: r.is_loan ? (r.borrower_name || "").trim() : "",
            };
          });
          if (payload.some(p => !Number.isFinite(p.amount) || Math.abs(p.amount) <= 0)) return mToast(t("mob.amount"));
          if (payload.some(p => p.is_loan && !p.borrower_name)) return mToast(t("mob.split_borrower"));
          try {
            const res = await desktopReq("PUT", `/api/transactions/${meta.id}/splits`, { splits: payload });
            if (res === null) return;
            closeMobileSheet();
            mToast(t("mob.split_saved"));
            await runDesktopSync();
          } catch (err) { mToast(String(err)); }
        };
        const clr = document.getElementById("m-sp-clear");
        if (clr) clr.onclick = async () => {
          try {
            const res = await desktopReq("PUT", `/api/transactions/${meta.id}/splits`, { splits: [] });
            if (res === null) return;
            closeMobileSheet();
            mToast(t("mob.split_cleared"));
            await runDesktopSync();
          } catch (err) { mToast(String(err)); }
        };
      }
    );
  };
  renderBody();
}

function openCreateReceivableSheet() {
  openMobileSheet(
    t("mob.rec_add"),
    `<form id="m-rec-form" style="display:grid;gap:12px">
      <label class="m-field">${esc(t("mob.rec_borrower"))}<input class="m-input" name="borrower_name" placeholder="${esc(t("mob.split_borrower_ph"))}" required></label>
      <div style="display:grid;grid-template-columns:minmax(0,1fr) 92px;gap:8px">
        <label class="m-field">${esc(t("mob.amount"))}<input class="m-input" name="amount" type="text" inputmode="decimal" placeholder="0.00" required></label>
        <label class="m-field">${esc(t("mob.acct_currency"))}<select class="m-select" name="currency">${["EUR","USD","GBP","CNY"].map(c => `<option value="${c}">${c}</option>`).join("")}</select></label>
      </div>
      <label class="m-field">${esc(t("mob.rec_date"))}<input class="m-input" name="lent_date" type="date" value="${esc(localIsoToday())}" required></label>
      <label class="m-field">${esc(t("mob.note"))}<input class="m-input" name="note" placeholder="${esc(t("mob.note_ph"))}"></label>
    </form>`,
    `<button type="submit" form="m-rec-form" class="m-btn primary">${esc(t("mob.save_changes"))}</button>`,
    () => {
      document.getElementById("m-rec-form").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        const amt = Number(String(f.amount.value || "").replace(",", "."));
        if (!Number.isFinite(amt) || amt <= 0) return mToast(t("mob.amount"));
        try {
          const r = await desktopReq("POST", "/api/receivables", {
            borrower_name: f.borrower_name.value.trim(),
            amount: amt,
            currency: f.currency.value,
            lent_date: f.lent_date.value,
            note: f.note.value.trim(),
          });
          if (r === null) return;
          closeMobileSheet();
          mToast(t("mob.rec_saved"));
          await runDesktopSync();
        } catch (err) { mToast(String(err)); }
      };
    }
  );
}

async function openLinkRepaymentSheet(rec) {
  openMobileSheet(t("mob.rec_pick_tx"), `<div class="m-empty">${esc(t("mob.syncing"))}</div>`);
  try {
    const cands = await desktopReq("GET", "/api/receivables/candidates");
    if (cands === null) return;
    const list = Array.isArray(cands) ? cands : [];
    openMobileSheet(
      t("mob.rec_pick_tx"),
      list.length ? `<div class="m-card-list" style="background:var(--m-bg)">${list.map(tx => `
        <button type="button" class="m-row" data-m-link-repay="${tx.id}">
          <div class="m-row-main">
            <div class="m-row-title">${esc(tx.merchant_name || tx.note || "Incoming")}</div>
            <div class="m-row-sub">${esc((tx.booked_at || "").slice(0, 10))} · ${esc(tx.account_name || "")}</div>
          </div>
          <div class="m-row-end"><div class="m-amt pos">${fmtMoney(tx.amount || 0, true, tx.currency)}</div></div>
        </button>`).join("")}</div>` : `<div class="m-empty">${esc(t("mob.rec_no_cands"))}</div>`,
      "",
      sheet => {
        sheet.querySelectorAll("[data-m-link-repay]").forEach(btn => {
          btn.onclick = async () => {
            try {
              const r = await desktopReq("POST", `/api/receivables/${rec.id}/repay`, { repaid_transaction_id: Number(btn.dataset.mLinkRepay) });
              if (r === null) return;
              closeMobileSheet();
              mToast(t("mob.rec_repaid_ok"));
              await runDesktopSync();
            } catch (err) { mToast(String(err)); }
          };
        });
      }
    );
  } catch (err) { mToast(String(err)); closeMobileSheet(); }
}

function openReceivableDetailSheet(rec) {
  const repaid = rec.status === "repaid";
  openMobileSheet(
    rec.borrower_name || "Loan",
    `
      <div class="m-kpi-row">
        <div class="m-kpi-box"><small>${esc(t("mob.amount"))}</small><strong>${fmtMoney(rec.amount || 0, false, rec.currency)}</strong></div>
        <div class="m-kpi-box"><small>${esc(t("mob.rec_date"))}</small><strong style="font-size:15px">${esc(rec.lent_date || "—")}</strong></div>
      </div>
      <div class="m-card" style="background:var(--m-bg);display:grid;gap:6px">
        <div class="m-conflict-row"><span>${esc(t("mob.rec_status"))}</span><span class="m-badge ${repaid ? "ok" : "pending"}">${esc(repaid ? t("mob.repaid_badge") : t("mob.loan_badge"))}</span></div>
        ${rec.repaid_at ? `<div class="m-conflict-row"><span>Repaid</span><strong class="num">${esc(String(rec.repaid_at).slice(0, 10))}</strong></div>` : ""}
        ${rec.note ? `<div style="font-size:13px;color:var(--m-ink-2);padding-top:4px">${esc(rec.note)}</div>` : ""}
      </div>
    `,
    `
      ${!repaid ? `<button type="button" class="m-btn primary" id="m-rec-link-btn">${esc(t("mob.rec_link_tx"))}</button>` : ""}
      ${!repaid ? `<button type="button" class="m-btn" id="m-rec-mark-btn">${esc(t("mob.rec_mark_repaid"))}</button>` : `<button type="button" class="m-btn" id="m-rec-reopen-btn">${esc(t("mob.rec_reopen"))}</button>`}
      <button type="button" class="m-btn danger" id="m-rec-del-btn">${esc(t("mob.rec_delete"))}</button>
    `,
    () => {
      const lb = document.getElementById("m-rec-link-btn");
      if (lb) lb.onclick = () => openLinkRepaymentSheet(rec);
      const mb = document.getElementById("m-rec-mark-btn");
      if (mb) mb.onclick = async () => {
        try {
          const r = await desktopReq("POST", `/api/receivables/${rec.id}/repay`, { repaid_at: localIsoToday() });
          if (r === null) return;
          closeMobileSheet(); mToast(t("mob.rec_repaid_ok")); await runDesktopSync();
        } catch (err) { mToast(String(err)); }
      };
      const rb = document.getElementById("m-rec-reopen-btn");
      if (rb) rb.onclick = async () => {
        try {
          const r = await desktopReq("POST", `/api/receivables/${rec.id}/reopen`, {});
          if (r === null) return;
          closeMobileSheet(); mToast(t("mob.rec_reopened_ok")); await runDesktopSync();
        } catch (err) { mToast(String(err)); }
      };
      const db = document.getElementById("m-rec-del-btn");
      if (db) db.onclick = async () => {
        try {
          const r = await desktopReq("DELETE", `/api/receivables/${rec.id}`);
          if (r === null) return;
          closeMobileSheet(); mToast(t("mob.rec_deleted_ok")); await runDesktopSync();
        } catch (err) { mToast(String(err)); }
      };
    }
  );
}

function openNewAccountSheet() {
  openMobileSheet(t("mob.add_account"),
    `<form id="m-acct-form" style="display:grid;gap:12px">
      <label class="m-field">${esc(t("mob.acct_name"))}<input class="m-input" name="name" placeholder="${esc(t("mob.acct_name_ph"))}" required></label>
      <div style="display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:10px">
        <label class="m-field">${esc(t("mob.acct_type"))}<select class="m-select" name="account_type"><option value="cash">Cash</option><option value="current">Checking</option><option value="savings">Savings</option></select></label>
        <label class="m-field">${esc(t("mob.acct_currency"))}<select class="m-select" name="currency">${["EUR","USD","GBP","CNY","CHF","JPY"].map(c => `<option value="${c}">${c}</option>`).join("")}</select></label>
      </div>
    </form>`,
    `<button type="submit" form="m-acct-form" class="m-btn primary">${esc(t("mob.save_changes"))}</button>`,
    () => {
      document.getElementById("m-acct-form").onsubmit = async e => {
        e.preventDefault(); const f = e.target;
        try { await invoke("mobile_create_account", { name: f.name.value.trim(), accountType: f.account_type.value, currency: f.currency.value }); closeMobileSheet(); await refreshMobileData(); renderMobileApp(); } catch (err) { mToast(String(err)); }
      };
    }
  );
}

function openConflictSheet(conflictId) {
  const c = mState.conflicts.find(x => x.id === Number(conflictId));
  if (!c) return;
  const loc = c.local_snapshot || {}, rem = c.remote_snapshot || {}, diffs = new Set(c.diff_fields || []);
  const isDel = c.conflict_kind === "delete_vs_edit", isBank = c.conflict_kind === "bank_duplicate";
  const rows = (s, del) => del ? `<div style="color:var(--m-danger);font-weight:700">${esc(t("mob.conflict_deleted"))}</div>`
    : `<div class="m-conflict-row ${diffs.has("merchant_name") ? "diff" : ""}"><span>${esc(t("mob.merchant"))}</span><strong>${esc(s.merchant_name || "—")}</strong></div>
       <div class="m-conflict-row ${diffs.has("booked_at") ? "diff" : ""}"><span>${esc(t("mob.date"))}</span><strong class="num">${esc((s.booked_at || "").slice(0,10))}</strong></div>
       <div class="m-conflict-row ${diffs.has("amount") ? "diff" : ""}"><span>${esc(t("mob.amount"))}</span><strong class="num">${fmtMoney(s.amount || 0, true, s.currency || "EUR")}</strong></div>`;
  const foot = isDel
    ? `<button type="button" class="m-btn primary" data-res="keep_local">${esc(t("mob.conflict_restore"))}</button><button type="button" class="m-btn danger-solid" data-res="confirm_delete">${esc(t("mob.conflict_confirm_del"))}</button>`
    : (isBank ? `<button type="button" class="m-btn primary" data-res="merge_bank">${esc(t("mob.conflict_merge"))}</button><button type="button" class="m-btn" data-res="keep_both">${esc(t("mob.conflict_keep_both"))}</button><button type="button" class="m-btn danger" data-res="keep_remote">${esc(t("mob.conflict_keep_desk"))}</button>`
    : `<button type="button" class="m-btn primary" data-res="keep_local">${esc(t("mob.conflict_keep_phone"))}</button><button type="button" class="m-btn" data-res="keep_remote">${esc(t("mob.conflict_keep_desk"))}</button><button type="button" class="m-btn" data-res="keep_both">${esc(t("mob.conflict_keep_both"))}</button>`);
  openMobileSheet(t("mob.conflicts_title"), `<div class="m-note-banner">${esc(t("mob.conflict_auto_note"))}</div><div class="m-conflict-card ${rem.deleted_at ? "del" : ""}"><strong>${esc(t("mob.conflict_on_desk"))}</strong>${rows(rem, Boolean(rem.deleted_at))}</div><div class="m-conflict-card ${loc.deleted_at ? "del" : ""}"><strong>${esc(t("mob.conflict_on_phone"))}</strong>${rows(loc, Boolean(loc.deleted_at))}</div>`, foot, sheet => {
    sheet.querySelectorAll("[data-res]").forEach(btn => {
      btn.onclick = async () => { try { await invoke("mobile_resolve_conflict", { conflictId: c.id, resolution: btn.dataset.res }); closeMobileSheet(); await refreshMobileData(); renderMobileApp(); } catch (err) { mToast(String(err)); } };
    });
  });
}

function openDesktopLoginSheet(base, expectedPin, errMsg = "", onAfterLogin = null) {
  openMobileSheet(t("mob.login_title"),
    `<p style="margin:0;font-size:13.5px;color:var(--m-ink-2)">${esc(t("mob.login_sub"))}</p>
     ${errMsg ? `<div class="m-note-banner warn">${esc(errMsg)}</div>` : ""}
     <form id="m-login-form" style="display:grid;gap:12px">
       <label class="m-field">${esc(t("mob.username"))}<input class="m-input" name="username" autocomplete="username" required></label>
       <label class="m-field">${esc(t("mob.password"))}<input class="m-input" name="password" type="password" autocomplete="current-password" required></label>
       <label class="m-field" id="m-mfa-wrap" hidden>${esc(t("mob.mfa_code"))}<input class="m-input" name="code" inputmode="text" placeholder="123456"></label>
     </form>`,
    `<button type="submit" form="m-login-form" class="m-btn primary">${esc(t("mob.sign_in_sync"))}</button>`,
    () => {
      let ch = "";
      document.getElementById("m-login-form").onsubmit = async e => {
        e.preventDefault(); const f = e.target;
        try {
          const r = ch
            ? await pinnedFetch("POST", `${base}/api/auth/login/mfa`, { expectedCertFp: expectedPin, body: { challenge_token: ch, code: f.code.value.trim(), device_label: "Android app" } })
            : await pinnedFetch("POST", `${base}/api/auth/login`, { expectedCertFp: expectedPin, body: { username: f.username.value.trim(), password: f.password.value, device_label: "Android app" } });
          if (!r.ok) return openDesktopLoginSheet(base, expectedPin, r.json?.error || `HTTP ${r.status}`, onAfterLogin);
          if (r.json?.mfa_required && r.json?.challenge_token) { ch = r.json.challenge_token; document.getElementById("m-mfa-wrap").hidden = false; f.code.focus(); return; }
          const loggedUser = String(r.json?.username || f.username.value || "").trim();
          const boundUser = String(mState.summary.paired_username || "").trim();
          if (boundUser && loggedUser && boundUser.toLowerCase() !== loggedUser.toLowerCase()) {
            return openDesktopLoginSheet(base, expectedPin, t("mob.account_mismatch", { bound: boundUser, got: loggedUser }), onAfterLogin);
          }
          if (r.json?.session_token) await invoke("mobile_set_config", { key: "paired_session_token", value: r.json.session_token });
          if (!boundUser && loggedUser) await invoke("mobile_set_config", { key: "paired_username", value: loggedUser });
          closeMobileSheet();
          if (typeof onAfterLogin === "function") await onAfterLogin(r.json?.session_token || "");
          else await runDesktopSync();
        } catch (err) { openDesktopLoginSheet(base, expectedPin, err?.message || String(err), onAfterLogin); }
      };
    }
  );
}

async function pushAllLocalToNewDesktop(p, sessionTokenOverride = "") {
  const token = await invoke("mobile_get_config", { key: "paired_token" });
  const sessionToken = sessionTokenOverride || await invoke("mobile_get_config", { key: "paired_session_token" });
  const allTxs = await invoke("mobile_list_txs").catch(() => []);
  const res = await pinnedFetch("POST", `${p.url}/api/sync/push`, {
    token,
    sessionToken,
    expectedCertFp: p.certFp,
    body: { device_id: mState.summary.device_id, device_name: "Mobile Restore", transactions: Array.isArray(allTxs) ? allTxs : [] },
  });
  if (res.status === 401) {
    openDesktopLoginSheet(p.url, p.certFp, "", tok => pushAllLocalToNewDesktop(p, tok));
    return;
  }
  if (!res.ok) throw new Error(res.json?.error || `Restore failed (HTTP ${res.status})`);
  let host = p.url; try { host = new URL(p.url).host; } catch {}
  await invoke("mobile_set_config", { key: "paired_url", value: p.url });
  await invoke("mobile_set_config", { key: "paired_cert_fp", value: p.certFp });
  if (p.username) await invoke("mobile_set_config", { key: "paired_username", value: p.username });
  if (p.vaultFp) await invoke("mobile_set_config", { key: "paired_vault_fp", value: p.vaultFp });
  await invoke("mobile_set_config", { key: "paired_host", value: host });
  await invoke("mobile_set_cursor", { cursor: "" });
  await refreshMobileData(); renderMobileApp();
  mToast(t("mob.restore_done", { n: Array.isArray(allTxs) ? allTxs.length : 0 }));
  await runDesktopSync();
}

function openRestoreToDesktopSheet(p) {
  let host = p.url; try { host = new URL(p.url).host; } catch {}
  const n = Number(mState.summary.total_transactions || 0);
  openMobileSheet(t("mob.restore_title"),
    `<p style="margin:0;font-size:13.5px;line-height:1.5">${esc(t("mob.restore_desc", { user: p.username || "Finora", host, n }))}</p>
     <div class="m-note-banner warn">${esc(t("mob.restore_note"))}</div>`,
    `<button type="button" class="m-btn primary" id="m-restore-confirm-btn">${esc(t("mob.restore_confirm"))}</button>`,
    () => {
      document.getElementById("m-restore-confirm-btn").onclick = async () => {
        closeMobileSheet();
        try { await pushAllLocalToNewDesktop(p); } catch (err) { mToast(err?.message || String(err)); }
      };
    }
  );
}

function parsePairingQrPayload(raw) {
  const txt = String(raw || "").trim();
  if (!txt) return null;
  if (txt.startsWith("{")) {
    try {
      const o = JSON.parse(txt);
      const u = String(o.url || "").trim().replace(/\/+$/, "");
      if (u.startsWith("http://") || u.startsWith("https://")) {
        return {
          url: u,
          certFp: String(o.cert_fp || "").trim(),
          token: String(o.token || "").trim(),
          username: String(o.username || "").trim(),
          vaultFp: String(o.vault_fp || "").trim(),
          restoreMode: Boolean(o.restore_mode),
        };
      }
    } catch {}
    return null;
  }
  return (txt.startsWith("http://") || txt.startsWith("https://")) ? { url: txt.replace(/\/+$/, ""), certFp: "", token: "", username: "", vaultFp: "", restoreMode: false } : null;
}

async function applyPairingFromQr(raw) {
  const p = parsePairingQrPayload(raw);
  if (!p) { mToast(t("mob.qr_invalid")); return false; }
  const boundUser = String(mState.summary.paired_username || "").trim();
  const boundVfp = String(mState.summary.paired_vault_fp || "").trim();
  if (boundUser && p.username && boundUser.toLowerCase() !== p.username.toLowerCase()) {
    stopQrScanner(); closeMobileSheet();
    mToast(t("mob.account_mismatch", { bound: boundUser, got: p.username }));
    return false;
  }
  // Explicit restore onto a brand-new empty desktop vault (same user) prompts before re-binding.
  if (p.restoreMode) {
    stopQrScanner(); closeMobileSheet();
    openRestoreToDesktopSheet(p);
    return true;
  }
  if (boundVfp && p.vaultFp && boundVfp.toLowerCase() !== p.vaultFp.toLowerCase()) {
    stopQrScanner(); closeMobileSheet();
    mToast(t("mob.vault_mismatch"));
    return false;
  }
  stopQrScanner(); closeMobileSheet();
  let host = p.url; try { host = new URL(p.url).host; } catch {}
  await invoke("mobile_set_config", { key: "paired_url", value: p.url });
  await invoke("mobile_set_config", { key: "paired_cert_fp", value: p.certFp });
  if (p.token) await invoke("mobile_set_config", { key: "paired_token", value: p.token });
  if (!boundUser && p.username) await invoke("mobile_set_config", { key: "paired_username", value: p.username });
  if (!boundVfp && p.vaultFp) await invoke("mobile_set_config", { key: "paired_vault_fp", value: p.vaultFp });
  await invoke("mobile_set_config", { key: "paired_host", value: host });
  await refreshMobileData(); renderMobileApp();
  mToast(t("mob.qr_paired", { host }));
  await runDesktopSync();
  return true;
}

function openQrScannerSheet() {
  stopQrScanner();
  // Prefer native Swift AVFoundation QR scanner on iOS (instant focus, haptics, torch, PHPicker)
  if (window.FinoraQrScanner && typeof window.FinoraQrScanner.open === "function") {
    closeMobileSheet();
    window.FinoraQrScanner.open();
    return;
  }
  openMobileSheet(t("mob.qr_title"),
    `<div class="m-qr-stage"><video id="m-qr-video" autoplay playsinline muted></video><div class="m-qr-reticle"></div><div class="m-qr-status" id="m-qr-status">${esc(t("mob.qr_hint"))}</div></div>
     <div id="m-qr-fb" class="m-note-banner warn" hidden></div>
     <label class="m-btn" style="cursor:pointer"><span>${esc(t("mob.qr_pick_photo"))}</span><input id="m-qr-file" type="file" accept="image/*" capture="environment" hidden></label>
     <form id="m-qr-pf" style="display:flex;gap:8px"><input class="m-input" id="m-qr-paste" placeholder="${esc(t("mob.qr_paste_ph"))}" style="flex:1;min-width:0"><button class="m-btn primary sm" type="submit" style="min-height:46px">${esc(t("mob.qr_apply"))}</button></form>`,
    "",
    async () => {
      const fb = document.getElementById("m-qr-fb"), v = document.getElementById("m-qr-video");
      document.getElementById("m-qr-pf").onsubmit = async e => { e.preventDefault(); await applyPairingFromQr(document.getElementById("m-qr-paste").value); };
      document.getElementById("m-qr-file").onchange = async e => {
        const f = e.target.files?.[0]; if (!f) return;
        try {
          if (!("BarcodeDetector" in window)) throw new Error(t("mob.qr_no_detector"));
          const det = new window.BarcodeDetector({ formats: ["qr_code"] });
          const bmp = await createImageBitmap(f); const hits = await det.detect(bmp); bmp.close?.();
          if (hits?.length && hits[0].rawValue) await applyPairingFromQr(hits[0].rawValue); else mToast(t("mob.qr_invalid"));
        } catch (err) { mToast(err?.message || t("mob.qr_invalid")); } finally { e.target.value = ""; }
      };
      if (!navigator.mediaDevices?.getUserMedia) { fb.hidden = false; fb.textContent = t("mob.qr_no_camera"); return; }
      try {
        const st = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: "environment" } }, audio: false });
        if (!mState.sheetOpen) return st.getTracks().forEach(tr => tr.stop());
        qrStream = st; v.srcObject = st; await v.play().catch(() => {});
      } catch { fb.hidden = false; fb.textContent = t("mob.qr_no_camera"); return; }
      if (!("BarcodeDetector" in window)) { fb.hidden = false; fb.textContent = t("mob.qr_no_detector"); return; }
      const det = new window.BarcodeDetector({ formats: ["qr_code"] });
      let busy = false;
      qrScanTimer = setInterval(async () => {
        if (busy || !mState.sheetOpen || v.readyState < 2) return;
        busy = true;
        try { const hits = await det.detect(v); if (hits?.length && hits[0].rawValue) { if (await applyPairingFromQr(hits[0].rawValue)) return; } } catch {}
        busy = false;
      }, 160);
    }
  );
}

/* ============ DESKTOP SYNC & LIVE CONNECTIONS BRIDGE ============ */
async function syncDesktopConnections() {
  if (mState.syncingConn) return;
  const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
  if (!base) return mToast(t("mob.not_paired"));
  mState.syncingConn = true; renderMobileApp();
  let needsLogin = null;
  try {
    const token = await invoke("mobile_get_config", { key: "paired_token" });
    const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
    const pin = (mState.summary.paired_cert_fp || "").trim();
    const res = await pinnedFetch("POST", `${base}/api/integrations/sync-all`, { token, sessionToken, expectedCertFp: pin, body: {} });
    if (res.status === 401) { needsLogin = { base, pin }; }
    else if (!res.ok) throw new Error(res.json?.error || `HTTP ${res.status}`);
    else { mToast(t("mob.conn_synced")); await runDesktopSync(); }
  } catch (err) { mToast(err?.message || String(err)); }
  finally { mState.syncingConn = false; renderMobileApp(); }
  if (needsLogin) openDesktopLoginSheet(needsLogin.base, needsLogin.pin);
}

async function runDesktopSync() {
  if (mState.syncing) return;
  const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
  if (!base) return mToast(t("mob.not_paired"));
  mState.syncing = true; renderMobileApp();
  let needsLogin = null;
  try {
    const token = await invoke("mobile_get_config", { key: "paired_token" });
    const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
    const expectedPin = (mState.summary.paired_cert_fp || "").trim();

    const healthRes = await pinnedFetch("GET", `${base}/api/health`, { token, expectedCertFp: expectedPin });
    if (!healthRes.ok) throw new Error(`Desktop unreachable (HTTP ${healthRes.status})`);
    const activePin = expectedPin || healthRes.peerCertFp;
    if (!expectedPin && healthRes.peerCertFp) await invoke("mobile_set_config", { key: "paired_cert_fp", value: healthRes.peerCertFp });

    // 0. Cross-account & cross-vault hard block before ANY push/pull/metadata transfer
    const authRes = await pinnedFetch("GET", `${base}/api/auth/status`, { token, sessionToken, expectedCertFp: activePin });
    if (authRes.ok && authRes.json) {
      if (authRes.json.auth_configured && !authRes.json.authenticated) {
        needsLogin = { base, pin: activePin };
      } else if (authRes.json.authenticated) {
        const remoteUser = String(authRes.json.username || "").trim();
        const remoteVfp = String(authRes.json.vault_fp || "").trim();
        const boundUser = String(mState.summary.paired_username || await invoke("mobile_get_config", { key: "paired_username" }) || "").trim();
        const boundVfp = String(mState.summary.paired_vault_fp || await invoke("mobile_get_config", { key: "paired_vault_fp" }) || "").trim();
        if (boundUser && remoteUser && boundUser.toLowerCase() !== remoteUser.toLowerCase()) {
          throw new Error(t("mob.account_mismatch", { bound: boundUser, got: remoteUser }));
        }
        if (boundVfp && remoteVfp && boundVfp.toLowerCase() !== remoteVfp.toLowerCase()) {
          throw new Error(t("mob.vault_mismatch"));
        }
        if (!boundUser && remoteUser) await invoke("mobile_set_config", { key: "paired_username", value: remoteUser });
        if (!boundVfp && remoteVfp) await invoke("mobile_set_config", { key: "paired_vault_fp", value: remoteVfp });
      }
    }

    // 1. Push outbox
    const outbox = await invoke("mobile_pending_outbox");
    let pushed = 0;
    if (!needsLogin && Array.isArray(outbox) && outbox.length > 0) {
      const pushRes = await pinnedFetch("POST", `${base}/api/sync/push`, { token, sessionToken, expectedCertFp: activePin, body: { device_id: mState.summary.device_id, device_name: "Android", transactions: outbox } });
      if (pushRes.status === 401) needsLogin = { base, pin: activePin };
      else if (!pushRes.ok) throw new Error(pushRes.json?.error || `Push failed (HTTP ${pushRes.status})`);
      else {
        pushed = outbox.length;
        if (Number(pushRes.json?.conflict_count || 0) === 0) await invoke("mobile_mark_synced", { syncIds: outbox.map(r => r.sync_id), conflictSyncIds: [] });
      }
    }

    // 2. Pull ALL pages (never block Step 3 metadata/connections/wealth sync if a desktop pull page fails)
    if (!needsLogin) {
      let cursor = mState.summary.last_cursor || "", totalPulled = 0, totalConflicts = 0, pullErr = "";
      try {
        for (let p = 0; p < 50; p++) {
          const pullRes = await pinnedFetch("GET", `${base}/api/sync/pull?since=${encodeURIComponent(cursor)}&limit=200`, { token, sessionToken, expectedCertFp: activePin });
          if (pullRes.status === 401) { needsLogin = { base, pin: activePin }; break; }
          if (!pullRes.ok) { pullErr = pullRes.json?.error || `Pull failed (HTTP ${pullRes.status})`; break; }
          const pd = pullRes.json || {};
          const ap = await invoke("mobile_apply_pull", { peerDeviceId: pd.server_device_id || "desktop", peerName: mState.summary.paired_host || "Desktop", transactions: pd.transactions || [] });
          totalPulled += Number(ap?.inserted || 0) + Number(ap?.merged || 0);
          totalConflicts += Number(ap?.conflicts || 0);
          if (pd.next_cursor) { cursor = pd.next_cursor; await invoke("mobile_set_cursor", { cursor }); }
          if (!pd.has_more || !(pd.transactions || []).length) break;
        }
      } catch (e) { pullErr = e?.message || String(e); }

      // 3. Mirror desktop metadata, connections status & rich views into offline cache
      if (!needsLogin) {
        const opts = { token, sessionToken, expectedCertFp: activePin };
        const [acctsR, catsR, setR, txMetaR, dashR, anR, wR, invR, recvR, intgR] = await Promise.all([
          pinnedFetch("GET", `${base}/api/accounts`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/categories`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/settings`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/transactions?date_from=2000-01-01&date_to=2099-12-31`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/dashboard`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/analytics?range=${mState.chartRange}`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/wealth`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/investments/trends?range=${mState.invRange}`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/receivables`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/integrations/status`, opts).catch(() => null),
        ]);
        const accts = acctsR?.ok ? (acctsR.json?.accounts || (Array.isArray(acctsR.json) ? acctsR.json : null)) : null;
        if (accts) await invoke("mobile_upsert_accounts", { accounts: accts }).catch(() => {});
        const cats = catsR?.ok ? (catsR.json?.categories || (Array.isArray(catsR.json) ? catsR.json : null)) : null;
        if (cats) await invoke("mobile_upsert_categories", { categories: cats }).catch(() => {});
        const msd = setR?.ok ? (setR.json?.month_start_day ?? setR.json?.settings?.month_start_day) : null;
        if (msd) await invoke("mobile_set_config", { key: "month_start_day", value: String(msd) }).catch(() => {});
        if (txMetaR?.ok && Array.isArray(txMetaR.json?.transactions)) {
          await invoke("mobile_sync_splits", { transactions: txMetaR.json.transactions }).catch(() => {});
          const metaMap = {};
          for (const dtx of txMetaR.json.transactions) {
            metaMap[txMetaKey(dtx)] = {
              id: dtx.id,
              splits: Array.isArray(dtx.splits) ? dtx.splits : [],
              repaid_receivables: Array.isArray(dtx.repaid_receivables) ? dtx.repaid_receivables : [],
            };
          }
          await saveCache("txmeta", metaMap);
        }
        if (dashR?.ok) await saveCache("dashboard", dashR.json);
        if (anR?.ok) await saveCache("analytics", anR.json);
        if (wR?.ok) await saveCache("wealth", wR.json);
        if (invR?.ok) await saveCache("investments", invR.json);
        if (recvR?.ok) await saveCache("receivables", recvR.json);
        if (intgR?.ok) await saveCache("integrations", intgR.json);
        if (setR?.ok) await saveCache("settings", setR.json);
        await invoke("mobile_set_config", { key: "last_sync_at", value: new Date().toISOString() });
        await refreshMobileData();
        if (pullErr) {
          mToast(`${t("mob.sync_done", { pushed, pulled: totalPulled })} (${pullErr})`);
        } else {
          mToast(totalConflicts > 0 ? t("mob.sync_done_conf", { pushed, pulled: totalPulled, conflicts: totalConflicts }) : t("mob.sync_done", { pushed, pulled: totalPulled }));
        }
      }
    }
  } catch (err) { mToast(err?.message || String(err)); }
  finally { mState.syncing = false; renderMobileApp(); }
  if (needsLogin) openDesktopLoginSheet(needsLogin.base, needsLogin.pin);
}

async function refreshRangeCache(kind) {
  const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
  if (!base) return;
  try {
    const token = await invoke("mobile_get_config", { key: "paired_token" });
    const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
    const pin = (mState.summary.paired_cert_fp || "").trim();
    const opts = { token, sessionToken, expectedCertFp: pin };
    if (kind === "analytics") {
      const r = await pinnedFetch("GET", `${base}/api/analytics?range=${mState.chartRange}`, opts);
      if (r?.ok) { await saveCache("analytics", r.json); renderMobileApp(); }
    } else if (kind === "investments") {
      const r = await pinnedFetch("GET", `${base}/api/investments/trends?range=${mState.invRange}`, opts);
      if (r?.ok) { await saveCache("investments", r.json); renderMobileApp(); }
    }
  } catch {}
}

function bindMobileEvents(root) {
  root.querySelectorAll("[data-m-tab]").forEach(btn => {
    btn.onclick = () => {
      mState.prevTab = btn.dataset.mTab;
      mState.tab = btn.dataset.mTab;
      renderMobileApp();
      window.scrollTo(0, 0);
    };
  });
  root.querySelectorAll("[data-m-chart-range]").forEach(btn => {
    btn.onclick = () => { mState.chartRange = btn.dataset.mChartRange; mState.selectedDailyIdx = -1; renderMobileApp(); refreshRangeCache("analytics"); };
  });
  root.querySelectorAll("[data-m-inv-range]").forEach(btn => {
    btn.onclick = () => { mState.invRange = btn.dataset.mInvRange; renderMobileApp(); refreshRangeCache("investments"); };
  });
  root.querySelectorAll("[data-m-inv-filter]").forEach(btn => {
    btn.onclick = () => { mState.invFilter = btn.dataset.mInvFilter; renderMobileApp(); };
  });
  root.querySelectorAll("[data-m-daily-idx]").forEach(el => {
    el.onclick = () => { mState.selectedDailyIdx = Number(el.dataset.mDailyIdx); renderMobileApp(); };
  });
  root.querySelectorAll("[data-m-trend-idx]").forEach(el => {
    el.onclick = () => { mState.selectedTrendIdx = Number(el.dataset.mTrendIdx); renderMobileApp(); };
  });
  const unlockBtn = document.getElementById("m-unlock-bio-btn");
  if (unlockBtn) unlockBtn.onclick = triggerBioUnlock;
  root.querySelectorAll("[data-m-ov-cat]").forEach(el => {
    el.onclick = () => {
      const cid = el.dataset.mOvCat;
      mState.selectedOverviewCat = mState.selectedOverviewCat === cid ? "" : cid;
      renderMobileApp();
    };
  });
  root.querySelectorAll("[data-m-chart-cat]").forEach(el => {
    el.onclick = () => openCategoryTxSheet(el.dataset.mChartCat);
  });
  root.querySelectorAll("[data-m-chart-merchant]").forEach(el => {
    el.onclick = () => openMerchantTxSheet(el.dataset.mChartMerchant);
  });
  const toggleCurve = document.getElementById("m-toggle-curve");
  if (toggleCurve) toggleCurve.onclick = () => { mState.curveExpanded = !mState.curveExpanded; renderMobileApp(); };
  const openAllBills = document.getElementById("m-open-all-bills");
  if (openAllBills) openAllBills.onclick = () => { mState.prevTab = "overview"; mState.tab = "activity"; mState.filter = "all"; renderMobileApp(); window.scrollTo(0, 0); };
  const meAllBills = document.getElementById("m-me-all-bills");
  if (meAllBills) meAllBills.onclick = () => { mState.prevTab = "more"; mState.tab = "activity"; mState.filter = "all"; renderMobileApp(); window.scrollTo(0, 0); };
  const backBtn = document.getElementById("m-back-btn");
  if (backBtn) backBtn.onclick = () => { mState.tab = mState.prevTab || "overview"; renderMobileApp(); window.scrollTo(0, 0); };
  const openBudgetBtn = document.getElementById("m-open-budget-sheet");
  if (openBudgetBtn) openBudgetBtn.onclick = openBudgetSheet;
  const meBudgetBtn = document.getElementById("m-me-budget");
  if (meBudgetBtn) meBudgetBtn.onclick = openBudgetSheet;
  const meRecBtn = document.getElementById("m-me-recurring");
  if (meRecBtn) meRecBtn.onclick = openRecurringSheet;

  root.querySelectorAll("[data-m-cycle]").forEach(btn => {
    btn.onclick = async () => { mState.month = shiftMonth(mState.month, Number(btn.dataset.mCycle)); mState.selectedOverviewCat = ""; await refreshMobileData(); renderMobileApp(); };
  });
  root.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
    btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
  });
  root.querySelectorAll("[data-m-conflict]").forEach(btn => { btn.onclick = () => openConflictSheet(btn.dataset.mConflict); });
  root.querySelectorAll("[data-m-filter]").forEach(btn => { btn.onclick = () => { mState.filter = btn.dataset.mFilter; renderMobileApp(); }; });
  root.querySelectorAll("[data-m-theme]").forEach(btn => { btn.onclick = () => { applyMobileTheme(btn.dataset.mTheme); renderMobileApp(); }; });

  const jumpRev = document.getElementById("m-jump-review");
  if (jumpRev) jumpRev.onclick = () => { mState.prevTab = mState.tab; mState.tab = "activity"; mState.filter = "review"; renderMobileApp(); };
  const fab = document.getElementById("m-fab-add");
  if (fab) fab.onclick = () => openTxSheet(null);
  const topSync = document.getElementById("m-top-sync");
  if (topSync) topSync.onclick = runDesktopSync;
  const quickPill = document.getElementById("m-quick-sync-pill");
  if (quickPill) quickPill.onclick = runDesktopSync;
  const privBtn = document.getElementById("m-btn-privacy");
  if (privBtn) privBtn.onclick = () => { setHiddenAmounts(!isHiddenAmounts()); renderMobileApp(); };
  const themeBtn = document.getElementById("m-btn-theme");
  if (themeBtn) themeBtn.onclick = () => { applyMobileTheme(resolveTheme() === "dark" ? "light" : "dark"); renderMobileApp(); };
  const mePairCta = document.getElementById("m-me-pair-cta");
  if (mePairCta) mePairCta.onclick = openQrScannerSheet;
  const mePairRow = document.getElementById("m-me-pair-row");
  if (mePairRow) mePairRow.onclick = openPairingSheet;
  const meConnRow = document.getElementById("m-me-conn-row");
  if (meConnRow) meConnRow.onclick = e => { if (e.target.closest("#m-sync-conn-btn")) return; openConnectionsSheet(); };
  const meLangRow = document.getElementById("m-me-lang-row");
  if (meLangRow) meLangRow.onclick = openLanguageSheet;
  const syncBtn = document.getElementById("m-sync-now-btn");
  if (syncBtn) syncBtn.onclick = runDesktopSync;
  const syncConnBtn = document.getElementById("m-sync-conn-btn");
  if (syncConnBtn) syncConnBtn.onclick = e => { e.stopPropagation(); syncDesktopConnections(); };
  const qrBtn = document.getElementById("m-qr-scan-btn");
  if (qrBtn) qrBtn.onclick = openQrScannerSheet;
  const addAcctBtn = document.getElementById("m-add-acct-btn");
  if (addAcctBtn) addAcctBtn.onclick = openNewAccountSheet;
  const addRecBtn = document.getElementById("m-add-rec-btn");
  if (addRecBtn) addRecBtn.onclick = openCreateReceivableSheet;
  root.querySelectorAll("[data-m-rec-id]").forEach(btn => {
    btn.onclick = () => {
      const items = mState.cache.receivables?.receivables || mState.cache.receivables?.items || [];
      const rec = items.find(x => String(x.id) === String(btn.dataset.mRecId));
      if (rec) openReceivableDetailSheet(rec);
    };
  });
  const emptyCreateAcct = document.getElementById("m-empty-create-acct");
  if (emptyCreateAcct) emptyCreateAcct.onclick = openNewAccountSheet;
  const emptySyncAcct = document.getElementById("m-empty-sync-acct");
  if (emptySyncAcct) emptySyncAcct.onclick = () => {
    if (mState.summary.paired_url) runDesktopSync();
    else openPairingSheet();
  };
  root.querySelectorAll("[data-m-acct-del]").forEach(btn => {
    btn.onclick = async () => {
      try {
        await invoke("mobile_delete_account", { id: btn.dataset.mAcctDel });
        mToast(t("mob.acct_deleted"));
        await refreshMobileData();
        renderMobileApp();
      } catch (err) { mToast(String(err)); }
    };
  });

  root.querySelectorAll("[data-m-acct-sync]").forEach(btn => {
    btn.onclick = async () => {
      const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
      if (!base) return;
      try {
        const token = await invoke("mobile_get_config", { key: "paired_token" });
        const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
        const pin = (mState.summary.paired_cert_fp || "").trim();
        mToast(t("mob.syncing"));
        const r = await pinnedFetch("POST", `${base}/api/accounts/${encodeURIComponent(btn.dataset.mAcctSync)}/sync`, { token, sessionToken, expectedCertFp: pin, body: {} });
        if (!r.ok) throw new Error(r.json?.error || `HTTP ${r.status}`);
        await runDesktopSync();
      } catch (err) { mToast(err?.message || String(err)); }
    };
  });
  root.querySelectorAll("[data-m-acct-pause]").forEach(btn => {
    btn.onclick = async () => {
      const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
      if (!base) return;
      const nextPaused = btn.dataset.paused !== "1";
      try {
        const token = await invoke("mobile_get_config", { key: "paired_token" });
        const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
        const pin = (mState.summary.paired_cert_fp || "").trim();
        const r = await pinnedFetch("PUT", `${base}/api/accounts/${encodeURIComponent(btn.dataset.mAcctPause)}/sync-pause`, { token, sessionToken, expectedCertFp: pin, body: { paused: nextPaused } });
        if (!r.ok) throw new Error(r.json?.error || `HTTP ${r.status}`);
        await runDesktopSync();
      } catch (err) { mToast(err?.message || String(err)); }
    };
  });

  const search = document.getElementById("m-search-input");
  if (search) search.oninput = () => {
    mState.search = search.value;
    const list = document.getElementById("m-activity-list");
    if (list) {
      list.innerHTML = renderGroupedTxList(filteredTxs());
      list.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
        btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
      });
    }
  };

  const scanBtn = document.getElementById("m-scan-btn");
  if (scanBtn) scanBtn.onclick = async () => {
    mState.scanning = true; mState.scanDiag = ""; renderMobileApp();
    try {
      let list = [], diag = "";
      try {
        const rep = await invoke("mobile_probe_lan", { port: 17421 });
        if (rep && Array.isArray(rep.servers)) { list = rep.servers; diag = `IP ${rep.local_ip || "?"} · open: ${(rep.open_hosts || []).join(",") || "none"}${(rep.errors || []).length ? ` · ${rep.errors[0]}` : ""}`; }
      } catch (e) { diag = String(e); }
      if (!list.length) { const mdns = await invoke("discover_lan_servers").catch(() => []); if (Array.isArray(mdns) && mdns.length) list = mdns; }
      mState.discovered = list; mState.scanDiag = list.length ? "" : diag;
    } catch (e) { mState.scanDiag = String(e); }
    mState.scanning = false; renderMobileApp();
  };
  root.querySelectorAll("[data-m-pick-srv]").forEach(btn => {
    btn.onclick = async () => {
      const srv = mState.discovered[Number(btn.dataset.mPickSrv)]; if (!srv) return;
      await invoke("mobile_set_config", { key: "paired_url", value: srv.url || "" });
      await invoke("mobile_set_config", { key: "paired_cert_fp", value: srv.tls_cert_fingerprint || "" });
      await invoke("mobile_set_config", { key: "paired_host", value: srv.host || srv.url || "" });
      await refreshMobileData(); renderMobileApp(); await runDesktopSync();
    };
  });
  const pairForm = document.getElementById("m-pair-form");
  if (pairForm) pairForm.onsubmit = async e => {
    e.preventDefault();
    const url = pairForm.url.value.trim().replace(/\/+$/, ""), pin = pairForm.pin.value.trim();
    let host = url; try { host = new URL(url).host; } catch {}
    await invoke("mobile_set_config", { key: "paired_url", value: url });
    await invoke("mobile_set_config", { key: "paired_cert_fp", value: pin });
    await invoke("mobile_set_config", { key: "paired_host", value: host });
    await refreshMobileData(); renderMobileApp(); await runDesktopSync();
  };
  const discBtn = document.getElementById("m-disconnect-btn");
  if (discBtn) discBtn.onclick = async () => {
    const keys = ["paired_url", "paired_token", "paired_session_token", "paired_cert_fp", "paired_host"];
    if (Number(mState.summary.total_transactions || 0) === 0) {
      keys.push("paired_username", "paired_vault_fp");
    }
    for (const k of keys) {
      await invoke("mobile_set_config", { key: k, value: "" });
    }
    await refreshMobileData(); renderMobileApp(); mToast(t("mob.disconnect_confirm"));
  };
  const langSel = document.getElementById("m-lang-select");
  if (langSel) langSel.onchange = () => { setLang(langSel.value); renderMobileApp(); };
  const privSw = document.getElementById("m-privacy-switch");
  if (privSw) privSw.onchange = () => { setHiddenAmounts(privSw.checked); renderMobileApp(); };
  const lockSw = document.getElementById("m-applock-switch");
  if (lockSw) lockSw.onchange = () => {
    const bio = window.FinoraBio;
    if (!bio) {
      lockSw.checked = false;
      mToast(t("mob.app_lock_unavail"));
      return;
    }
    if (lockSw.checked) {
      if (!bio.isAvailable()) {
        lockSw.checked = false;
        mToast(t("mob.app_lock_unavail"));
        return;
      }
      mState.pendingLockToggle = true;
      triggerBioUnlock();
    } else {
      bio.setEnabled(false);
      localStorage.setItem("finora_app_lock", "0");
      mState.appLocked = false;
      mToast(t("mob.app_lock_off"));
    }
  };
}

function isAppLockEnabled() {
  if (window.FinoraBio) {
    try { return Boolean(window.FinoraBio.isEnabled()); } catch {}
  }
  return localStorage.getItem("finora_app_lock") === "1";
}

function triggerBioUnlock() {
  const bio = window.FinoraBio;
  if (!bio) return;
  try {
    bio.authenticate(getBrandName(), t("mob.app_lock_locked"), t("drawer.cancel"));
  } catch (e) { mToast(String(e)); }
}

let bioListenersWired = false;
function wireBioEvents() {
  if (bioListenersWired) return;
  bioListenersWired = true;
  window.addEventListener("finora-qr-result", e => {
    const ok = Boolean(e?.detail?.ok);
    const val = String(e?.detail?.value || "");
    const err = String(e?.detail?.error || "");
    if (ok && val) {
      applyPairingFromQr(val);
    } else if (err && err !== "cancelled") {
      mToast(err);
    }
  });
  window.addEventListener("finora-bio-result", e => {
    const ok = Boolean(e?.detail?.ok);
    const err = String(e?.detail?.error || "");
    if (mState.pendingLockToggle) {
      mState.pendingLockToggle = false;
      if (ok && window.FinoraBio) {
        window.FinoraBio.setEnabled(true);
        localStorage.setItem("finora_app_lock", "1");
        mToast(t("mob.app_lock_on"));
      } else if (err && err !== "cancelled") {
        mToast(err);
      }
      renderMobileApp();
      return;
    }
    if (ok) {
      mState.appLocked = false;
      renderMobileApp();
    } else if (err && err !== "cancelled") {
      mToast(err);
    }
  });
  window.addEventListener("finora-app-background", () => {
    if (isAppLockEnabled() && !mState.pendingLockToggle) {
      mState.appLocked = true;
      const el = document.getElementById("m-lock-screen");
      if (el) el.hidden = false;
    }
  });
  window.addEventListener("finora-app-resume", e => {
    if (!isAppLockEnabled()) return;
    const elapsed = Number(e?.detail?.elapsed_ms || 0);
    if (mState.appLocked || elapsed > 5000) {
      mState.appLocked = true;
      const el = document.getElementById("m-lock-screen");
      if (el) el.hidden = false;
      setTimeout(triggerBioUnlock, 180);
    }
  });
}

export async function bootMobileStandalone() {
  document.documentElement.classList.add("is-mobile-standalone");
  const root = document.getElementById("mobile-shell");
  if (root) root.hidden = false;
  applyMobileTheme(getThemePref());
  wireBioEvents();
  if (isAppLockEnabled()) {
    mState.appLocked = true;
  }
  await refreshMobileData();
  renderMobileApp();
  if (mState.appLocked) {
    setTimeout(triggerBioUnlock, 240);
  }
}
