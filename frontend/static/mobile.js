/* Finora — Standalone Android Offline-First Client (Tauri mobile + finora-core)
 * Connects directly to Rust `finora-core` commands without MCP, HTTP server, or bank keys.
 * Styled to Apple HIG mobile conventions (bottom tab bar, sheets, grabbers, inset groups).
 */
import { LANG_OPTIONS, getLang, setLang, getBrandName, getDateLocale, t } from "./i18n.js?v=2.26.43";

const mState = {
  tab: "overview",
  summary: { device_id: "", pending_uploads: 0, pending_conflicts: 0, total_transactions: 0, last_sync_at: "", paired_url: "", paired_host: "", paired_cert_fp: "" },
  dashboard: { month: "", income: 0, spending: 0, net_cashflow: 0, tx_count: 0, categories: [] },
  txs: [],
  accounts: [],
  categories: [],
  conflicts: [],
  discovered: [],
  scanDiag: "",
  scanning: false,
  syncing: false,
  search: "",
  filter: "all",
  month: "",
  sheetOpen: false,
  sheetDismiss: null,
};

function invoke(cmd, args = {}) {
  const fn = window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__?.invoke;
  if (!fn) return Promise.reject(new Error("Tauri mobile bridge unavailable"));
  return fn(cmd, args);
}

