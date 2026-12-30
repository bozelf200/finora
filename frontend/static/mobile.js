/* Finora Mobile v2 — Full Desktop-Parity Bookkeeping Client (ui-ux-pro-max)
 * Offline-first SQLite via `finora-core` + live desktop APIs over pinned TLS 1.3 (`mobile_http_request`).
 * Includes: Overview (budget ruler + date-grouped recent), Activity (ledger + search + splits/hide),
 * Plan (Budget | Charts | Recurring), Wealth (Overview | Investments | Accounts | Loans),
 * More (Live Connections sync + Pairing QR/Wi-Fi + Settings).
 */
import { LANG_OPTIONS, getLang, setLang, getBrandName, getDateLocale, t } from "./i18n.js?v=2.26.45";

const CACHE_KEYS = ["dashboard", "analytics", "wealth", "investments", "receivables", "integrations", "settings"];

const mState = {
  tab: "overview",
  planSeg: "budget",
  wealthSeg: "overview",
  invRange: "3m",
  summary: { device_id: "", pending_uploads: 0, pending_conflicts: 0, total_transactions: 0, last_sync_at: "", paired_url: "", paired_host: "", paired_cert_fp: "" },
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
  selectedChartCat: "",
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
function fmtQty(q) {
  const n = Number(q || 0);
  return Number.isFinite(n) ? n.toFixed(2).replace(/\.?0+$/, "") : "0";
}
function shortTime(iso) {
  if (!iso) return t("mob.never");
  return String(iso).slice(0, 16).replace("T", " ");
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
  return mState.accounts.find(a => a.id === id) || { id, name: id || "Main Account", currency: "EUR", provider: "manual" };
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
  if (mState.summary.paired_url) return `<button type="button" class="m-pill ok" id="m-quick-sync-pill"><span class="m-dot"></span>${esc(mState.syncing ? t("mob.syncing") : t("mob.synced"))}</button>`;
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

function renderTxRow(tx) {
  const cat = catInfo(tx.category_id);
  const badges = [];
  if (tx.sync_state === "conflict") badges.push(`<span class="m-badge conflict">!</span>`);
  else if (tx.sync_state === "pending") badges.push(`<span class="m-badge pending">↑</span>`);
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

/* ============ TAB 1: OVERVIEW (Bookkeeping Home) ============ */
function renderOverviewTab() {
  const d = mState.dashboard || {};
  const deskSum = (mState.cache.dashboard?.month === d.month ? mState.cache.dashboard?.summary : null) || {};
  const cap = Number(deskSum.monthly_budget_cap || mState.categories.reduce((s, c) => s + Number(c.monthly_budget || 0), 0));
  const spent = Number(d.spending || 0);
  const income = Number(d.income || 0);
  const net = Number(d.net_cashflow || 0);
  const left = cap - spent;
  const fixed = Number(deskSum.fixed_recurring_spend || 0);
  const flex = Math.max(0, spent - fixed);
  const pctFixed = cap > 0 ? Math.min(100, (fixed / cap) * 100) : 0;
  const pctFlex = cap > 0 ? Math.min(100 - pctFixed, (flex / cap) * 100) : 0;
  const overBudget = cap > 0 && left < 0;
  const uncat = Number(d.uncategorized_count || 0);
  const conflicts = Number(mState.summary.pending_conflicts || 0);
  const cats = d.categories || [];
  const maxCat = Math.max(1, ...cats.map(c => Number(c.spent || 0)));
  const recent = mState.txs.filter(x => !x.is_hidden).slice(0, 6);

  return `
    <div class="m-page-head">
      <div>
        <h1 class="m-title">${esc(t("mob.tab_overview"))}</h1>
        <p class="m-sub">${esc(d.date_from && d.date_to ? `${d.date_from} → ${d.date_to}` : (d.month || ""))}</p>
      </div>
      ${renderCycleBar()}
    </div>

    <section class="m-hero">
      <div class="m-hero-top">
        <div>
          <div class="m-hero-kicker">${esc(cap > 0 ? (overBudget ? t("mob.budget_over") : t("mob.budget_left")) : t("mob.net"))}</div>
          <div class="m-hero-num ${overBudget ? "over" : ""}">${fmtMoney(cap > 0 ? left : net, cap <= 0)}</div>
          <div class="m-hero-meta">${cap > 0 ? esc(t("mob.budget_of", { cap: fmtMoney(cap) })) : esc(`${t("mob.local_txs")}: ${Number(d.tx_count || 0)}`)}</div>
        </div>
        ${renderStatusPill()}
      </div>
      ${cap > 0 ? `<div class="m-ruler"><i class="fixed" style="width:${pctFixed}%"></i><i class="${overBudget ? "over" : "flex"}" style="width:${overBudget ? 100 - pctFixed : pctFlex}%"></i></div>` : `<div style="height:12px"></div>`}
      <div class="m-hero-stats">
        <div><small>${esc(t("mob.spent"))}</small><strong>${fmtMoney(spent)}</strong></div>
        <div><small>${esc(t("mob.income"))}</small><strong>${fmtMoney(income)}</strong></div>
        <div><small>${esc(t("mob.net"))}</small><strong>${fmtMoney(net, true)}</strong></div>
      </div>
    </section>

    ${conflicts > 0 ? `<button type="button" class="m-alert-strip bad" data-m-tab="more"><span>${esc(t("mob.conflicts_n", { n: conflicts }))}</span>${ICONS.chev}</button>` : ""}
    ${uncat > 0 ? `<button type="button" class="m-alert-strip" id="m-jump-review"><span>${esc(t("mob.needs_review_n", { n: uncat }))}</span>${ICONS.chev}</button>` : ""}

    ${cats.length ? `
    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.top_categories"))}</span><button type="button" class="text-link" data-m-tab="plan">${esc(t("mob.see_all"))}</button></div>
      <div class="m-card-list">
        ${cats.slice(0, 4).map(c => {
          const catObj = catInfo(c.id);
          const b = Number(catObj.monthly_budget || 0);
          const denom = b > 0 ? b : maxCat;
          const pct = Math.min(100, (Number(c.spent || 0) / denom) * 100);
          const isOver = b > 0 && Number(c.spent || 0) > b;
          return `<div class="m-prog-row">
            <div class="m-prog-top">
              <strong style="display:flex;align-items:center;gap:7px"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i>${esc(c.name)}</strong>
              <span class="m-prog-meta">${fmtMoney(c.spent || 0)}${b > 0 ? ` / ${fmtMoney(b)}` : ""}</span>
            </div>
            <div class="m-bar"><i style="width:${pct}%;background:${isOver ? "var(--m-danger)" : esc(c.color || "#3b82f6")}"></i></div>
          </div>`;
        }).join("")}
      </div>
    </section>` : ""}

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.recent_activity"))}</span><button type="button" class="text-link" data-m-tab="activity">${esc(t("mob.see_all"))}</button></div>
      ${renderGroupedTxList(recent)}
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
    <div class="m-page-head">
      <div><h1 class="m-title">${esc(t("mob.tab_activity"))}</h1></div>
      ${renderStatusPill()}
    </div>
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

/* ============ TAB 3: PLAN (Budget | Charts | Recurring) ============ */
function renderDonutSvg(cats, total) {
  const r = 56, c = 2 * Math.PI * r;
  let off = 0;
  if (!total || !cats.length) {
    return `<svg viewBox="0 0 148 148"><circle cx="74" cy="74" r="${r}" fill="none" stroke="var(--m-surface)" stroke-width="18"/></svg>`;
  }
  const segs = cats.slice(0, 7).map(item => {
    const frac = Math.max(0, Number(item.spent || 0)) / total;
    const len = frac * c;
    const s = `<circle cx="74" cy="74" r="${r}" fill="none" stroke="${esc(item.color || "#3b82f6")}" stroke-width="18" stroke-dasharray="${len.toFixed(2)} ${c.toFixed(2)}" stroke-dashoffset="${(-off).toFixed(2)}" transform="rotate(-90 74 74)"/>`;
    off += len;
    return s;
  }).join("");
  return `<svg viewBox="0 0 148 148"><circle cx="74" cy="74" r="${r}" fill="none" stroke="var(--m-surface)" stroke-width="18"/>${segs}</svg>`;
}

function renderPlanTab() {
  const d = mState.dashboard || {};
  const cats = d.categories || [];
  const totalSpent = Number(d.spending || 0);
  const seg = mState.planSeg;
  let content = "";

  if (seg === "charts") {
    const an = mState.cache.analytics || {};
    const trend = Array.isArray(an.monthly_trend) ? an.monthly_trend.slice(-6) : [];
    const maxVal = Math.max(1, ...trend.map(x => Math.max(Number(x.income || 0), Number(x.spend || x.spending || 0))));
    const barW = 22, gap = 18, baseY = 128, chartH = 100;
    const svgW = Math.max(280, trend.length * (barW * 2 + gap) + 12);
    const bars = trend.map((m, i) => {
      const x = 12 + i * (barW * 2 + gap);
      const hi = Math.max(2, (Number(m.income || 0) / maxVal) * chartH);
      const hs = Math.max(2, (Number(m.spend || m.spending || 0) / maxVal) * chartH);
      const lbl = String(m.month || "").slice(5);
      return `<rect x="${x}" y="${baseY - hi}" width="${barW - 2}" height="${hi}" rx="4" fill="#10b981"/>
              <rect x="${x + barW}" y="${baseY - hs}" width="${barW - 2}" height="${hs}" rx="4" fill="#3b82f6"/>
              <text x="${x + barW - 2}" y="${baseY + 16}" text-anchor="middle" fill="var(--m-ink-3)" font-size="11">${esc(lbl)}</text>`;
    }).join("");

    content = `
      <section class="m-section">
        <div class="m-section-head"><span>${esc(t("mob.category_share"))}</span></div>
        <div class="m-card">
          <div class="m-donut-wrap">
            <div class="m-donut-box">
              ${renderDonutSvg(cats, totalSpent)}
              <div class="m-donut-center"><strong>${fmtMoney(totalSpent)}</strong><span>${esc(t("mob.spent"))}</span></div>
            </div>
            <div style="display:grid;gap:7px">
              ${cats.slice(0, 5).map(c => {
                const pct = totalSpent > 0 ? Math.round((Number(c.spent || 0) / totalSpent) * 100) : 0;
                return `<div style="display:flex;justify-content:space-between;align-items:center;gap:6px;font-size:12.5px">
                  <span style="display:flex;align-items:center;gap:6px;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap"><i class="m-cat-dot" style="background:${esc(c.color || "#3b82f6")}"></i>${esc(c.name)}</span>
                  <strong class="num" style="color:var(--m-ink-2)">${pct}%</strong>
                </div>`;
              }).join("")}
            </div>
          </div>
        </div>
      </section>
      ${trend.length ? `
      <section class="m-section">
        <div class="m-section-head"><span>${esc(t("mob.income_vs_spend"))}</span></div>
        <div class="m-card">
          <svg class="m-chart-svg" viewBox="0 0 ${svgW} 152">${bars}</svg>
          <div style="display:flex;gap:14px;font-size:11.5px;color:var(--m-ink-2);margin-top:8px">
            <span style="display:inline-flex;align-items:center;gap:5px"><i class="m-cat-dot" style="background:#10b981"></i>${esc(t("mob.income"))}</span>
            <span style="display:inline-flex;align-items:center;gap:5px"><i class="m-cat-dot" style="background:#3b82f6"></i>${esc(t("mob.spent"))}</span>
          </div>
        </div>
      </section>` : ""}
    `;
  } else if (seg === "recurring") {
    const rec = mState.txs.filter(x => x.is_recurring && !x.is_hidden);
    content = rec.length
      ? `<div class="m-card-list">${rec.map(renderTxRow).join("")}</div>`
      : `<div class="m-card m-empty">${esc(t("mob.no_recurring"))}</div>`;
  } else {
    const rows = mState.categories.filter(c => c.id !== "income" && c.id !== "transfer");
    const spentMap = Object.fromEntries(cats.map(c => [c.id, Number(c.spent || 0)]));
    content = `<div class="m-card-list">${rows.map(c => {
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
    }).join("")}</div>`;
  }

  return `
    <div class="m-page-head">
      <div><h1 class="m-title">${esc(t("mob.tab_plan"))}</h1></div>
      ${renderCycleBar()}
    </div>
    <div class="m-seg">
      <button type="button" class="${seg === "budget" ? "active" : ""}" data-m-plan-seg="budget">${esc(t("mob.seg_budget"))}</button>
      <button type="button" class="${seg === "charts" ? "active" : ""}" data-m-plan-seg="charts">${esc(t("mob.seg_charts"))}</button>
      <button type="button" class="${seg === "recurring" ? "active" : ""}" data-m-plan-seg="recurring">${esc(t("mob.seg_recurring"))}</button>
    </div>
    ${content}
  `;
}

/* ============ TAB 4: WEALTH (Overview | Invest | Accounts | Loans) ============ */
function renderInvTrendSvg(points) {
  if (!points || points.length < 2) return `<div class="m-empty">${esc(t("mob.no_holdings"))}</div>`;
  const vals = points.map(p => Number(p.total || p.value || 0));
  const min = Math.min(...vals), max = Math.max(...vals), span = Math.max(1, max - min);
  const w = 320, h = 136, pad = 12;
  const pts = vals.map((v, i) => {
    const x = pad + (i / (vals.length - 1)) * (w - pad * 2);
    const y = pad + (1 - (v - min) / span) * (h - pad * 2);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  const area = `${pad},${h - pad} ${pts.join(" ")} ${w - pad},${h - pad}`;
  const up = vals[vals.length - 1] >= vals[0];
  const color = up ? "#10b981" : "#fb7185";
  return `<svg class="m-chart-svg" viewBox="0 0 ${w} ${h}">
    <defs><linearGradient id="mInvG" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="${color}" stop-opacity="0.28"/><stop offset="100%" stop-color="${color}" stop-opacity="0"/></linearGradient></defs>
    <polygon points="${area}" fill="url(#mInvG)"/>
    <polyline points="${pts.join(" ")}" fill="none" stroke="${color}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>
  </svg>`;
}

function renderWealthTab() {
  const seg = mState.wealthSeg;
  const w = mState.cache.wealth || null;
  const inv = mState.cache.investments || null;
  const recv = mState.cache.receivables || null;
  let content = "";

  if (seg === "invest") {
    const series = inv?.daily_totals || inv?.points || [];
    const positions = w?.positions || [];
    const stockTotal = Number(w?.stock_total || 0);
    content = `
      <div class="m-kpi-row">
        <div class="m-kpi-box"><small>${esc(t("mob.investments"))}</small><strong>${fmtMoney(stockTotal)}</strong></div>
        <div class="m-kpi-box"><small>${esc(t("mob.holdings_count"))}</small><strong>${positions.length}</strong></div>
      </div>
      <section class="m-section">
        <div class="m-card">${renderInvTrendSvg(series)}</div>
      </section>
      <section class="m-section">
        ${positions.length ? `<div class="m-card-list">${positions.map(p => {
          const pnl = Number(p.unrealized_pnl || 0);
          return `<div class="m-row plain">
            <div class="m-row-main">
              <div class="m-row-title">${esc(p.symbol || p.name)}</div>
              <div class="m-row-sub">${fmtQty(p.quantity)} sh · ${esc(p.asset_class || "Stock")} · ${esc(p.account_name || p.broker || "")}</div>
            </div>
            <div class="m-row-end">
              <div class="m-amt">${fmtMoney(p.market_value_eur || p.market_value || 0)}</div>
              <div class="m-sub" style="margin-top:1px;color:${pnl >= 0 ? "var(--m-good)" : "var(--m-danger)"}">${fmtMoney(pnl, true)}</div>
            </div>
          </div>`;
        }).join("")}</div>` : `<div class="m-card m-empty">${esc(t("mob.no_holdings"))}</div>`}
      </section>
    `;
  } else if (seg === "accounts") {
    const paired = Boolean(mState.summary.paired_url);
    content = `
      <div style="display:flex;justify-content:flex-end;margin-bottom:10px">
        <button type="button" class="m-btn sm primary" id="m-add-acct-btn">+ ${esc(t("mob.add_account"))}</button>
      </div>
      <div class="m-card-list">
        ${mState.accounts.map(a => {
          const isBank = a.provider !== "manual";
          const paused = Boolean(a.sync_paused);
          return `<div class="m-row">
            <span class="m-ico-sq">${esc((a.currency || "E").slice(0, 1))}</span>
            <div class="m-row-main">
              <div class="m-row-title">${esc(a.name)}</div>
              <div class="m-row-sub">
                <span>${esc(isBank ? (paused ? t("mob.paused") : t("mob.acct_synced")) : t("mob.acct_manual"))}</span>
                <span>· ${esc(t("mob.acct_txs", { n: a.tx_count || 0 }))}</span>
              </div>
            </div>
            <div class="m-row-end" style="display:grid;gap:4px;justify-items:end">
              <div class="m-amt ${Number(a.balance || 0) >= 0 ? "pos" : "neg"}">${fmtMoney(a.balance || 0, false, a.currency)}</div>
              ${isBank && paired ? `<div style="display:flex;gap:4px">
                <button type="button" class="m-btn sm" data-m-acct-pause="${esc(a.id)}" data-paused="${paused ? "1" : "0"}">${esc(paused ? t("mob.resume_sync") : t("mob.pause_sync"))}</button>
                <button type="button" class="m-btn sm primary" data-m-acct-sync="${esc(a.id)}">${esc(t("mob.sync_one"))}</button>
              </div>` : ""}
            </div>
          </div>`;
        }).join("")}
      </div>
    `;
  } else if (seg === "loans") {
    const items = recv?.receivables || recv?.items || [];
    content = `
      <div class="m-note-banner" style="margin-bottom:12px">${esc(t("mob.loans_note"))}</div>
      ${items.length ? `<div class="m-card-list">${items.map(r => {
        const repaid = r.status === "repaid";
        return `<div class="m-row plain">
          <div class="m-row-main">
            <div class="m-row-title">${esc(r.borrower_name || "Loan")}</div>
            <div class="m-row-sub">${esc(r.lent_date || "")} · <span class="m-badge ${repaid ? "ok" : "pending"}">${esc(repaid ? t("mob.repaid_badge") : t("mob.loan_badge"))}</span></div>
          </div>
          <div class="m-row-end"><div class="m-amt">${fmtMoney(r.amount || 0, false, r.currency)}</div></div>
        </div>`;
      }).join("")}</div>` : `<div class="m-card m-empty">${esc(t("mob.no_loans"))}</div>`}
    `;
  } else {
    if (!w) {
      content = `<div class="m-card m-empty"><strong>${esc(t("mob.net_worth"))}</strong><div>${esc(t("mob.no_data_sync"))}</div></div>`;
    } else {
      const cash = Number(w.cash_total || 0);
      const stock = Number(w.stock_total || 0);
      const debt = Number(w.liabilities_total || 0);
      const totalPos = Math.max(1, cash + stock);
      const targets = w.allocation || w.targets || [];
      content = `
        <section class="m-hero">
          <div class="m-hero-kicker">${esc(t("mob.net_worth"))}</div>
          <div class="m-hero-num">${fmtMoney(w.net_worth || 0)}</div>
          <div class="m-alloc-bar">
            <i style="width:${(cash / totalPos) * 100}%;background:#93c5fd"></i>
            <i style="width:${(stock / totalPos) * 100}%;background:#34d399"></i>
          </div>
          <div class="m-hero-stats">
            <div><small>${esc(t("mob.cash"))}</small><strong>${fmtMoney(cash)}</strong></div>
            <div><small>${esc(t("mob.investments"))}</small><strong>${fmtMoney(stock)}</strong></div>
            <div><small>${esc(t("mob.debt"))}</small><strong>${fmtMoney(debt)}</strong></div>
          </div>
        </section>
        ${Array.isArray(targets) && targets.length ? `
        <section class="m-section">
          <div class="m-section-head"><span>${esc(t("mob.rebalance"))}</span></div>
          <div class="m-card-list">${targets.map(a => `
            <div class="m-prog-row">
              <div class="m-prog-top">
                <strong>${esc(a.asset_class || a.name)}</strong>
                <span class="m-prog-meta">${Number(a.actual_pct || 0).toFixed(1)}% / ${Number(a.target_pct || 0).toFixed(0)}%</span>
              </div>
              <div class="m-bar"><i style="width:${Math.min(100, Number(a.actual_pct || 0))}%;background:#3b82f6"></i></div>
            </div>`).join("")}</div>
        </section>` : ""}
      `;
    }
  }

  return `
    <div class="m-page-head"><div><h1 class="m-title">${esc(t("mob.tab_wealth"))}</h1></div></div>
    <div class="m-seg">
      <button type="button" class="${seg === "overview" ? "active" : ""}" data-m-w-seg="overview">${esc(t("mob.seg_overview"))}</button>
      <button type="button" class="${seg === "invest" ? "active" : ""}" data-m-w-seg="invest">${esc(t("mob.seg_invest"))}</button>
      <button type="button" class="${seg === "accounts" ? "active" : ""}" data-m-w-seg="accounts">${esc(t("mob.seg_accounts"))}</button>
      <button type="button" class="${seg === "loans" ? "active" : ""}" data-m-w-seg="loans">${esc(t("mob.seg_loans"))}</button>
    </div>
    ${content}
  `;
}

/* ============ TAB 5: MORE (Connections, Sync, Settings) ============ */
function renderMoreTab() {
  const s = mState.summary;
  const paired = Boolean(s.paired_url);
  const intg = mState.cache.integrations || {};
  const eb = intg.enable_banking || {};
  const et = intg.etoro || {};
  const pref = getThemePref();
  const lang = getLang();
  const conflicts = mState.conflicts || [];

  return `
    <div class="m-page-head"><div><h1 class="m-title">${esc(t("mob.tab_more"))}</h1></div>${renderStatusPill()}</div>

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.connections_title"))}</span></div>
      <div class="m-card" style="display:grid;gap:12px">
        ${paired ? `
          <div class="m-conflict-row"><span><strong>Enable Banking</strong></span><span class="m-badge ${eb.configured ? "ok" : "muted"}">${esc(eb.configured ? t("mob.connected") : t("mob.not_configured"))}</span></div>
          <div class="m-conflict-row"><span><strong>eToro</strong></span><span class="m-badge ${et.configured ? "ok" : "muted"}">${esc(et.configured ? t("mob.connected") : t("mob.not_configured"))}</span></div>
          <button type="button" class="m-btn primary" id="m-sync-conn-btn" ${mState.syncingConn ? "disabled" : ""}>${esc(mState.syncingConn ? t("mob.syncing_connections") : t("mob.sync_connections"))}</button>
        ` : `<div class="m-note-banner">${esc(t("mob.pair_first_conn"))}</div>`}
      </div>
    </section>

    ${conflicts.length ? `
    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.conflicts_title"))} (${conflicts.length})</span></div>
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
      <div class="m-section-head"><span>${esc(t("mob.paired_desktop"))}</span></div>
      <div class="m-card" style="display:grid;gap:10px">
        <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:8px">
          <div>
            <strong style="font-size:15.5px">${esc(paired ? (s.paired_host || s.paired_url) : t("mob.not_paired"))}</strong>
            <div class="m-sub">${esc(paired ? `${t("mob.last_sync")}: ${shortTime(s.last_sync_at)}` : t("mob.not_paired_sub"))}</div>
          </div>
          ${paired && s.paired_cert_fp ? `<span class="m-badge ok">${esc(t("mob.pin_verified"))}</span>` : ""}
        </div>
        ${paired ? `<button type="button" class="m-btn primary" id="m-sync-now-btn" ${mState.syncing ? "disabled" : ""}>${esc(mState.syncing ? t("mob.syncing") : t("mob.sync_now"))}</button>` : ""}
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px">
          <button type="button" class="m-btn" id="m-qr-scan-btn">${ICONS.qr}<span>${esc(t("mob.scan_qr"))}</span></button>
          <button type="button" class="m-btn" id="m-scan-btn" ${mState.scanning ? "disabled" : ""}>${esc(mState.scanning ? t("mob.scanning") : t("mob.scan_wifi"))}</button>
        </div>
        ${mState.discovered.length ? `<div class="m-card-list" style="margin-top:4px">${mState.discovered.map((srv, i) => `
          <button type="button" class="m-row plain" data-m-pick-srv="${i}">
            <div class="m-row-main"><div class="m-row-title">${esc(srv.instance_name || srv.host)}</div><div class="m-row-sub">${esc(srv.url)}</div></div>
            ${ICONS.chev}
          </button>`).join("")}</div>` : (mState.scanDiag ? `<div class="m-fp">${esc(mState.scanDiag)}</div>` : "")}
        <details style="margin-top:2px">
          <summary style="cursor:pointer;font-size:13px;font-weight:600;color:var(--m-ink-2);padding:6px 0">${esc(t("mob.pair_manual"))}</summary>
          <form id="m-pair-form" style="display:grid;gap:10px;margin-top:8px">
            <input class="m-input" name="url" id="m-pair-url" type="url" placeholder="https://192.168.1.20:17421" value="${esc(s.paired_url)}" required>
            <input class="m-input" name="pin" id="m-pair-pin" type="text" placeholder="${esc(t("mob.pin_ph"))}" value="${esc(s.paired_cert_fp)}">
            <button class="m-btn primary" type="submit">${esc(t("mob.pair_save"))}</button>
          </form>
        </details>
        ${paired ? `<button type="button" class="m-btn danger" id="m-disconnect-btn">${esc(t("mob.disconnect"))}</button>` : ""}
      </div>
    </section>

    <section class="m-section">
      <div class="m-section-head"><span>${esc(t("mob.sec_display"))}</span></div>
      <div class="m-card" style="display:grid;gap:12px">
        <div class="m-seg" style="margin-bottom:0">
          ${["system", "light", "dark"].map(k => `<button type="button" class="${pref === k ? "active" : ""}" data-m-theme="${k}">${esc(t(`mob.theme_${k}`))}</button>`).join("")}
        </div>
        <select class="m-select" id="m-lang-select">${LANG_OPTIONS.map(o => `<option value="${o.id}" ${lang === o.id ? "selected" : ""}>${esc(o.label)}</option>`).join("")}</select>
      </div>
    </section>

    <section class="m-section">
      <div class="m-card-list">
        <label class="m-toggle-switch">
          <span>${esc(t("mob.hide_amounts"))}</span>
          <span class="m-switch"><input type="checkbox" id="m-privacy-switch" ${isHiddenAmounts() ? "checked" : ""}><span></span></span>
        </label>
      </div>
    </section>
  `;
}

function renderMobileApp() {
  const root = document.getElementById("mobile-shell");
  if (!root) return;
  const eff = resolveTheme();
  const badge = Number(mState.summary.pending_conflicts || 0) || Number(mState.summary.pending_uploads || 0) || 0;
  const tabs = [
    ["overview", t("mob.tab_overview"), ICONS.home, ICONS.homeAct, 0],
    ["activity", t("mob.tab_activity"), ICONS.list, ICONS.listAct, 0],
    ["plan", t("mob.tab_plan"), ICONS.plan, ICONS.planAct, 0],
    ["wealth", t("mob.tab_wealth"), ICONS.wealth, ICONS.wealthAct, 0],
    ["more", t("mob.tab_more"), ICONS.more, ICONS.more, badge],
  ];
  const body = mState.tab === "activity" ? renderActivityTab()
    : (mState.tab === "plan" ? renderPlanTab()
    : (mState.tab === "wealth" ? renderWealthTab()
    : (mState.tab === "more" ? renderMoreTab()
    : renderOverviewTab())));

  const showFab = mState.tab === "overview" || mState.tab === "activity";
  root.innerHTML = `
    <header class="m-topbar">
      <div class="m-topbar-brand">
        <span class="brand-mark" style="width:26px;height:26px;border-radius:7px" aria-hidden="true">
          <svg viewBox="0 0 64 64" fill="none"><rect width="64" height="64" rx="16" fill="#f2ece1"/><path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="3.8" stroke-linejoin="round" stroke-linecap="round"/><path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/><path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/></svg>
        </span>
        <span>${esc(getBrandName())}</span>
      </div>
      <div class="m-topbar-actions">
        ${mState.summary.paired_url ? `<button type="button" class="m-icon-btn ${mState.syncing ? "m-spin" : ""}" id="m-top-sync" aria-label="${esc(t("mob.sync_now"))}">${ICONS.sync}</button>` : ""}
        <button type="button" class="m-icon-btn" id="m-btn-privacy" aria-pressed="${isHiddenAmounts() ? "true" : "false"}" aria-label="${esc(t("mob.hide_amounts"))}">${isHiddenAmounts() ? ICONS.eyeOff : ICONS.eye}</button>
        <button type="button" class="m-icon-btn" id="m-btn-theme" aria-label="${esc(t("mob.appearance"))}">${eff === "dark" ? ICONS.sun : ICONS.moon}</button>
      </div>
    </header>
    <main class="m-main">${body}</main>
    ${showFab ? `<button type="button" class="m-fab" id="m-fab-add" aria-label="${esc(t("mob.new_tx"))}">${ICONS.plus}</button>` : ""}
    <nav class="m-tabbar" aria-label="Navigation">
      ${tabs.map(([id, lbl, ico, icoAct, b]) => `
        <button type="button" class="m-tab ${mState.tab === id ? "active" : ""}" data-m-tab="${id}" aria-current="${mState.tab === id ? "page" : "false"}">
          ${mState.tab === id ? icoAct : ico}<span>${esc(lbl)}</span>${b ? `<span class="m-tab-badge">${b}</span>` : ""}
        </button>`).join("")}
    </nav>
    <div class="m-scrim" id="m-scrim"></div>
    <section class="m-sheet" id="m-sheet" role="dialog" aria-modal="true" aria-hidden="true"></section>
  `;
  bindMobileEvents(root);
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

function openTxSheet(existing = null) {
  const isEdit = Boolean(existing);
  const isAutoSynced = isEdit && !String(existing.external_id || "").startsWith("manual-");
  let signMode = isEdit && Number(existing.amount) > 0 ? "income" : "expense";
  let pickedCat = existing?.category_id || "other";
  const absVal = isEdit ? Math.abs(Number(existing.amount || 0)).toFixed(2) : "";
  const accts = mState.accounts.length ? mState.accounts : [{ id: "manual-main", name: "Main Account", currency: "EUR" }];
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

function openDesktopLoginSheet(base, expectedPin, errMsg = "") {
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
          if (!r.ok) return openDesktopLoginSheet(base, expectedPin, r.json?.error || `HTTP ${r.status}`);
          if (r.json?.mfa_required && r.json?.challenge_token) { ch = r.json.challenge_token; document.getElementById("m-mfa-wrap").hidden = false; f.code.focus(); return; }
          if (r.json?.session_token) await invoke("mobile_set_config", { key: "paired_session_token", value: r.json.session_token });
          closeMobileSheet();
          await runDesktopSync();
        } catch (err) { openDesktopLoginSheet(base, expectedPin, err?.message || String(err)); }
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
      if (u.startsWith("http://") || u.startsWith("https://")) return { url: u, certFp: String(o.cert_fp || "").trim(), token: String(o.token || "").trim() };
    } catch {}
    return null;
  }
  return (txt.startsWith("http://") || txt.startsWith("https://")) ? { url: txt.replace(/\/+$/, ""), certFp: "", token: "" } : null;
}

async function applyPairingFromQr(raw) {
  const p = parsePairingQrPayload(raw);
  if (!p) { mToast(t("mob.qr_invalid")); return false; }
  stopQrScanner(); closeMobileSheet();
  let host = p.url; try { host = new URL(p.url).host; } catch {}
  await invoke("mobile_set_config", { key: "paired_url", value: p.url });
  await invoke("mobile_set_config", { key: "paired_cert_fp", value: p.certFp });
  if (p.token) await invoke("mobile_set_config", { key: "paired_token", value: p.token });
  await invoke("mobile_set_config", { key: "paired_host", value: host });
  await refreshMobileData(); renderMobileApp();
  mToast(t("mob.qr_paired", { host }));
  await runDesktopSync();
  return true;
}

function openQrScannerSheet() {
  stopQrScanner();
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

    // 1. Push outbox
    const outbox = await invoke("mobile_pending_outbox");
    let pushed = 0;
    if (Array.isArray(outbox) && outbox.length > 0) {
      const pushRes = await pinnedFetch("POST", `${base}/api/sync/push`, { token, sessionToken, expectedCertFp: activePin, body: { device_id: mState.summary.device_id, device_name: "Android", transactions: outbox } });
      if (pushRes.status === 401) needsLogin = { base, pin: activePin };
      else if (!pushRes.ok) throw new Error(pushRes.json?.error || `Push failed (HTTP ${pushRes.status})`);
      else {
        pushed = outbox.length;
        if (Number(pushRes.json?.conflict_count || 0) === 0) await invoke("mobile_mark_synced", { syncIds: outbox.map(r => r.sync_id), conflictSyncIds: [] });
      }
    }

    // 2. Pull ALL pages
    if (!needsLogin) {
      let cursor = mState.summary.last_cursor || "", totalPulled = 0, totalConflicts = 0;
      for (let p = 0; p < 50; p++) {
        const pullRes = await pinnedFetch("GET", `${base}/api/sync/pull?since=${encodeURIComponent(cursor)}&limit=200`, { token, sessionToken, expectedCertFp: activePin });
        if (pullRes.status === 401) { needsLogin = { base, pin: activePin }; break; }
        if (!pullRes.ok) throw new Error(pullRes.json?.error || `Pull failed (HTTP ${pullRes.status})`);
        const pd = pullRes.json || {};
        const ap = await invoke("mobile_apply_pull", { peerDeviceId: pd.server_device_id || "desktop", peerName: mState.summary.paired_host || "Desktop", transactions: pd.transactions || [] });
        totalPulled += Number(ap?.inserted || 0) + Number(ap?.merged || 0);
        totalConflicts += Number(ap?.conflicts || 0);
        if (pd.next_cursor) { cursor = pd.next_cursor; await invoke("mobile_set_cursor", { cursor }); }
        if (!pd.has_more || !(pd.transactions || []).length) break;
      }

      // 3. Mirror desktop metadata & rich views into offline cache
      if (!needsLogin) {
        const opts = { token, sessionToken, expectedCertFp: activePin };
        const [acctsR, catsR, setR, txMetaR, dashR, anR, wR, invR, recvR, intgR] = await Promise.all([
          pinnedFetch("GET", `${base}/api/accounts`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/categories`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/settings`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/transactions?date_from=2000-01-01&date_to=2099-12-31`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/dashboard`, opts).catch(() => null),
          pinnedFetch("GET", `${base}/api/analytics?range=6m`, opts).catch(() => null),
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
        if (txMetaR?.ok && Array.isArray(txMetaR.json?.transactions)) await invoke("mobile_sync_splits", { transactions: txMetaR.json.transactions }).catch(() => {});
        if (dashR?.ok) await saveCache("dashboard", dashR.json);
        if (anR?.ok) await saveCache("analytics", anR.json);
        if (wR?.ok) await saveCache("wealth", wR.json);
        if (invR?.ok) await saveCache("investments", invR.json);
        if (recvR?.ok) await saveCache("receivables", recvR.json);
        if (intgR?.ok) await saveCache("integrations", intgR.json);
        if (setR?.ok) await saveCache("settings", setR.json);
        await invoke("mobile_set_config", { key: "last_sync_at", value: new Date().toISOString() });
        await refreshMobileData();
        mToast(totalConflicts > 0 ? t("mob.sync_done_conf", { pushed, pulled: totalPulled, conflicts: totalConflicts }) : t("mob.sync_done", { pushed, pulled: totalPulled }));
      }
    }
  } catch (err) { mToast(err?.message || String(err)); }
  finally { mState.syncing = false; renderMobileApp(); }
  if (needsLogin) openDesktopLoginSheet(needsLogin.base, needsLogin.pin);
}

function bindMobileEvents(root) {
  root.querySelectorAll("[data-m-tab]").forEach(btn => { btn.onclick = () => { mState.tab = btn.dataset.mTab; renderMobileApp(); window.scrollTo(0, 0); }; });
  root.querySelectorAll("[data-m-plan-seg]").forEach(btn => { btn.onclick = () => { mState.planSeg = btn.dataset.mPlanSeg; renderMobileApp(); }; });
  root.querySelectorAll("[data-m-w-seg]").forEach(btn => { btn.onclick = () => { mState.wealthSeg = btn.dataset.mWSeg; renderMobileApp(); }; });
  root.querySelectorAll("[data-m-cycle]").forEach(btn => {
    btn.onclick = async () => { mState.month = shiftMonth(mState.month, Number(btn.dataset.mCycle)); await refreshMobileData(); renderMobileApp(); };
  });
  root.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
    btn.onclick = () => { const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx); if (tx) openTxSheet(tx); };
  });
  root.querySelectorAll("[data-m-conflict]").forEach(btn => { btn.onclick = () => openConflictSheet(btn.dataset.mConflict); });
  root.querySelectorAll("[data-m-filter]").forEach(btn => { btn.onclick = () => { mState.filter = btn.dataset.mFilter; renderMobileApp(); }; });
  root.querySelectorAll("[data-m-theme]").forEach(btn => { btn.onclick = () => { applyMobileTheme(btn.dataset.mTheme); renderMobileApp(); }; });

  const jumpRev = document.getElementById("m-jump-review");
  if (jumpRev) jumpRev.onclick = () => { mState.tab = "activity"; mState.filter = "review"; renderMobileApp(); };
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
  const syncBtn = document.getElementById("m-sync-now-btn");
  if (syncBtn) syncBtn.onclick = runDesktopSync;
  const syncConnBtn = document.getElementById("m-sync-conn-btn");
  if (syncConnBtn) syncConnBtn.onclick = syncDesktopConnections;
  const qrBtn = document.getElementById("m-qr-scan-btn");
  if (qrBtn) qrBtn.onclick = openQrScannerSheet;
  const addAcctBtn = document.getElementById("m-add-acct-btn");
  if (addAcctBtn) addAcctBtn.onclick = openNewAccountSheet;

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
    for (const k of ["paired_url", "paired_token", "paired_session_token", "paired_cert_fp", "paired_host"]) {
      await invoke("mobile_set_config", { key: k, value: "" });
    }
    await refreshMobileData(); renderMobileApp(); mToast(t("mob.disconnect_confirm"));
  };
  const langSel = document.getElementById("m-lang-select");
  if (langSel) langSel.onchange = () => { setLang(langSel.value); renderMobileApp(); };
  const privSw = document.getElementById("m-privacy-switch");
  if (privSw) privSw.onchange = () => { setHiddenAmounts(privSw.checked); renderMobileApp(); };
}

export async function bootMobileStandalone() {
  document.documentElement.classList.add("is-mobile-standalone");
  const root = document.getElementById("mobile-shell");
  if (root) root.hidden = false;
  applyMobileTheme(getThemePref());
  await refreshMobileData();
  renderMobileApp();
}