function esc(v) {
  return String(v ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function localIsoToday() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
function localIsoMonth() {
  return localIsoToday().slice(0, 7);
}
function getThemePref() {
  return localStorage.getItem("finora_theme") || "system";
}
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
  if (meta) meta.setAttribute("content", eff === "dark" ? "#080f1a" : "#f2f4f8");
}
function isHiddenAmounts() {
  return localStorage.getItem("finora_hide_amounts") === "1";
}
function setHiddenAmounts(v) {
  localStorage.setItem("finora_hide_amounts", v ? "1" : "0");
  if (v) document.documentElement.setAttribute("data-privacy", "hidden");
  else document.documentElement.removeAttribute("data-privacy");
}
function fmtMoney(val, showSign = false, cur = "EUR") {
  if (isHiddenAmounts()) {
    const sym = cur === "USD" ? "$" : (cur === "GBP" ? "£" : (cur === "CNY" ? "¥" : "€"));
    return `${sym}••••`;
  }
  const n = Number(val || 0);
  const abs = Math.abs(n).toLocaleString(getDateLocale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  const sym = cur === "USD" ? "$" : (cur === "GBP" ? "£" : (cur === "CNY" ? "¥" : "€"));
  if (n < 0) return `−${sym}${abs}`;
  if (showSign && n > 0) return `+${sym}${abs}`;
  return `${sym}${abs}`;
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
  return mState.categories.find(c => c.id === id) || { id: id || "other", name: id || "Uncategorized", color: "#64748b" };
}
function acctInfo(id) {
  return mState.accounts.find(a => a.id === id) || { id, name: id || "Main Account", currency: "EUR" };
}
function shortTime(iso) {
  if (!iso) return t("mob.never");
  return String(iso).slice(0, 16).replace("T", " ");
}

const ICONS = {
  overview: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V20a1.5 1.5 0 0 1-1.5 1.5h-5V15h-5v6.5h-5A1.5 1.5 0 0 1 3 20z"/></svg>`,
  overviewActive: `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12.64 2.22a1 1 0 0 0-1.28 0l-9 7.5A1 1 0 0 0 2 10.5V20a2.5 2.5 0 0 0 2.5 2.5h4.75a1 1 0 0 0 1-1V16h3.5v5.5a1 1 0 0 0 1 1h4.75A2.5 2.5 0 0 0 22 20v-9.5a1 1 0 0 0-.36-.78z"/></svg>`,
  activity: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>`,
  activityActive: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>`,
  sync: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7v5h-5M4 17v-5h5"/><path d="M18.4 12A7 7 0 0 0 6.3 7.6L4 10M5.6 12a7 7 0 0 0 12.1 4.4L20 14"/></svg>`,
  syncActive: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M20 7v5h-5M4 17v-5h5"/><path d="M18.4 12A7 7 0 0 0 6.3 7.6L4 10M5.6 12a7 7 0 0 0 12.1 4.4L20 14"/></svg>`,
  accounts: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="2.5"/><path d="M3 10h18"/></svg>`,
  accountsActive: `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M5.5 4A3.5 3.5 0 0 0 2 7.5V9h20V7.5A3.5 3.5 0 0 0 18.5 4zM22 11H2v5.5A3.5 3.5 0 0 0 5.5 20h13a3.5 3.5 0 0 0 3.5-3.5zm-15 4a1 1 0 0 1 1-1h3a1 1 0 1 1 0 2H8a1 1 0 0 1-1-1z"/></svg>`,
  settings: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`,
  settingsActive: `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zm9.2 2.4h-1.1a7.4 7.4 0 0 0-.65-1.55l.78-.78a1.5 1.5 0 0 0 0-2.12l-.9-.9a1.5 1.5 0 0 0-2.12 0l-.78.78a7.4 7.4 0 0 0-1.55-.65V4a1.5 1.5 0 0 0-1.5-1.5h-1.26a1.5 1.5 0 0 0-1.5 1.5v1.1a7.4 7.4 0 0 0-1.55.65l-.78-.78a1.5 1.5 0 0 0-2.12 0l-.9.9a1.5 1.5 0 0 0 0 2.12l.78.78a7.4 7.4 0 0 0-.65 1.55H4a1.5 1.5 0 0 0-1.5 1.5v1.26a1.5 1.5 0 0 0 1.5 1.5h1.1c.15.54.37 1.06.65 1.55l-.78.78a1.5 1.5 0 0 0 0 2.12l.9.9a1.5 1.5 0 0 0 2.12 0l.78-.78c.49.28 1.01.5 1.55.65v1.1a1.5 1.5 0 0 0 1.5 1.5h1.26a1.5 1.5 0 0 0 1.5-1.5v-1.1a7.4 7.4 0 0 0 1.55-.65l.78.78a1.5 1.5 0 0 0 2.12 0l.9-.9a1.5 1.5 0 0 0 0-2.12l-.78-.78c.28-.49.5-1.01.65-1.55h1.1a1.5 1.5 0 0 0 1.5-1.5v-1.26a1.5 1.5 0 0 0-1.5-1.5z"/></svg>`,
  eye: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M2.2 10c1.3-2.6 4.2-5 7.8-5s6.5 2.4 7.8 5c-1.3 2.6-4.2 5-7.8 5s-6.5-2.4-7.8-5z"/><circle cx="10" cy="10" r="2.3"/></svg>`,
  eyeOff: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 3l14 14M8.5 8.5a2.3 2.3 0 0 0 3.2 3.2M6.2 6.4C4.4 7.6 3 9.3 2.2 10c1.3 2.6 4.2 5 7.8 5 1.3 0 2.5-.3 3.6-.9M10 5c3.6 0 6.5 2.4 7.8 5-.4.9-1 1.7-1.9 2.5"/></svg>`,
  sun: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10" cy="10" r="3.6"/><path d="M10 2.2v1.8M10 16v1.8M2.2 10H4M16 10h1.8M4.5 4.5l1.3 1.3M14.2 14.2l1.3 1.3M15.5 4.5l-1.3 1.3M5.8 14.2l-1.3 1.3"/></svg>`,
  moon: `<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M16 12A6.5 6.5 0 0 1 8 4a6.8 6.8 0 1 0 8 8z"/></svg>`,
  search: `<svg viewBox="0 0 20 20" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="9" cy="9" r="5.8"/><path d="M13.5 13.5 17 17"/></svg>`,
  plus: `<svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M10 4v12M4 10h12"/></svg>`,
  qr: `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><path d="M14 14h3v3h-3zM20 14v3M14 20h6M18 18h2"/></svg>`,
  chev: `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3.5L10.5 8 6 12.5"/></svg>`,
};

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
  mState.txs = Array.isArray(txs) ? txs : [];
  mState.accounts = Array.isArray(accounts) ? accounts : [];
  mState.categories = Array.isArray(categories) ? categories : [];
  mState.conflicts = Array.isArray(conflicts) ? conflicts : [];
}

function statusPillHtml() {
  const conflicts = Number(mState.summary.pending_conflicts || 0);
  const pending = Number(mState.summary.pending_uploads || 0);
  if (conflicts > 0) return `<button type="button" class="m-status-pill bad" data-m-tab="sync">! ${esc(t("mob.conflicts_n", { n: conflicts }))}</button>`;
  if (pending > 0) return `<button type="button" class="m-status-pill warn" data-m-tab="sync">↑ ${esc(t("mob.pending_n", { n: pending }))}</button>`;
  if (mState.summary.paired_url) return `<button type="button" class="m-status-pill ok" data-m-tab="sync">✓ ${esc(t("mob.synced"))}</button>`;
  return `<span class="m-status-pill neutral">● ${esc(t("mob.offline_ready"))}</span>`;
}

function renderTxRow(tx) {
  const cat = catInfo(tx.category_id);
  const syncBadge = tx.sync_state === "conflict"
    ? `<span class="m-sync-chip conflict">!</span>`
    : (tx.sync_state === "pending" ? `<span class="m-sync-chip pending">↑</span>` : "");
  const hiddenBadge = tx.is_hidden
    ? `<span class="m-sync-chip pending">${esc(t("mob.hidden_badge"))}</span>`
    : "";
  const initial = (tx.merchant_name || "?").trim().slice(0, 1).toUpperCase();
  return `<button type="button" class="m-row" data-m-edit-tx="${esc(tx.sync_id)}" style="${tx.is_hidden ? "opacity:0.52" : ""}">
    <span class="m-row-ico" style="background:${esc(cat.color)}1f;color:${esc(cat.color)}">${esc(initial)}</span>
    <span class="m-row-body">
      <div class="m-row-title">${esc(tx.note || tx.merchant_name)}</div>
      <div class="m-row-sub">
        <span>${esc((tx.booked_at || "").slice(0, 10))}</span>
        <span>· ${esc(cat.name)}</span>
        ${syncBadge}${hiddenBadge}
      </div>
    </span>
    <span class="m-row-end">
      <div class="m-amt ${tx.amount >= 0 ? "pos" : "neg"}">${fmtMoney(tx.amount, tx.amount > 0, tx.currency)}</div>
    </span>
  </button>`;
}

function renderOverviewTab() {
  const d = mState.dashboard || {};
  const cats = d.categories || [];
  const maxCat = Math.max(1, ...cats.map(c => Number(c.spent || 0)));
  const recent = mState.txs.filter(x => !x.is_hidden).slice(0, 5);
  return `
    <div class="m-large-title-row">
      <div>
        <h1 class="m-large-title">${esc(t("mob.tab_overview"))}</h1>
        <p class="m-subtitle num">${esc(d.date_from && d.date_to ? `${d.month || ""} · ${d.date_from} → ${d.date_to}` : (d.month || ""))}</p>
      </div>
      ${statusPillHtml()}
    </div>

    <section class="m-hero-card">
      <div class="m-hero-lbl">${esc(t("mob.net"))}</div>
      <div class="m-hero-val">${fmtMoney(d.net_cashflow || 0, true)}</div>
      <div class="m-hero-metrics">
        <div><small>${esc(t("mob.spent"))}</small><strong>${fmtMoney(d.spending || 0)}</strong></div>
        <div><small>${esc(t("mob.income"))}</small><strong>${fmtMoney(d.income || 0)}</strong></div>
        <div><small>${esc(t("mob.local_txs"))}</small><strong>${Number(mState.summary.total_transactions || 0)}</strong></div>
      </div>
    </section>

    ${cats.length ? `
    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.top_categories"))}</span></div>
      <div class="m-card-flush">
        ${cats.slice(0, 4).map(c => {
          const pct = Math.min(100, (Number(c.spent || 0) / maxCat) * 100);
          return `<div class="m-cat-row">
            <div class="m-cat-top">
              <strong>${esc(c.name)}</strong>
              <span class="num">${fmtMoney(c.spent || 0)}</span>
            </div>
            <div class="m-cat-bar"><i style="width:${pct}%;background:${esc(c.color || "#1d4ed8")}"></i></div>
          </div>`;
        }).join("")}
      </div>
    </section>` : ""}

    <section class="m-group">
      <div class="m-group-title">
        <span>${esc(t("mob.recent_activity"))}</span>
        ${mState.txs.length > 5 ? `<button type="button" class="text-link" data-m-tab="activity">${esc(t("mob.see_all"))}</button>` : ""}
      </div>
      ${recent.length
        ? `<div class="m-card-flush">${recent.map(renderTxRow).join("")}</div>`
        : `<div class="m-card m-empty"><strong>${esc(t("mob.empty_tx"))}</strong><div>${esc(t("mob.empty_tx_sub"))}</div></div>`}
    </section>
  `;
}

function filteredTxs() {
  const q = mState.search.trim().toLowerCase();
  return mState.txs.filter(tx => {
    if (mState.filter === "pending" && tx.sync_state !== "pending") return false;
    if (mState.filter === "conflict" && tx.sync_state !== "conflict") return false;
    if (mState.filter === "hidden" && !tx.is_hidden) return false;
    if (mState.filter !== "hidden" && tx.is_hidden) return false;
    if (mState.filter === "expense" && Number(tx.amount) >= 0) return false;
    if (mState.filter === "income" && Number(tx.amount) <= 0) return false;
    if (!q) return true;
    return `${tx.merchant_name} ${tx.note} ${tx.description} ${catInfo(tx.category_id).name}`.toLowerCase().includes(q);
  });
}

function renderActivityTab() {
  const rows = filteredTxs();
  const filters = [
    ["all", t("mob.filter_all")],
    ["pending", t("mob.filter_pending")],
    ["conflict", t("mob.filter_conflicts")],
    ["expense", t("mob.filter_expense")],
    ["income", t("mob.filter_income")],
    ["hidden", t("mob.filter_hidden")],
  ];
  return `
    <div class="m-large-title-row">
      <div><h1 class="m-large-title">${esc(t("mob.tab_activity"))}</h1></div>
      ${statusPillHtml()}
    </div>
    <div class="m-search-wrap">
      ${ICONS.search}
      <input class="m-search" id="m-search-input" type="search" placeholder="${esc(t("mob.search_ph"))}" value="${esc(mState.search)}">
    </div>
    <div class="m-chips" role="tablist">
      ${filters.map(([k, lbl]) => `<button type="button" class="m-chip ${mState.filter === k ? "active" : ""}" data-m-filter="${k}">${esc(lbl)}</button>`).join("")}
    </div>
    <div id="m-activity-list">
      ${rows.length
        ? `<div class="m-card-flush">${rows.map(renderTxRow).join("")}</div>`
        : `<div class="m-card m-empty"><strong>${esc(t("mob.empty_tx"))}</strong><div>${esc(t("mob.empty_tx_sub"))}</div></div>`}
    </div>
  `;
}

function renderSyncTab() {
  const s = mState.summary;
  const paired = Boolean(s.paired_url);
  const conflicts = mState.conflicts || [];
  return `
    <div class="m-large-title-row">
      <div><h1 class="m-large-title">${esc(t("mob.sync_title"))}</h1></div>
      ${statusPillHtml()}
    </div>

    ${conflicts.length ? `
    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.conflicts_title"))} (${conflicts.length})</span></div>
      <div class="m-card-flush">
        ${conflicts.map(c => {
          const kind = c.conflict_kind === "delete_vs_edit"
            ? t("mob.conflict_del_title")
            : (c.conflict_kind === "bank_duplicate" ? t("mob.conflict_bank_title") : t("mob.conflict_amt_title"));
          const merch = c.local_snapshot?.merchant_name || c.remote_snapshot?.merchant_name || "Transaction";
          return `<button type="button" class="m-row" data-m-conflict="${c.id}">
            <span class="m-row-ico" style="background:var(--m-danger-soft);color:var(--m-danger)">!</span>
            <span class="m-row-body">
              <div class="m-row-title">${esc(merch)}</div>
              <div class="m-row-sub">${esc(kind)} · ${esc(c.peer_device_name || "Desktop")}</div>
            </span>
            <span class="m-row-end" style="color:var(--m-ink-3)">${ICONS.chev}</span>
          </button>`;
        }).join("")}
      </div>
    </section>` : ""}

    <section class="m-group">
      <div class="m-card" style="display:grid;gap:12px">
        <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:10px">
          <div>
            <strong style="font-size:17px">${esc(paired ? (s.paired_host || s.paired_url) : t("mob.not_paired"))}</strong>
            <div style="font-size:13px;color:var(--m-ink-2);margin-top:3px">
              ${esc(paired ? s.paired_url : t("mob.not_paired_sub"))}
            </div>
          </div>
          ${paired ? `<span class="m-status-pill ${s.paired_cert_fp ? "ok" : "neutral"}">${esc(s.paired_cert_fp ? t("mob.pin_verified") : (s.paired_url.startsWith("https://") ? "HTTPS" : t("mob.unencrypted_http")))}</span>` : ""}
        </div>
        ${paired ? `
          <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;padding-top:10px;border-top:0.5px solid var(--m-sep)">
            <div><small style="color:var(--m-ink-2);font-size:11.5px">${esc(t("mob.last_sync"))}</small><div class="num" style="font-size:13.5px;font-weight:600;margin-top:2px">${esc(shortTime(s.last_sync_at))}</div></div>
            <div><small style="color:var(--m-ink-2);font-size:11.5px">${esc(t("mob.filter_pending"))}</small><div class="num" style="font-size:13.5px;font-weight:600;margin-top:2px">${Number(s.pending_uploads || 0)}</div></div>
          </div>
          <button type="button" class="m-btn primary" id="m-sync-now-btn" ${mState.syncing ? "disabled" : ""}>${esc(mState.syncing ? t("mob.syncing") : t("mob.sync_now"))}</button>
          <button type="button" class="m-btn" id="m-qr-scan-btn">${ICONS.qr}<span>${esc(t("mob.scan_qr"))}</span></button>
          <button type="button" class="m-btn danger" id="m-disconnect-btn">${esc(t("mob.disconnect"))}</button>
        ` : `
          <button type="button" class="m-btn primary" id="m-qr-scan-btn">${ICONS.qr}<span>${esc(t("mob.scan_qr"))}</span></button>
        `}
      </div>
    </section>

    <section class="m-group">
      <div class="m-group-title">
        <span>${esc(t("mob.discover_title"))}</span>
        <button type="button" class="m-btn sm" id="m-scan-btn" ${mState.scanning ? "disabled" : ""}>${esc(mState.scanning ? t("mob.scanning") : t("mob.scan_wifi"))}</button>
      </div>
      ${mState.discovered.length ? `
        <div class="m-card-flush">
          ${mState.discovered.map((srv, idx) => `<button type="button" class="m-row m-row-plain" data-m-pick-srv="${idx}">
            <span class="m-row-body">
              <div class="m-row-title">${esc(srv.instance_name || srv.host || srv.ip)}</div>
              <div class="m-row-sub">
                <span>${esc(srv.url)}</span>
                ${srv.tls_cert_fingerprint ? `<span class="m-fp">pin ${esc(srv.tls_cert_fingerprint.slice(0, 8))}…${esc(srv.tls_cert_fingerprint.slice(-4))}</span>` : ""}
              </div>
            </span>
            <span class="m-row-end" style="color:var(--m-accent);font-weight:600">${ICONS.chev}</span>
          </button>`).join("")}
        </div>`
        : `<div class="m-card" style="color:var(--m-ink-2);font-size:13.5px">${esc(t("mob.no_servers"))}${mState.scanDiag ? `<div class="m-fp" style="margin-top:8px">${esc(mState.scanDiag)}</div>` : ""}</div>`}
    </section>

    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.pair_manual"))}</span></div>
      <form class="m-card" id="m-pair-form" style="display:grid;gap:12px">
        <label class="m-field">${esc(t("mob.server_url"))}
          <input class="m-input" name="url" id="m-pair-url" type="url" placeholder="https://192.168.1.20:17421" value="${esc(s.paired_url)}" required>
        </label>
        <label class="m-field">${esc(t("mob.api_token"))}
          <input class="m-input" name="token" type="password" placeholder="Optional">
        </label>
        <label class="m-field">${esc(t("mob.pin_label"))}
          <input class="m-input" name="pin" id="m-pair-pin" type="text" placeholder="${esc(t("mob.pin_ph"))}" value="${esc(s.paired_cert_fp)}">
        </label>
        <button class="m-btn primary" type="submit">${esc(t("mob.pair_save"))}</button>
      </form>
    </section>
  `;
}

function renderAccountsTab() {
  return `
    <div class="m-large-title-row">
      <div><h1 class="m-large-title">${esc(t("mob.accounts_title"))}</h1></div>
      <button type="button" class="m-btn sm primary" id="m-add-acct-btn">+ ${esc(t("mob.add_account"))}</button>
    </div>
    <section class="m-group">
      <div class="m-card-flush">
        ${mState.accounts.map(a => `<div class="m-row">
          <span class="m-row-ico">${esc((a.currency || "E").slice(0, 1))}</span>
          <span class="m-row-body">
            <div class="m-row-title">${esc(a.name)}</div>
            <div class="m-row-sub">
              <span>${esc(a.provider === "manual" ? t("mob.acct_manual") : t("mob.acct_synced"))}</span>
              <span>· ${esc(t("mob.acct_txs", { n: a.tx_count || 0 }))}</span>
            </div>
          </span>
          <span class="m-row-end"><div class="m-amt ${Number(a.balance || 0) >= 0 ? "pos" : "neg"}">${fmtMoney(a.balance || 0, false, a.currency)}</div></span>
        </div>`).join("")}
      </div>
    </section>
  `;
}

function renderSettingsTab() {
  const pref = getThemePref();
  const lang = getLang();
  return `
    <div class="m-large-title-row">
      <div><h1 class="m-large-title">${esc(t("mob.settings_title"))}</h1></div>
    </div>

    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.sec_display"))}</span></div>
      <div class="m-card" style="display:grid;gap:14px">
        <div class="m-field">
          <span>${esc(t("mob.appearance"))}</span>
          <div class="m-seg">
            ${["system", "light", "dark"].map(k => `<button type="button" class="${pref === k ? "active" : ""}" data-m-theme="${k}">${esc(t(`mob.theme_${k}`))}</button>`).join("")}
          </div>
        </div>
        <label class="m-field">${esc(t("mob.language"))}
          <select class="m-select" id="m-lang-select">
            ${LANG_OPTIONS.map(o => `<option value="${o.id}" ${lang === o.id ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
          </select>
        </label>
      </div>
    </section>

    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.sec_privacy"))}</span></div>
      <div class="m-card-flush">
        <label class="m-toggle-switch">
          <span>${esc(t("mob.hide_amounts"))}</span>
          <span class="m-switch"><input type="checkbox" id="m-privacy-switch" ${isHiddenAmounts() ? "checked" : ""}><span></span></span>
        </label>
      </div>
    </section>

    <section class="m-group">
      <div class="m-group-title"><span>${esc(t("mob.sec_vault"))}</span></div>
      <div class="m-card" style="display:grid;gap:10px">
        <div class="m-conflict-row"><span style="color:var(--m-ink-2)">${esc(t("mob.device_id"))}</span><span class="m-fp">${esc((mState.summary.device_id || "").slice(0, 16))}</span></div>
        <div class="m-conflict-row"><span style="color:var(--m-ink-2)">${esc(t("mob.local_txs"))}</span><strong class="num">${Number(mState.summary.total_transactions || 0)}</strong></div>
        <div class="m-conflict-row"><span style="color:var(--m-ink-2)">${esc(t("mob.filter_pending"))}</span><strong class="num">${Number(mState.summary.pending_uploads || 0)}</strong></div>
        <p style="margin:4px 0 0;font-size:12.5px;color:var(--m-ink-2);line-height:1.45">${esc(t("mob.vault_note"))}</p>
      </div>
    </section>
  `;
}

function renderMobileApp() {
  const root = document.getElementById("mobile-shell");
  if (!root) return;
  const eff = resolveTheme();
  const conflictCount = Number(mState.summary.pending_conflicts || 0);
  const pendingCount = Number(mState.summary.pending_uploads || 0);
  const syncBadge = conflictCount > 0 ? conflictCount : (pendingCount > 0 ? pendingCount : 0);

  const tabs = [
    ["overview", t("mob.tab_overview"), ICONS.overview, ICONS.overviewActive, 0],
    ["activity", t("mob.tab_activity"), ICONS.activity, ICONS.activityActive, 0],
    ["sync", t("mob.tab_sync"), ICONS.sync, ICONS.syncActive, syncBadge],
    ["accounts", t("mob.tab_accounts"), ICONS.accounts, ICONS.accountsActive, 0],
    ["settings", t("mob.tab_settings"), ICONS.settings, ICONS.settingsActive, 0],
  ];

  const body = mState.tab === "activity" ? renderActivityTab()
    : (mState.tab === "sync" ? renderSyncTab()
    : (mState.tab === "accounts" ? renderAccountsTab()
    : (mState.tab === "settings" ? renderSettingsTab()
    : renderOverviewTab())));

  root.innerHTML = `
    <header class="m-topbar">
      <div class="m-topbar-brand">
        <span class="brand-mark" style="width:26px;height:26px;border-radius:7px" aria-hidden="true">
          <svg viewBox="0 0 64 64" fill="none"><rect width="64" height="64" rx="16" fill="#f2ece1"/><path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="3.8" stroke-linejoin="round" stroke-linecap="round"/><path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/><path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/></svg>
        </span>
        <span>${esc(getBrandName())}</span>
      </div>
      <div class="m-topbar-actions">
        <button type="button" class="m-icon-btn" id="m-btn-privacy" aria-pressed="${isHiddenAmounts() ? "true" : "false"}" aria-label="${esc(t("mob.hide_amounts"))}">${isHiddenAmounts() ? ICONS.eyeOff : ICONS.eye}</button>
        <button type="button" class="m-icon-btn" id="m-btn-theme" aria-label="${esc(t("mob.appearance"))}">${eff === "dark" ? ICONS.sun : ICONS.moon}</button>
        <button type="button" class="m-add-fab-top" id="m-btn-add" aria-label="${esc(t("mob.new_tx"))}">${ICONS.plus}</button>
      </div>
    </header>
    <main class="m-main">${body}</main>
    <nav class="m-tabbar" aria-label="Navigation">
      ${tabs.map(([id, lbl, ico, icoAct, badge]) => `
        <button type="button" class="m-tab ${mState.tab === id ? "active" : ""}" data-m-tab="${id}" aria-current="${mState.tab === id ? "page" : "false"}">
          ${mState.tab === id ? icoAct : ico}
          <span>${esc(lbl)}</span>
          ${badge ? `<span class="m-tab-badge">${badge}</span>` : ""}
        </button>
      `).join("")}
    </nav>
    <div class="m-scrim" id="m-scrim"></div>
    <section class="m-sheet" id="m-sheet" role="dialog" aria-modal="true" aria-hidden="true"></section>
  `;
  bindMobileEvents(root);
}

let qrStream = null;
let qrScanTimer = null;
function stopQrScanner() {
  if (qrScanTimer) { clearInterval(qrScanTimer); qrScanTimer = null; }
  if (qrStream) {
    try { qrStream.getTracks().forEach(tr => tr.stop()); } catch {}
    qrStream = null;
  }
}

function parsePairingQrPayload(raw) {
  const txt = String(raw || "").trim();
  if (!txt) return null;
  if (txt.startsWith("{")) {
    try {
      const obj = JSON.parse(txt);
      const url = String(obj.url || "").trim().replace(/\/+$/, "");
      if (url.startsWith("http://") || url.startsWith("https://")) {
        return { url, certFp: String(obj.cert_fp || "").trim(), token: String(obj.token || "").trim() };
      }
    } catch {}
    return null;
  }
  if (txt.startsWith("http://") || txt.startsWith("https://")) {
    return { url: txt.replace(/\/+$/, ""), certFp: "", token: "" };
  }
  return null;
}

async function applyPairingFromQr(raw) {
  const parsed = parsePairingQrPayload(raw);
  if (!parsed) {
    mToast(t("mob.qr_invalid"));
    return false;
  }
  stopQrScanner();
  closeMobileSheet();
  let host = parsed.url;
  try { host = new URL(parsed.url).host; } catch {}
  await invoke("mobile_set_config", { key: "paired_url", value: parsed.url });
  await invoke("mobile_set_config", { key: "paired_cert_fp", value: parsed.certFp });
  if (parsed.token) await invoke("mobile_set_config", { key: "paired_token", value: parsed.token });
  await invoke("mobile_set_config", { key: "paired_host", value: host });
  await refreshMobileData();
  renderMobileApp();
  mToast(t("mob.qr_paired", { host }));
  await runDesktopSync();
  return true;
}

function openQrScannerSheet() {
  stopQrScanner();
  openMobileSheet(
    t("mob.qr_title"),
    `
      <div class="m-qr-stage">
        <video id="m-qr-video" autoplay playsinline muted></video>
        <div class="m-qr-reticle" aria-hidden="true"></div>
        <div class="m-qr-status" id="m-qr-status">${esc(t("mob.qr_hint"))}</div>
      </div>
      <div id="m-qr-fallback-msg" class="m-note-banner warn" hidden></div>
      <label class="m-btn" style="cursor:pointer">
        <span>${esc(t("mob.qr_pick_photo"))}</span>
        <input id="m-qr-file" type="file" accept="image/*" capture="environment" hidden>
      </label>
      <form id="m-qr-paste-form" style="display:flex;gap:8px">
        <input class="m-input" id="m-qr-paste" type="text" placeholder="${esc(t("mob.qr_paste_ph"))}" style="flex:1;min-width:0">
        <button class="m-btn primary sm" type="submit" style="min-height:46px">${esc(t("mob.qr_apply"))}</button>
      </form>
    `,
    "",
    async () => {
      const statusEl = document.getElementById("m-qr-status");
      const warnEl = document.getElementById("m-qr-fallback-msg");
      const video = document.getElementById("m-qr-video");
      const fileInp = document.getElementById("m-qr-file");
      const pasteForm = document.getElementById("m-qr-paste-form");

      pasteForm.onsubmit = async e => {
        e.preventDefault();
        await applyPairingFromQr(document.getElementById("m-qr-paste").value);
      };

      fileInp.onchange = async () => {
        const f = fileInp.files?.[0];
        if (!f) return;
        try {
          if (!("BarcodeDetector" in window)) throw new Error(t("mob.qr_no_detector"));
          const det = new window.BarcodeDetector({ formats: ["qr_code"] });
          const bmp = await createImageBitmap(f);
          const hits = await det.detect(bmp);
          bmp.close?.();
          if (hits?.length && hits[0].rawValue) {
            await applyPairingFromQr(hits[0].rawValue);
          } else {
            mToast(t("mob.qr_invalid"));
          }
        } catch (err) {
          mToast(err?.message || t("mob.qr_invalid"));
        } finally {
          fileInp.value = "";
        }
      };

      if (!navigator.mediaDevices?.getUserMedia) {
        if (warnEl) { warnEl.hidden = false; warnEl.textContent = t("mob.qr_no_camera"); }
        if (statusEl) statusEl.textContent = "";
        return;
      }

      try {
        const stream = await navigator.mediaDevices.getUserMedia({
          video: { facingMode: { ideal: "environment" }, width: { ideal: 1280 }, height: { ideal: 720 } },
          audio: false,
        });
        if (!mState.sheetOpen) { stream.getTracks().forEach(tr => tr.stop()); return; }
        qrStream = stream;
        if (video) {
          video.srcObject = stream;
          await video.play().catch(() => {});
        }
      } catch {
        if (warnEl) { warnEl.hidden = false; warnEl.textContent = t("mob.qr_no_camera"); }
        if (statusEl) statusEl.textContent = "";
        return;
      }

      if (!("BarcodeDetector" in window)) {
        if (warnEl) { warnEl.hidden = false; warnEl.textContent = t("mob.qr_no_detector"); }
        return;
      }

      try {
        const det = new window.BarcodeDetector({ formats: ["qr_code"] });
        let busy = false;
        qrScanTimer = setInterval(async () => {
          if (busy || !mState.sheetOpen || !video || video.readyState < 2) return;
          busy = true;
          try {
            const hits = await det.detect(video);
            if (hits?.length && hits[0].rawValue) {
              const ok = await applyPairingFromQr(hits[0].rawValue);
              if (ok) return;
            }
          } catch {}
          busy = false;
        }, 160);
      } catch {
        if (warnEl) { warnEl.hidden = false; warnEl.textContent = t("mob.qr_no_detector"); }
      }
    }
  );
}

function closeMobileSheet() {
  stopQrScanner();
  const scrim = document.getElementById("m-scrim");
  const sheet = document.getElementById("m-sheet");
  if (!sheet || !scrim) return;
  scrim.classList.remove("open");
  sheet.classList.remove("open");
  sheet.setAttribute("aria-hidden", "true");
  sheet.style.transform = "";
  mState.sheetOpen = false;
}

function openMobileSheet(title, bodyHtml, footHtml = "", onBind = null) {
  const scrim = document.getElementById("m-scrim");
  const sheet = document.getElementById("m-sheet");
  if (!sheet || !scrim) return;
  sheet.innerHTML = `
    <div class="m-grabber-zone" id="m-grabber"><span class="m-grabber" aria-hidden="true"></span></div>
    <div class="m-sheet-head">
      <button type="button" class="m-sheet-cancel" id="m-sheet-cancel">${esc(t("drawer.cancel"))}</button>
      <h2>${esc(title)}</h2>
      <span></span>
    </div>
    <div class="m-sheet-body">${bodyHtml}</div>
    ${footHtml ? `<div class="m-sheet-foot">${footHtml}</div>` : ""}
  `;
  requestAnimationFrame(() => {
    scrim.classList.add("open");
    sheet.classList.add("open");
    sheet.setAttribute("aria-hidden", "false");
  });
  mState.sheetOpen = true;
  scrim.onclick = closeMobileSheet;
  document.getElementById("m-sheet-cancel").onclick = closeMobileSheet;

  // Swipe-down-to-dismiss on grabber
  const grab = document.getElementById("m-grabber");
  let startY = 0;
  let dragY = 0;
  grab.addEventListener("touchstart", e => {
    startY = e.touches[0].clientY;
    dragY = 0;
    sheet.style.transition = "none";
  }, { passive: true });
  grab.addEventListener("touchmove", e => {
    dragY = Math.max(0, e.touches[0].clientY - startY);
    sheet.style.transform = `translateY(${dragY}px)`;
  }, { passive: true });
  grab.addEventListener("touchend", () => {
    sheet.style.transition = "";
    if (dragY > 90) closeMobileSheet();
    else sheet.style.transform = "";
  });

  if (onBind) onBind(sheet);
}

function openTxSheet(existing = null) {
  const isEdit = Boolean(existing);
  const isAutoSynced = isEdit && !String(existing.external_id || "").startsWith("manual-");
  let signMode = isEdit && Number(existing.amount) > 0 ? "income" : "expense";
  const absVal = isEdit ? Math.abs(Number(existing.amount || 0)).toFixed(2) : "";
  const accts = mState.accounts.length ? mState.accounts : [{ id: "manual-main", name: "Main Account", currency: "EUR" }];
  const cats = mState.categories.length ? mState.categories : [{ id: "other", name: "Uncategorized" }];

  openMobileSheet(
    isEdit ? t("mob.edit_tx") : t("mob.new_tx"),
    `
      ${isAutoSynced ? "" : `
      <div class="m-seg">
        <button type="button" data-tx-sign="expense" class="${signMode === "expense" ? "active" : ""}">${esc(t("mob.expense"))}</button>
        <button type="button" data-tx-sign="income" class="${signMode === "income" ? "active" : ""}">${esc(t("mob.income"))}</button>
      </div>`}
      <input class="m-amount-hero" id="m-tx-amt" type="text" inputmode="decimal" placeholder="0.00" value="${esc(absVal)}" ${isAutoSynced ? "readonly disabled style=\"opacity:0.75\"" : ""} aria-label="${esc(t("mob.amount"))}">
      <div class="m-note-banner ${isAutoSynced ? "warn" : ""}">${esc(isAutoSynced ? t("mob.synced_amt_locked") : t("mob.outbox_hint"))}</div>
      <form id="m-tx-form" style="display:grid;gap:12px">
        <label class="m-field">${esc(t("mob.merchant"))}
          <input class="m-input" name="merchant" placeholder="${esc(t("mob.merchant_ph"))}" value="${esc(existing?.merchant_name || "")}" ${isEdit ? "readonly" : "required"}>
        </label>
        <div style="display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:10px">
          <label class="m-field">${esc(t("mob.category"))}
            <select class="m-select" name="category_id">
              ${cats.map(c => `<option value="${esc(c.id)}" ${(existing?.category_id || "other") === c.id ? "selected" : ""}>${esc(c.name)}</option>`).join("")}
            </select>
          </label>
          <label class="m-field">${esc(t("mob.date"))}
            <input class="m-input" name="booked_at" type="date" value="${esc((existing?.booked_at || localIsoToday()).slice(0, 10))}" ${isAutoSynced ? "readonly disabled" : "required"}>
          </label>
        </div>
        ${!isEdit ? `<label class="m-field">${esc(t("mob.account"))}
          <select class="m-select" name="account_id">
            ${accts.map(a => `<option value="${esc(a.id)}">${esc(a.name)} (${esc(a.currency)})</option>`).join("")}
          </select>
        </label>` : ""}
        <label class="m-field">${esc(t("mob.note"))}
          <input class="m-input" name="note" placeholder="${esc(t("mob.note_ph"))}" value="${esc(existing?.note || "")}">
        </label>
        <label class="m-toggle-switch" style="padding:4px 2px">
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
        btn.onclick = () => {
          signMode = btn.dataset.txSign;
          sheet.querySelectorAll("[data-tx-sign]").forEach(b => b.classList.toggle("active", b.dataset.txSign === signMode));
        };
      });
      const form = document.getElementById("m-tx-form");
      form.onsubmit = async e => {
        e.preventDefault();
        try {
          if (isEdit) {
            const patch = {
              category_id: form.category_id.value,
              note: form.note.value.trim(),
              is_recurring: form.is_recurring.checked,
            };
            if (!isAutoSynced) {
              const rawAmt = Number(String(document.getElementById("m-tx-amt").value || "").replace(",", "."));
              if (!Number.isFinite(rawAmt) || rawAmt <= 0) {
                mToast(t("mob.amount"));
                return;
              }
              patch.amount = signMode === "income" ? Math.abs(rawAmt) : -Math.abs(rawAmt);
              patch.booked_at = form.booked_at.value;
            }
            await invoke("mobile_update_tx", { syncId: existing.sync_id, patch });
          } else {
            const rawAmt = Number(String(document.getElementById("m-tx-amt").value || "").replace(",", "."));
            if (!Number.isFinite(rawAmt) || rawAmt <= 0) {
              mToast(t("mob.amount"));
              return;
            }
            const signed = signMode === "income" ? Math.abs(rawAmt) : -Math.abs(rawAmt);
            const acct = acctInfo(form.account_id.value);
            await invoke("mobile_create_tx", {
              input: {
                account_id: form.account_id.value,
                booked_at: form.booked_at.value,
                merchant_name: form.merchant.value.trim(),
                note: form.note.value.trim(),
                amount: signed,
                currency: acct.currency || "EUR",
                category_id: form.category_id.value,
                is_recurring: form.is_recurring.checked,
              },
            });
          }
          closeMobileSheet();
          await refreshMobileData();
          renderMobileApp();
          mToast(isEdit ? t("mob.save_changes") : t("mob.save_offline"));
        } catch (err) {
          mToast(String(err));
        }
      };
      const hideBtn = document.getElementById("m-tx-hide-btn");
      if (hideBtn && isEdit) {
        hideBtn.onclick = async () => {
          try {
            await invoke("mobile_update_tx", {
              syncId: existing.sync_id,
              patch: { is_hidden: !existing.is_hidden },
            });
            closeMobileSheet();
            await refreshMobileData();
            renderMobileApp();
            mToast(existing.is_hidden ? t("mob.unhide_tx") : t("mob.hide_tx"));
          } catch (err) {
            mToast(String(err));
          }
        };
      }
      const del = document.getElementById("m-tx-del-btn");
      if (del && isEdit) {
        del.onclick = async () => {
          try {
            await invoke("mobile_delete_tx", { syncId: existing.sync_id });
            closeMobileSheet();
            await refreshMobileData();
            renderMobileApp();
            mToast(t("mob.delete_tx"));
          } catch (err) {
            mToast(String(err));
          }
        };
      }
      if (!isAutoSynced) setTimeout(() => document.getElementById("m-tx-amt")?.focus(), 180);
    }
  );
}

function openNewAccountSheet() {
  openMobileSheet(
    t("mob.add_account"),
    `<form id="m-acct-form" style="display:grid;gap:12px">
      <label class="m-field">${esc(t("mob.acct_name"))}
        <input class="m-input" name="name" placeholder="${esc(t("mob.acct_name_ph"))}" required>
      </label>
      <div style="display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:10px">
        <label class="m-field">${esc(t("mob.acct_type"))}
          <select class="m-select" name="account_type">
            <option value="cash">Cash</option>
            <option value="current">Checking</option>
            <option value="savings">Savings</option>
          </select>
        </label>
        <label class="m-field">${esc(t("mob.acct_currency"))}
          <select class="m-select" name="currency">
            ${["EUR", "USD", "GBP", "CNY", "CHF", "JPY"].map(c => `<option value="${c}">${c}</option>`).join("")}
          </select>
        </label>
      </div>
    </form>`,
    `<button type="submit" form="m-acct-form" class="m-btn primary">${esc(t("mob.save_changes"))}</button>`,
    () => {
      document.getElementById("m-acct-form").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        try {
          await invoke("mobile_create_account", {
            name: f.name.value.trim(),
            accountType: f.account_type.value,
            currency: f.currency.value,
          });
          closeMobileSheet();
          await refreshMobileData();
          renderMobileApp();
        } catch (err) {
          mToast(String(err));
        }
      };
    }
  );
}

function openConflictSheet(conflictId) {
  const c = mState.conflicts.find(x => x.id === Number(conflictId));
  if (!c) return;
  const loc = c.local_snapshot || {};
  const rem = c.remote_snapshot || {};
  const diffs = new Set(c.diff_fields || []);
  const isDel = c.conflict_kind === "delete_vs_edit";
  const isBank = c.conflict_kind === "bank_duplicate";
  const title = isDel ? t("mob.conflict_del_title") : (isBank ? t("mob.conflict_bank_title") : t("mob.conflict_amt_title"));

  const snapRows = (s, deleted) => deleted
    ? `<div style="color:var(--m-danger);font-weight:700">${esc(t("mob.conflict_deleted"))}</div>`
    : `<div class="m-conflict-row ${diffs.has("merchant_name") ? "diff" : ""}"><span>${esc(t("mob.merchant"))}</span><strong>${esc(s.merchant_name || "—")}</strong></div>
       <div class="m-conflict-row ${diffs.has("booked_at") ? "diff" : ""}"><span>${esc(t("mob.date"))}</span><strong class="num">${esc((s.booked_at || "").slice(0, 10))}</strong></div>
       <div class="m-conflict-row ${diffs.has("amount") ? "diff" : ""}"><span>${esc(t("mob.amount"))}</span><strong class="num">${fmtMoney(s.amount || 0, true, s.currency || "EUR")}</strong></div>
       ${s.note ? `<div class="m-conflict-row"><span>${esc(t("mob.note"))}</span><span>${esc(s.note)}</span></div>` : ""}`;

  const foot = isDel
    ? `<button type="button" class="m-btn primary" data-res="keep_local">${esc(t("mob.conflict_restore"))}</button>
       <button type="button" class="m-btn danger-solid" data-res="confirm_delete">${esc(t("mob.conflict_confirm_del"))}</button>`
    : (isBank
      ? `<button type="button" class="m-btn primary" data-res="merge_bank">${esc(t("mob.conflict_merge"))}</button>
         <button type="button" class="m-btn" data-res="keep_both">${esc(t("mob.conflict_keep_both"))}</button>
         <button type="button" class="m-btn danger" data-res="keep_remote">${esc(t("mob.conflict_keep_desk"))}</button>`
      : `<button type="button" class="m-btn primary" data-res="keep_local">${esc(t("mob.conflict_keep_phone"))}</button>
         <button type="button" class="m-btn" data-res="keep_remote">${esc(t("mob.conflict_keep_desk"))}</button>
         <button type="button" class="m-btn" data-res="keep_both">${esc(t("mob.conflict_keep_both"))}</button>`);

  openMobileSheet(
    title,
    `
      <div class="m-note-banner">${esc(t("mob.conflict_auto_note"))}</div>
      <div class="m-conflict-card ${rem.deleted_at ? "del" : ""}">
        <strong style="font-size:13.5px">${esc(t("mob.conflict_on_desk"))} · ${esc(c.peer_device_name || "Desktop")}</strong>
        ${snapRows(rem, Boolean(rem.deleted_at))}
      </div>
      <div class="m-conflict-card ${loc.deleted_at ? "del" : ""}">
        <strong style="font-size:13.5px">${esc(t("mob.conflict_on_phone"))}</strong>
        ${snapRows(loc, Boolean(loc.deleted_at))}
      </div>
    `,
    foot,
    sheet => {
      sheet.querySelectorAll("[data-res]").forEach(btn => {
        btn.onclick = async () => {
          try {
            await invoke("mobile_resolve_conflict", { conflictId: c.id, resolution: btn.dataset.res });
            closeMobileSheet();
            await refreshMobileData();
            renderMobileApp();
          } catch (err) {
            mToast(String(err));
          }
        };
      });
    }
  );
}

async function pinnedFetch(method, url, { token = "", sessionToken = "", expectedCertFp = "", body = null } = {}) {
  const res = await invoke("mobile_http_request", {
    method,
    url,
    token: token || null,
    sessionToken: sessionToken || null,
    expectedCertFp: expectedCertFp || null,
    body: body !== null ? JSON.stringify(body) : null,
  });
  let json = {};
  try { json = res.body ? JSON.parse(res.body) : {}; } catch {}
  return { status: Number(res.status || 0), ok: res.status >= 200 && res.status < 300, json, peerCertFp: res.peer_cert_fp || "" };
}

function openDesktopLoginSheet(base, expectedPin, errMsg = "") {
  openMobileSheet(
    t("mob.login_title"),
    `
      <p style="margin:0;font-size:13.5px;color:var(--m-ink-2);line-height:1.45">${esc(t("mob.login_sub"))}</p>
      ${errMsg ? `<div class="m-note-banner warn">${esc(errMsg)}</div>` : ""}
      <form id="m-login-form" style="display:grid;gap:12px">
        <label class="m-field">${esc(t("mob.username"))}
          <input class="m-input" name="username" autocomplete="username" required autofocus>
        </label>
        <label class="m-field">${esc(t("mob.password"))}
          <input class="m-input" name="password" type="password" autocomplete="current-password" required>
        </label>
        <label class="m-field" id="m-mfa-wrap" hidden>${esc(t("mob.mfa_code"))}
          <input class="m-input" name="code" inputmode="text" autocomplete="one-time-code" placeholder="123456">
        </label>
      </form>
    `,
    `<button type="submit" form="m-login-form" class="m-btn primary">${esc(t("mob.sign_in_sync"))}</button>`,
    () => {
      let challengeToken = "";
      document.getElementById("m-login-form").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        try {
          let r;
          if (challengeToken) {
            r = await pinnedFetch("POST", `${base}/api/auth/login/mfa`, {
              expectedCertFp: expectedPin,
              body: { challenge_token: challengeToken, code: f.code.value.trim(), device_label: "Android app" },
            });
          } else {
            r = await pinnedFetch("POST", `${base}/api/auth/login`, {
              expectedCertFp: expectedPin,
              body: { username: f.username.value.trim(), password: f.password.value, device_label: "Android app" },
            });
          }
          if (!r.ok) {
            openDesktopLoginSheet(base, expectedPin, r.json?.error || `HTTP ${r.status}`);
            return;
          }
          if (r.json?.mfa_required && r.json?.challenge_token) {
            challengeToken = r.json.challenge_token;
            document.getElementById("m-mfa-wrap").hidden = false;
            f.code.focus();
            return;
          }
          if (r.json?.session_token) {
            await invoke("mobile_set_config", { key: "paired_session_token", value: r.json.session_token });
          }
          closeMobileSheet();
          await runDesktopSync();
        } catch (err) {
          openDesktopLoginSheet(base, expectedPin, err?.message || String(err));
        }
      };
    }
  );
}

async function runDesktopSync() {
  if (mState.syncing) return;
  const base = (mState.summary.paired_url || "").trim().replace(/\/+$/, "");
  if (!base) { mToast(t("mob.not_paired")); return; }
  mState.syncing = true;
  renderMobileApp();
  let needsLogin = null;
  try {
    const token = await invoke("mobile_get_config", { key: "paired_token" });
    const sessionToken = await invoke("mobile_get_config", { key: "paired_session_token" });
    const expectedPin = (mState.summary.paired_cert_fp || "").trim();

    // 1. Health & real Rust TLS SHA-256 cert pin check
    const healthRes = await pinnedFetch("GET", `${base}/api/health`, { token, expectedCertFp: expectedPin });
    if (!healthRes.ok) throw new Error(`Desktop unreachable (HTTP ${healthRes.status})`);
    if (!expectedPin && healthRes.peerCertFp) {
      await invoke("mobile_set_config", { key: "paired_cert_fp", value: healthRes.peerCertFp });
    }

    // 2. Push pending local outbox
    const outbox = await invoke("mobile_pending_outbox");
    let pushed = 0;
    if (Array.isArray(outbox) && outbox.length > 0) {
      const pushRes = await pinnedFetch("POST", `${base}/api/sync/push`, {
        token,
        sessionToken,
        expectedCertFp: expectedPin || healthRes.peerCertFp,
        body: {
          device_id: mState.summary.device_id,
          device_name: "Android",
          transactions: outbox,
        },
      });
      if (pushRes.status === 401) {
        needsLogin = { base, pin: expectedPin || healthRes.peerCertFp };
      } else {
        if (!pushRes.ok) throw new Error(pushRes.json?.error || `Push failed (HTTP ${pushRes.status})`);
        pushed = outbox.length;
        if (Number(pushRes.json?.conflict_count || 0) === 0) {
          await invoke("mobile_mark_synced", {
            syncIds: outbox.map(r => r.sync_id),
            conflictSyncIds: [],
          });
        }
      }
    }

    // 3. Pull ALL pages of updates since cursor
    if (!needsLogin) {
      let cursor = mState.summary.last_cursor || "";
      let totalPulled = 0;
      let totalConflicts = 0;
      for (let page = 0; page < 50; page++) {
        const pullRes = await pinnedFetch(
          "GET",
          `${base}/api/sync/pull?since=${encodeURIComponent(cursor)}&limit=200`,
          { token, sessionToken, expectedCertFp: expectedPin || healthRes.peerCertFp }
        );
        if (pullRes.status === 401) {
          needsLogin = { base, pin: expectedPin || healthRes.peerCertFp };
          break;
        }
        if (!pullRes.ok) throw new Error(pullRes.json?.error || `Pull failed (HTTP ${pullRes.status})`);
        const pullData = pullRes.json || {};
        const applied = await invoke("mobile_apply_pull", {
          peerDeviceId: pullData.server_device_id || "desktop",
          peerName: mState.summary.paired_host || "Desktop",
          transactions: pullData.transactions || [],
        });
        totalPulled += Number(applied?.inserted || 0) + Number(applied?.merged || 0);
        totalConflicts += Number(applied?.conflicts || 0);
        if (pullData.next_cursor) {
          cursor = pullData.next_cursor;
          await invoke("mobile_set_cursor", { cursor });
        }
        if (!pullData.has_more || !(pullData.transactions || []).length) break;
      }

      if (!needsLogin) {
        // 4. Sync real account names, categories, month_start_day, and split/loan/repayment metadata
        const [acctsRes, catsRes, setRes, txMetaRes] = await Promise.all([
          pinnedFetch("GET", `${base}/api/accounts`, { token, sessionToken, expectedCertFp: expectedPin || healthRes.peerCertFp }).catch(() => null),
          pinnedFetch("GET", `${base}/api/categories`, { token, sessionToken, expectedCertFp: expectedPin || healthRes.peerCertFp }).catch(() => null),
          pinnedFetch("GET", `${base}/api/settings`, { token, sessionToken, expectedCertFp: expectedPin || healthRes.peerCertFp }).catch(() => null),
          pinnedFetch("GET", `${base}/api/transactions?date_from=2000-01-01&date_to=2099-12-31`, { token, sessionToken, expectedCertFp: expectedPin || healthRes.peerCertFp }).catch(() => null),
        ]);
        if (acctsRes?.ok && Array.isArray(acctsRes.json?.accounts)) {
          await invoke("mobile_upsert_accounts", { accounts: acctsRes.json.accounts }).catch(() => {});
        } else if (acctsRes?.ok && Array.isArray(acctsRes.json)) {
          await invoke("mobile_upsert_accounts", { accounts: acctsRes.json }).catch(() => {});
        }
        if (catsRes?.ok && Array.isArray(catsRes.json?.categories)) {
          await invoke("mobile_upsert_categories", { categories: catsRes.json.categories }).catch(() => {});
        } else if (catsRes?.ok && Array.isArray(catsRes.json)) {
          await invoke("mobile_upsert_categories", { categories: catsRes.json }).catch(() => {});
        }
        if (txMetaRes?.ok && Array.isArray(txMetaRes.json?.transactions)) {
          await invoke("mobile_sync_splits", { transactions: txMetaRes.json.transactions }).catch(() => {});
        }
        const msd = setRes?.ok ? (setRes.json?.month_start_day ?? setRes.json?.settings?.month_start_day) : null;
        if (msd) {
          await invoke("mobile_set_config", { key: "month_start_day", value: String(msd) }).catch(() => {});
        }

        await invoke("mobile_set_config", { key: "last_sync_at", value: new Date().toISOString() });
        await refreshMobileData();
        mToast(totalConflicts > 0
          ? t("mob.sync_done_conf", { pushed, pulled: totalPulled, conflicts: totalConflicts })
          : t("mob.sync_done", { pushed, pulled: totalPulled }));
      }
    }
  } catch (err) {
    mToast(err?.message || String(err));
  } finally {
    mState.syncing = false;
    renderMobileApp();
  }
  if (needsLogin) {
    openDesktopLoginSheet(needsLogin.base, needsLogin.pin);
  }
}

function bindMobileEvents(root) {
  root.querySelectorAll("[data-m-tab]").forEach(btn => {
    btn.onclick = () => { mState.tab = btn.dataset.mTab; renderMobileApp(); window.scrollTo(0, 0); };
  });
  root.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
    btn.onclick = () => {
      const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx);
      if (tx) openTxSheet(tx);
    };
  });
  root.querySelectorAll("[data-m-conflict]").forEach(btn => {
    btn.onclick = () => openConflictSheet(btn.dataset.mConflict);
  });

  const btnAdd = document.getElementById("m-btn-add");
  if (btnAdd) btnAdd.onclick = () => openTxSheet(null);
  const btnPriv = document.getElementById("m-btn-privacy");
  if (btnPriv) btnPriv.onclick = () => { setHiddenAmounts(!isHiddenAmounts()); renderMobileApp(); };
  const btnTheme = document.getElementById("m-btn-theme");
  if (btnTheme) btnTheme.onclick = () => { applyMobileTheme(resolveTheme() === "dark" ? "light" : "dark"); renderMobileApp(); };

  const search = document.getElementById("m-search-input");
  if (search) {
    search.oninput = () => {
      mState.search = search.value;
      const list = document.getElementById("m-activity-list");
      const rows = filteredTxs();
      if (list) {
        list.innerHTML = rows.length
          ? `<div class="m-card-flush">${rows.map(renderTxRow).join("")}</div>`
          : `<div class="m-card m-empty"><strong>${esc(t("mob.empty_tx"))}</strong><div>${esc(t("mob.empty_tx_sub"))}</div></div>`;
        list.querySelectorAll("[data-m-edit-tx]").forEach(btn => {
          btn.onclick = () => {
            const tx = mState.txs.find(x => x.sync_id === btn.dataset.mEditTx);
            if (tx) openTxSheet(tx);
          };
        });
      }
    };
  }
  root.querySelectorAll("[data-m-filter]").forEach(btn => {
    btn.onclick = () => { mState.filter = btn.dataset.mFilter; renderMobileApp(); };
  });

  const scanBtn = document.getElementById("m-scan-btn");
  if (scanBtn) scanBtn.onclick = async () => {
    mState.scanning = true;
    mState.scanDiag = "";
    renderMobileApp();
    try {
      let list = [];
      let diag = "";
      try {
        const rep = await invoke("mobile_probe_lan", { port: 17421 });
        if (rep && Array.isArray(rep.servers)) {
          list = rep.servers;
          diag = `IP ${rep.local_ip || "?"} · open: ${(rep.open_hosts || []).join(",") || "none"}${(rep.errors || []).length ? ` · ${rep.errors[0]}` : ""}`;
        } else if (Array.isArray(rep)) {
          list = rep;
        }
      } catch (err) {
        diag = `probe err: ${String(err)}`;
      }
      if (list.length === 0) {
        const mdns = await invoke("discover_lan_servers").catch(() => []);
        if (Array.isArray(mdns) && mdns.length > 0) list = mdns;
      }
      mState.discovered = list;
      mState.scanDiag = list.length ? "" : diag;
      if (list.length > 0) mToast(`Found ${list.length} desktop(s)`);
    } catch (err) {
      mState.discovered = [];
      mState.scanDiag = String(err);
    }
    mState.scanning = false;
    renderMobileApp();
  };
  root.querySelectorAll("[data-m-pick-srv]").forEach(btn => {
    btn.onclick = () => {
      const srv = mState.discovered[Number(btn.dataset.mPickSrv)];
      if (!srv) return;
      const u = document.getElementById("m-pair-url");
      const p = document.getElementById("m-pair-pin");
      if (u) u.value = srv.url || "";
      if (p) p.value = srv.tls_cert_fingerprint || "";
      u?.scrollIntoView({ behavior: "smooth", block: "center" });
    };
  });

  const pairForm = document.getElementById("m-pair-form");
  if (pairForm) pairForm.onsubmit = async e => {
    e.preventDefault();
    const url = pairForm.url.value.trim().replace(/\/+$/, "");
    const token = pairForm.token.value.trim();
    const pin = pairForm.pin.value.trim();
    try {
      await invoke("mobile_set_config", { key: "paired_url", value: url });
      await invoke("mobile_set_config", { key: "paired_token", value: token });
      await invoke("mobile_set_config", { key: "paired_cert_fp", value: pin });
      try {
        await invoke("mobile_set_config", { key: "paired_host", value: new URL(url).host });
      } catch {}
      await refreshMobileData();
      renderMobileApp();
      await runDesktopSync();
    } catch (err) {
      mToast(String(err));
    }
  };

  const qrBtn = document.getElementById("m-qr-scan-btn");
  if (qrBtn) qrBtn.onclick = openQrScannerSheet;
  const syncBtn = document.getElementById("m-sync-now-btn");
  if (syncBtn) syncBtn.onclick = runDesktopSync;
  const discBtn = document.getElementById("m-disconnect-btn");
  if (discBtn) discBtn.onclick = async () => {
    await invoke("mobile_set_config", { key: "paired_url", value: "" });
    await invoke("mobile_set_config", { key: "paired_token", value: "" });
    await invoke("mobile_set_config", { key: "paired_session_token", value: "" });
    await invoke("mobile_set_config", { key: "paired_cert_fp", value: "" });
    await invoke("mobile_set_config", { key: "paired_host", value: "" });
    await refreshMobileData();
    renderMobileApp();
    mToast(t("mob.disconnect_confirm"));
  };

  const addAcctBtn = document.getElementById("m-add-acct-btn");
  if (addAcctBtn) addAcctBtn.onclick = openNewAccountSheet;

  root.querySelectorAll("[data-m-theme]").forEach(btn => {
    btn.onclick = () => { applyMobileTheme(btn.dataset.mTheme); renderMobileApp(); };
  });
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
