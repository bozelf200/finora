/* 财序 · Finora — Cobalt Studio Production Client (Rust API v0.2) */
import { LANG_OPTIONS, getLang, setLang, getBrandName, getDateLocale, t, applyStaticI18n, translateUiText, startAutoTranslate, translateError, countryName, tr } from "./i18n.js?v=2.26.69";
import { stageTool, isToolOn, changedTools, enabledToolsForSave, centerTab } from "./mcp-settings.js?v=2.26.69";
import { allocationRowsHtml, bindSalaryPlan, salaryPlanHtml } from "./salary-plan.js?v=2.26.69";
import { bindFixedCosts, fixedCostsHtml } from "./fixed-costs.js?v=2.26.69";
import { bindCash, cashHtml } from "./cash.js?v=2.26.69";
import { bootMobileStandalone } from "./mobile.js?v=2.26.69";

const getThemePref = () => localStorage.getItem("finora_theme") || "system";
function resolveEffectiveTheme(pref = getThemePref()) {
  if (pref === "dark") return "dark";
  if (pref === "light") return "light";
  return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}
function applyTheme(pref = getThemePref()) {
  localStorage.setItem("finora_theme", pref);
  const eff = resolveEffectiveTheme(pref);
  document.documentElement.setAttribute("data-theme", eff);
  const metaTheme = document.querySelector('meta[name="theme-color"]');
  if (metaTheme) metaTheme.setAttribute("content", eff === "dark" ? "#0a172b" : "#132b52");
  return eff;
}
if (window.matchMedia) {
  const mq = window.matchMedia("(prefers-color-scheme: dark)");
  if (mq.addEventListener) mq.addEventListener("change", () => { if (getThemePref() === "system") applyTheme("system"); });
}
applyTheme(getThemePref());

const isAmountsHidden = () => localStorage.getItem("finora_hide_amounts") === "1";
function setAmountsHidden(hidden) {
  localStorage.setItem("finora_hide_amounts", hidden ? "1" : "0");
  if (hidden) document.documentElement.setAttribute("data-privacy", "hidden");
  else document.documentElement.removeAttribute("data-privacy");
}
if (isAmountsHidden()) document.documentElement.setAttribute("data-privacy", "hidden");

const DEFAULT_EB_PAGES_BASE = "https://bozelf200.github.io/finora";
const DEFAULT_EB_REDIRECT_URL = `${DEFAULT_EB_PAGES_BASE}/callback.html`;
const DEFAULT_EB_PRIVACY_URL = `${DEFAULT_EB_PAGES_BASE}/privacy.html`;
const DEFAULT_EB_TERMS_URL = `${DEFAULT_EB_PAGES_BASE}/terms.html`;
function getEbRedirectUrl() {
  return (localStorage.getItem("finora_eb_redirect_url") || DEFAULT_EB_REDIRECT_URL).trim();
}
function setEbRedirectUrl(url) {
  const clean = (url || "").trim();
  if (clean) localStorage.setItem("finora_eb_redirect_url", clean);
  else localStorage.removeItem("finora_eb_redirect_url");
}
const BRAND_MARK_HTML = `<span class="brand-mark" aria-hidden="true"><svg viewBox="0 0 64 64" fill="none"><rect width="64" height="64" rx="16" fill="#f2ece1"/><path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="3.8" stroke-linejoin="round" stroke-linecap="round"/><path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/><path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/></svg></span>`;

// Brokers connected with an API key pair, read-only.
const BROKERS = {
  etoro: { name: "eToro", title: "eToro Portfolio", card: "eToro portfolio (read-only)", keyLabel: "Public API key", secretLabel: "User key", sub: "Sync stock, ETF, and crypto holdings" },
  trading212: { name: "Trading 212", title: "Trading 212 Portfolio", card: "Trading 212 portfolio (read-only)", keyLabel: "API key", secretLabel: "API Secret Key", sub: "Sync stock and ETF holdings" },
  okx: { name: "OKX", title: "OKX Portfolio", card: "OKX portfolio (read-only)", keyLabel: "API key", secretLabel: "Secret key", passphrase: true, noDemo: true, sub: "Sync crypto holdings" },
  bitvavo: { name: "Bitvavo", title: "Bitvavo Portfolio", card: "Bitvavo portfolio (read-only)", keyLabel: "API key", secretLabel: "API secret", noDemo: true, sub: "Sync crypto holdings" },
};
// Brokers without an official API: holdings come from an exported file.
const CSV_BROKERS = ["DEGIRO", "BUX"];
// What an import did with the uninvested money: `cash` is null when it could not be read.
const cashLine = ({ cash }, provider) => cash
  ? t("et.cash", { amount: cash.map(c => fmt(c.amount, false, c.currency)).join(" + ") || fmt(0) })
  : t(provider === "trading212" ? "et.no_cash_trading212" : "et.no_cash");

function localIsoToday() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
function cycleMonthForDate(isoDate, monthStartDay = 1) {
  const dayStart = Math.min(28, Math.max(1, Number(monthStartDay) || 1));
  const parts = String(isoDate || localIsoToday()).slice(0, 10).split("-").map(Number);
  if (parts.length !== 3 || parts.some(n => !Number.isFinite(n))) return localIsoToday().slice(0, 7);
  let [y, m, d] = parts;
  if (dayStart > 1 && d >= dayStart) {
    m += 1;
    if (m > 12) { m = 1; y += 1; }
  }
  return `${y}-${String(m).padStart(2, "0")}`;
}

const state = {
  page: "dashboard",
  month: localIsoToday().slice(0, 7),
  monthInitialized: false,
  monthPickerOpen: false,
  monthPickerYear: Number(localIsoToday().slice(0, 4)),
  dateMode: "cycle",
  dateFrom: "",
  dateTo: "",
  account: "all",
  includeTripInRuler: false,
  txSearch: "",
  txFilter: "all",
  txCategoryFilter: "",
  holdFilter: "all",
  holdSearch: "",
  holdSort: "value",
  wealthChartMode: "value",
  wealthLayers: { cash: true, etf: true, stock: true, crypto: true, liability: true },
  wealthHoverIdx: -1,
  taxYear: Number(new Date().toISOString().slice(0, 4)),
  selectedEventId: null,
  activeTxId: null,
  splitMode: false,
  splitDraft: [],
  // Live API payloads
  authStatus: { auth_configured: false, authenticated: true, username: null, mfa_enabled: false, recovery_codes_remaining: 0, vault_locked: false, kek_mode: "managed" },
  vaultStatus: null,
  authSessions: [],
  pendingBankAccounts: { pending: [], local_accounts: [] },
  discoveredServers: [],
  scanningLan: false,
  mfaChallengeToken: "",
  health: null,
  security: null,
  dashboard: null,
  txData: { transactions: [], total: 0 },
  categories: [],
  rules: { merchant_rules: [], pattern_rules: [] },
  transferRules: [],
  transfers: [],
  refunds: [],
  events: [],
  eventDetail: null,
  goalsData: { goals: [], summary: { total_saved: 0, total_target: 0, monthly_pace_total: 0, goal_count: 0 } },
  receivablesData: { receivables: [], by_person: [], summary: { open_total: 0, repaid_total: 0, open_count: 0, repaid_count: 0, people_count: 0 } },
  recFilter: "open",
  analytics: null,
  analyticsRange: "period",
  analyticsIncludeTrips: false,
  analyticsHoverCat: null,
  wealth: null,
  investmentsData: null,
  invRange: "1m",
  invMode: "stacked",
  invGroupBy: "position",
  invAccountFilter: "all",
  invSelectedByMode: { position: null, account: null, class: null },
  invHoverKey: null,
  tax: null,
  mcpStatus: { enabled: false, running: false, port: 17422, url: "http://127.0.0.1:17422/mcp", token_configured: false, token_prefix: "", allow_raw_transactions: false, allow_write: false, allow_external_assets: false, external_asset_count: 0, is_lan_listener: false, tools: [] },
  mcpNewToken: "",
  mcpBlockedRemote: false,
  externalAssetsData: { count: 0, account_count: 0, accounts: [], items: [] },
  settings: { base_currency: "EUR", month_start_day: 1, recurring_tolerance_pct: 10 },
  credentials: [],
  accountsList: [],
  reimbursementPurchases: [],
  ebBackfillDate: "",
  syncingAll: false,
  integrations: { enable_banking: {}, etoro: {}, trading212: {}, recent_syncs: [], settings: {} },
  aspsps: [],
  backupStatus: null,
  networkStatus: null,
  syncStatus: { device_id: "", latest_cursor: "", pending_conflicts: 0, tombstone_count: 0, peers: [] },
  syncConflicts: [],
  biometricStatus: { enabled: false, supported_for_mode: true },
  touchidAvailable: false,
  touchidProbed: false,
  touchidError: "",
  backupExportMode: "public_key",
  accessLog: [],
  csvPreview: null,
  csvContent: "",
  csvFilename: "",
  lastBackupEnvelope: null,
  patternPreviewCount: null,
  mcpDraft: {},
};

const WORKSPACE_TABS = {
  activity: [["transactions", "Transactions"], ["analytics", "Charts"], ["review", "Needs review"]],
  plan: [["budget", "Budget"], ["salary", "Salary split"], ["cash", "Cash"], ["subscriptions", "Recurring"], ["travel", "Trips & events"], ["goals", "Savings goals"]],
  wealth: [["wealth", "Overview"], ["holdings", "Holdings"], ["wealthAccounts", "Accounts, Debt & FX"], ["receivables", "Loans"], ["taxStatements", "Tax & Statements"]],
  settings: [
    ["general", "General"],
    ["accounts", "Connections"],
    ["categorySettings", "Categories"],
    ["mcpSettings", "MCP"],
    ["devices", "Devices"],
    ["settings", "Security"],
  ],
};

const PAGE_META = {
  dashboard: ["Overview", "Monthly cashflow, budget ruler, and portfolio status"],
  transactions: ["Activity", "Search, filter, split, and organize booked transactions"],
  analytics: ["Activity", "Income vs. spend trends, categories, daily rhythm, and top merchants"],
  review: ["Activity", "Resolve uncategorized rows, refunds, and internal transfers"],
  budget: ["Plan", "Category limits and fixed recurring floor"],
  subscriptions: ["Plan", "Recurring items detected statistically by percentage tolerance"],
  travel: ["Plan", "Isolate trip spending (pre-trip bookings supported)"],
  salary: ["Plan", "Salary split & emergency fund — how much to move to each account"],
  cash: ["Plan", "Cash income, spending, withdrawals and deposits"],
  goals: ["Plan", "Savings goals & sinking funds — set money aside for future plans"],
  wealth: ["Wealth", "Multi-asset stacked trend with liabilities below €0"],
  investments: ["Investments", "Daily investment trends across native holdings and external AI positions"],
  holdings: ["Wealth", "ETF, stock, and crypto positions with live FX P&L"],
  wealthAccounts: ["Wealth", "Cash snapshots, liabilities/debt, and ECB FX rates"],
  receivables: ["Wealth", "Money lent to others — tracked separately outside gross assets & net worth"],
  taxStatements: ["Wealth", "FIFO realized gains, dividends, withholding tax & year-end snapshot"],
  general: ["Settings", "Currency, monthly cycle, and everyday preferences"],
  accounts: ["Accounts & connections", "Connect banks, brokers, or import CSV statements"],
  categorySettings: ["Settings", "Organize categories and automatic labeling rules"],
  mcpSettings: ["Settings", "Local MCP server for external AI tools"],
  devices: ["Settings", "Connect your phone or tablet to sync with this computer"],
  settings: ["Settings", "Sign-in protection, backups, and advanced security"],
};

const CAPABILITIES = [
  ["cap.item.1", "settings"],
  ["cap.item.2", "settings"],
  ["cap.item.3", "settings"],
  ["cap.item.4", "categorySettings"],
  ["cap.item.5", "analytics"],
  ["cap.item.6", "categorySettings"],
  ["cap.item.7", "categorySettings"],
  ["cap.item.8", "transactions"],
  ["cap.item.9", "review"],
  ["cap.item.10", "travel"],
  ["cap.item.11", "subscriptions"],
  ["cap.item.12", "investments"],
  ["cap.item.13", "wealthAccounts"],
  ["cap.item.14", "wealth"],
  ["cap.item.15", "wealth"],
  ["cap.item.16", "wealthAccounts"],
  ["cap.item.17", "taxStatements"],
  ["cap.item.18", "accounts"],
  ["cap.item.19", "devices"],
  ["cap.item.20", "mcpSettings"],
];

function workspaceOf(p) {
  if (["transactions", "analytics", "review"].includes(p)) return "activity";
  if (["budget", "salary", "cash", "subscriptions", "travel", "goals"].includes(p)) return "plan";
  if (["wealth", "holdings", "wealthAccounts", "receivables", "taxStatements"].includes(p)) return "wealth";
  if (p === "investments" && window.innerWidth <= 640) return "wealth";
  if (p === "accounts" && window.innerWidth > 640) return null; // own main-menu item; phones keep it under Settings
  if (["general", "accounts", "categorySettings", "mcpSettings", "devices", "settings"].includes(p)) return "settings";
  return null;
}

const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
function extractTxTime(tx) {
  const booked = String(tx?.booked_at || "");
  const bm = booked.match(/[T\s]([01]\d|2[0-3]):([0-5]\d)/);
  if (bm) return `${bm[1]}:${bm[2]}`;
  const desc = String(tx?.description || "");
  if (!desc) return "";
  const m1 = desc.match(/\b\d{2}-\d{2}-\d{4}\s+([01]\d|2[0-3]):([0-5]\d)(?::[0-5]\d)?\b/);
  if (m1) return `${m1[1]}:${m1[2]}`;
  const m2 = desc.match(/\b\d{4}-\d{2}-\d{2}[T\s]([01]\d|2[0-3]):([0-5]\d)(?::[0-5]\d)?\b/);
  if (m2) return `${m2[1]}:${m2[2]}`;
  const m3 = desc.match(/(?:tijd|time|um|om|at)\s*:?\s*([01]\d|2[0-3]):([0-5]\d)/i);
  if (m3) return `${m3[1]}:${m3[2]}`;
  return "";
}
function renderTxDateCell(tx) {
  const datePart = String(tx?.booked_at || "").slice(0, 10);
  const timePart = extractTxTime(tx);
  return timePart
    ? `<div>${esc(datePart)}</div><div class="tx-time num">${esc(timePart)}</div>`
    : esc(datePart);
}
const fmtRaw = (n, sign = false, cur = "EUR") => {
  const sym = { EUR: "€", USD: "$", GBP: "£", CHF: "CHF " }[cur] || `${cur} `;
  const v = Number(n || 0);
  const abs = Math.abs(v).toLocaleString("en-IE", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  if (v < 0) return `−${sym}${abs}`;
  return sign && v > 0 ? `+${sym}${abs}` : `${sym}${abs}`;
};
const fmt = (n, sign = false, cur = "EUR") => {
  if (isAmountsHidden()) {
    const sym = { EUR: "€", USD: "$", GBP: "£", CHF: "CHF " }[cur] || `${cur} `;
    return `${sym}••••`;
  }
  return fmtRaw(n, sign, cur);
};
const fmtQty = q => {
  const n = Number(q || 0);
  if (!Number.isFinite(n)) return "0";
  return n.toFixed(2).replace(/\.?0+$/, "");
};
const fmtMonthShort = ym => {
  const [y, m] = String(ym || "").split("-").map(Number);
  if (!y || !m) return String(ym || "");
  return new Date(y, m - 1, 1).toLocaleDateString(getDateLocale(), { month: "short" });
};
const catById = id => state.categories.find(c => c.id === id) || { id, name: id, color: "#64748b", monthly_budget: 0, is_system: false };

let toastTimer;
function toast(msg) {
  const el = document.getElementById("toast");
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove("show"), 2800);
}

const IS_TAURI = Boolean(window.__TAURI_INTERNALS__ || location.protocol === "tauri:" || location.hostname === "tauri.localhost");
const IS_IOS_UA = /iPhone|iPad|iPod/i.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const IS_MOBILE_TAURI = IS_TAURI && (/Android/i.test(navigator.userAgent) || IS_IOS_UA);
const IS_MAC_APP = (IS_TAURI && !IS_MOBILE_TAURI && /Macintosh|Mac OS X/i.test(navigator.userAgent)) || new URLSearchParams(location.search).get("mac") === "1";
if (IS_MAC_APP) document.documentElement.classList.add("is-mac-app");

function getApiBase() {
  return (localStorage.getItem("finance_os_api_base") || "").trim().replace(/\/+$/, "");
}
function getApiToken() {
  return (localStorage.getItem("finance_os_api_token") || "").trim();
}
function getSessionToken() {
  return (localStorage.getItem("finance_os_session_token") || "").trim();
}
function setSessionToken(tok) {
  if (tok) localStorage.setItem("finance_os_session_token", tok);
  else localStorage.removeItem("finance_os_session_token");
}
function authHeaders() {
  const h = {};
  const token = getApiToken();
  const sess = getSessionToken();
  if (token) h.Authorization = `Bearer ${token}`;
  if (sess) h["X-Session-Token"] = sess;
  return h;
}
async function probeTouchIdStatus() {
  const invoke = window.__TAURI__?.core?.invoke;
  state.touchidProbed = true;
  if (!invoke) {
    state.touchidAvailable = false;
    state.touchidError = "";
    return false;
  }
  try {
    const ok = Boolean(await invoke("touchid_status"));
    state.touchidAvailable = ok;
    state.touchidError = "";
    return ok;
  } catch (err) {
    console.warn("[finora] touchid_status failed:", err);
    state.touchidAvailable = false;
    state.touchidError = String(err || "IPC blocked");
    return false;
  }
}
function isRemoteShellUnconfigured() {
  return (location.protocol === "tauri:" || location.hostname === "tauri.localhost") && !getApiBase();
}

async function api(url, opts = {}) {
  const base = getApiBase();
  const token = getApiToken();
  const sess = getSessionToken();
  const headers = { "Content-Type": "application/json", ...(opts.headers || {}) };
  if (token) headers.Authorization = `Bearer ${token}`;
  if (sess) headers["X-Session-Token"] = sess;
  const res = await fetch(`${base}${url}`, { credentials: "include", ...opts, headers });
  const data = await res.json().catch(() => ({}));
  if (res.status === 401) {
    if (data.screen_locked) {
      state.authStatus.screen_locked = true;
      if (data.username) state.authStatus.username = data.username;
      showLockScreen("Locked");
    }
    const err = new Error(data.error ? translateError(data.error) : "Sign in required");
    err.status = 401;
    err.screenLocked = Boolean(data.screen_locked);
    err.vaultLocked = Boolean(data.vault_locked);
    err.kekMode = data.kek_mode || "managed";
    throw err;
  }
  if (!res.ok) throw new Error(data.error ? translateError(data.error) : `Request failed (${res.status})`);
  return data;
}

let authSlideTimer = null;
let authSlideIdx = 0;

const AUTH_SLIDES = [
  { eye: "auth.s1_eye", title: "auth.s1_title", desc: "auth.s1_desc", stat: "auth.s1_stat", lbl: "auth.s1_lbl" },
  { eye: "auth.s2_eye", title: "auth.s2_title", desc: "auth.s2_desc", stat: "auth.s2_stat", lbl: "auth.s2_lbl" },
  { eye: "auth.s3_eye", title: "auth.s3_title", desc: "auth.s3_desc", stat: "auth.s3_stat", lbl: "auth.s3_lbl" },
];

function passwordScore(pw) {
  let s = 0;
  if (pw.length >= 8) s += 1;
  if (pw.length >= 12) s += 1;
  if (/[A-Z]/.test(pw) && /[a-z]/.test(pw)) s += 1;
  if (/[0-9]/.test(pw) || /[^A-Za-z0-9]/.test(pw)) s += 1;
  return Math.min(4, Math.max(pw.length ? 1 : 0, s));
}

function showWorkspaceShell() {
  clearInterval(authSlideTimer);
  authSlideTimer = null;
  lastActivityMs = Date.now();
  document.getElementById("auth-root").hidden = true;
  document.getElementById("auth-root").innerHTML = "";
  document.getElementById("app-shell").classList.remove("auth-mode");
  document.getElementById("app-shell").hidden = false;
}

function authShowcaseHtml() {
  return `
    <section class="auth-showcase" data-tauri-drag-region="deep" aria-label="${esc(t("auth.aria_highlights"))}">
      <div class="auth-orb a" aria-hidden="true"></div>
      <div class="auth-orb b" aria-hidden="true"></div>
      <svg class="auth-lines" viewBox="0 0 800 900" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <defs>
          <linearGradient id="flowGrad" x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stop-color="#7cb3ff" stop-opacity="0"/>
            <stop offset="50%" stop-color="#93c5fd" stop-opacity="1"/>
            <stop offset="100%" stop-color="#ffffff" stop-opacity="0"/>
          </linearGradient>
        </defs>
        <line class="grid-line" x1="0" y1="180" x2="800" y2="180"/>
        <line class="grid-line" x1="0" y1="360" x2="800" y2="360"/>
        <line class="grid-line" x1="0" y1="540" x2="800" y2="540"/>
        <line class="grid-line" x1="0" y1="720" x2="800" y2="720"/>
        <line class="grid-line" x1="160" y1="0" x2="160" y2="900"/>
        <line class="grid-line" x1="400" y1="0" x2="400" y2="900"/>
        <line class="grid-line" x1="640" y1="0" x2="640" y2="900"/>
        <path class="flow-line" d="M-40 620 C 160 560, 260 440, 440 430 S 660 280, 840 210"/>
        <path class="flow-line slow" d="M-40 730 C 190 660, 320 590, 490 500 S 690 360, 850 310"/>
        <path class="flow-line fast" d="M-40 420 C 150 340, 300 390, 460 260 S 670 150, 840 120"/>
        <path class="flow-line slow" d="M-60 260 L 860 660"/>
      </svg>

      <div class="auth-top-brand" data-tauri-drag-region="deep">
        <div class="auth-brand-row">${BRAND_MARK_HTML}<span data-auth-brand>${esc(getBrandName())}</span></div>
        <span class="auth-brand-pill" data-auth-pill>${esc(t("auth.pill"))}</span>
      </div>

      <div class="auth-slides-wrap">
        <div class="auth-slides-track" id="auth-slides-track" style="transform:translateX(-${authSlideIdx * 100}%)">
          ${AUTH_SLIDES.map((s, i) => `
            <article class="auth-slide" data-slide-idx="${i}" data-no-i18n>
              <div class="auth-slide-eyebrow">${esc(t(s.eye))}</div>
              <h2>${esc(t(s.title))}</h2>
              <p>${esc(t(s.desc))}</p>
              <div class="auth-mini-visual">
                <div><strong class="num">${esc(t(s.stat))}</strong><span>${esc(t(s.lbl))}</span></div>
              </div>
            </article>
          `).join("")}
        </div>
      </div>

      <div style="display:grid;gap:18px">
        <div class="auth-slide-nav" role="tablist" aria-label="${esc(t("auth.aria_slides"))}">
          ${AUTH_SLIDES.map((_, i) => `<button type="button" class="auth-dot-btn ${i === authSlideIdx ? "active" : (i < authSlideIdx ? "done" : "")}" data-slide="${i}" aria-label="Slide ${i + 1}"><i></i></button>`).join("")}
        </div>
        <div class="auth-showcase-foot">
          <span data-auth-foot-left>${esc(t("auth.foot_left"))}</span>
          <span data-auth-foot-right>${esc(t("auth.foot_right"))}</span>
        </div>
      </div>
    </section>`;
}

function updateAuthShowcaseLang(root) {
  if (!root) return;
  const showcase = root.querySelector(".auth-showcase");
  if (!showcase) return;
  showcase.setAttribute("aria-label", t("auth.aria_highlights"));
  const brand = showcase.querySelector("[data-auth-brand]");
  if (brand) brand.textContent = getBrandName();
  const pill = showcase.querySelector("[data-auth-pill]");
  if (pill) pill.textContent = t("auth.pill");
  showcase.querySelectorAll(".auth-slide").forEach((el, i) => {
    const s = AUTH_SLIDES[i];
    if (!s) return;
    const eye = el.querySelector(".auth-slide-eyebrow");
    const h2 = el.querySelector("h2");
    const p = el.querySelector("p");
    const stat = el.querySelector(".auth-mini-visual strong");
    const lbl = el.querySelector(".auth-mini-visual span");
    if (eye) eye.textContent = t(s.eye);
    if (h2) h2.textContent = t(s.title);
    if (p) p.textContent = t(s.desc);
    if (stat) stat.textContent = t(s.stat);
    if (lbl) lbl.textContent = t(s.lbl);
  });
  const nav = showcase.querySelector(".auth-slide-nav");
  if (nav) nav.setAttribute("aria-label", t("auth.aria_slides"));
  const fl = showcase.querySelector("[data-auth-foot-left]");
  if (fl) fl.textContent = t("auth.foot_left");
  const fr = showcase.querySelector("[data-auth-foot-right]");
  if (fr) fr.textContent = t("auth.foot_right");
}

function mountAuthShell(paneHtml, onMount) {
  const root = document.getElementById("auth-root");
  const shell = document.getElementById("app-shell");
  shell.classList.add("auth-mode");
  shell.hidden = true;
  root.hidden = false;

  // Keep left showcase mounted continuously so flowing lines & carousel never reset on step change!
  const existingPane = root.querySelector(".auth-form-box");
  const langBarHtml = `<div style="display:flex;justify-content:flex-end;margin-bottom:10px" data-no-i18n>
    <select class="mini-select" id="auth-lang-select" aria-label="Language" style="min-width:118px">
      ${LANG_OPTIONS.map(o => `<option value="${o.id}" ${getLang() === o.id ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
    </select>
  </div>`;
  const bindAuthLang = () => {
    const sel = document.getElementById("auth-lang-select");
    if (sel) sel.onchange = () => {
      setLang(sel.value);
      renderAuthExperience(state._lastAuthMode || "login", "");
    };
  };
  if (existingPane) {
    updateAuthShowcaseLang(root);
    existingPane.innerHTML = langBarHtml + paneHtml;
    translateUiText(existingPane);
    bindAuthLang();
    if (onMount) onMount(root);
    return;
  }

  root.innerHTML = `<div class="auth-shell">${authShowcaseHtml()}<section class="auth-pane" data-tauri-drag-region><div class="auth-form-box">${langBarHtml}${paneHtml}</div></section></div>`;
  translateUiText(root);
  bindAuthLang();

  const applySlide = idx => {
    authSlideIdx = (idx + AUTH_SLIDES.length) % AUTH_SLIDES.length;
    const track = document.getElementById("auth-slides-track");
    if (track) track.style.transform = `translateX(-${authSlideIdx * 100}%)`;
    root.querySelectorAll("[data-slide]").forEach((b, i) => {
      b.classList.toggle("active", i === authSlideIdx);
      b.classList.toggle("done", i < authSlideIdx);
      const bar = b.querySelector("i");
      if (bar && i === authSlideIdx) { bar.style.animation = "none"; void bar.offsetWidth; bar.style.animation = ""; }
    });
  };
  root.querySelectorAll("[data-slide]").forEach(btn => {
    btn.onclick = () => { applySlide(Number(btn.dataset.slide)); };
  });
  clearInterval(authSlideTimer);
  authSlideTimer = setInterval(() => {
    if (document.getElementById("auth-root").hidden) { clearInterval(authSlideTimer); return; }
    applySlide(authSlideIdx + 1);
  }, 4600);

  if (onMount) onMount(root);
}

function downloadRecoveryKeyTxt(rk, username, fp) {
  const user = username || state.authStatus?.username || "user";
  const body = [
    `Finora (财序 · Finora) — Offline Vault Recovery Key`,
    `Account: ${user}`,
    `Fingerprint: ${fp || "—"}`,
    `Generated: ${new Date().toISOString().slice(0, 19).replace("T", " ")} UTC`,
    ``,
    `Recovery Key (store offline, never share):`,
    `${rk}`,
    ``,
    `If you lose BOTH your login password and this Recovery Key,`,
    `your SQLCipher AES-256 encrypted vault cannot be recovered.`,
  ].map(tr).join("\n");
  const blob = new Blob([body], { type: "text/plain;charset=utf-8" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = `finora-recovery-key-${user}.txt`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

function downloadRecoveryCodesTxt(codes, username) {
  const user = username || state.authStatus?.username || "user";
  const body = [
    `Finora (财序 · Finora) — Two-Factor Recovery Codes`,
    `Account: ${user}`,
    `Generated: ${new Date().toISOString().slice(0, 19).replace("T", " ")} UTC`,
    ``,
    `Each code can be used ONCE if you lose access to your authenticator app.`,
    `Store this file somewhere safe (password manager or printed copy).`,
    ``,
    ...codes.map((c, i) => `${i + 1}. ${c}`),
    ``,
  ].map(tr).join("\n");
  const blob = new Blob([body], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `finora-recovery-codes-${user}.txt`;
  a.click();
  URL.revokeObjectURL(url);
}

async function copyTextSafe(text) {
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch { /* fall through */ }
  const ta = document.createElement("textarea");
  ta.value = text;
  ta.style.position = "fixed";
  ta.style.opacity = "0";
  document.body.appendChild(ta);
  ta.select();
  let ok = false;
  try { ok = document.execCommand("copy"); } catch { ok = false; }
  ta.remove();
  return ok;
}

function renderAuthExperience(mode = "login", errMsg = "", extra = {}) {
  state._lastAuthMode = mode;
  // modes: "setup" | "login" | "mfa" | "setup-mfa" | "server"
  const isSetup = mode === "setup" || mode === "setup-mfa";
  const isServer = mode === "server";
  const segPos = isServer ? "1" : "0";
  const primaryTabLabel = state.authStatus?.auth_configured ? "Sign in" : "Create account";
  const primaryMode = state.authStatus?.auth_configured ? "login" : "setup";

  let stepHtml = "";
  if (mode === "server") {
    const foundList = state.discoveredServers || [];
    stepHtml = `
      <div class="auth-step-slide">
        <h1 class="auth-title">Connect to a server</h1>
        <p class="auth-sub">${state.scanningLan ? "Looking for Finora on your Wi-Fi…" : "Pick a discovered server on your network, or enter its address."}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        ${foundList.length ? `<div class="stack" style="gap:8px;margin-bottom:14px">
          ${foundList.map((s, i) => `<button type="button" class="event-card" data-pick-srv="${i}" style="padding:11px 13px">
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
              <strong>${esc(s.instance_name || s.host)}</strong>
              <span class="tag ${s.auth_required ? "ok" : ""}">${s.auth_required ? "Locked" : "Open"}</span>
            </div>
            <div class="tx-sub num">${esc(s.url)} · fp <code>${esc(s.key_fingerprint || "—")}</code></div>
          </button>`).join("")}
        </div>` : ""}
        <form id="connect-server-form" class="stack" style="gap:13px">
          <label class="auth-field">Server address
            <input name="base" id="connect-base-input" type="url" placeholder="http://192.168.1.50:17420" value="${esc(getApiBase())}" required>
          </label>
          <details class="auth-adv" ${getApiToken() ? "open" : ""}>
            <summary>Advanced: API token (optional)</summary>
            <label class="auth-field">FINANCE_API_TOKEN<input name="token" type="password" placeholder="Only if enabled on host" value="${esc(getApiToken())}"></label>
          </details>
          <button class="ctl primary auth-submit" type="submit">Connect</button>
        </form>
        <div class="auth-footer-links">
          <button class="text-link" type="button" id="server-back-btn">← Back</button>
          <button class="text-link" type="button" id="lan-scan-btn" ${state.scanningLan ? "disabled" : ""}>${state.scanningLan ? "Scanning…" : "Rescan network"}</button>
        </div>
        ${getApiBase() ? `<div class="auth-footer-links u-mt-8"><button class="text-link" type="button" id="connect-clear-btn">Reset to local vault</button><span></span></div>` : ""}
      </div>`;
  } else if (mode === "mfa") {
    stepHtml = `
      <div class="auth-step-slide">
        <h1 class="auth-title">Two-factor check</h1>
        <p class="auth-sub">Enter the 6-digit code from your authenticator app or a recovery code.</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="mfa-verify-form" class="stack" style="gap:14px">
          <label class="auth-field">Authenticator / recovery code
            <input name="code" autocomplete="one-time-code" inputmode="text" placeholder="123456 or XXXX-XXXX" required autofocus>
          </label>
          <button class="ctl primary auth-submit" type="submit">Verify &amp; sign in</button>
        </form>
        <div class="auth-footer-links"><button class="text-link" type="button" id="mfa-back-btn">← Back to password</button><span>±30s clock tolerance</span></div>
      </div>`;
  } else if (mode === "save-recovery") {
    const rk = extra.recoveryKey || "";
    const fp = extra.recoveryFp || "";
    stepHtml = `
      <div class="auth-step-slide" data-no-i18n>
        <h1 class="auth-title">${esc(t("enc.rk_title"))}</h1>
        <p class="auth-sub">${esc(t("enc.rk_sub"))}</p>
        <div class="banner warn" style="margin-bottom:12px">${esc(t("enc.rk_warn"))}</div>
        <div style="background:var(--surface-2);border:1px solid var(--line);border-radius:var(--radius);padding:12px;margin-bottom:10px">
          <code style="display:block;font-size:12.5px;line-height:1.6;word-break:break-all;user-select:all;color:var(--ink)">${esc(rk)}</code>
          ${fp ? `<div class="tx-sub" style="margin-top:6px">${esc(t("enc.rk_fp"))}: <code>${esc(fp)}</code></div>` : ""}
        </div>
        <div style="display:flex;gap:8px;margin-bottom:12px">
          <button class="ctl sm" type="button" id="rk-setup-copy" style="flex:1">${esc(t("enc.rk_copy"))}</button>
          <button class="ctl sm" type="button" id="rk-setup-dl" style="flex:1">${esc(t("enc.rk_dl"))}</button>
        </div>
        <label style="display:flex;align-items:center;gap:8px;font-size:13px;margin-bottom:12px;cursor:pointer">
          <input type="checkbox" id="rk-setup-ack">
          <span>${esc(t("enc.rk_confirm"))}</span>
        </label>
        <button class="ctl primary auth-submit" type="button" id="rk-setup-continue" disabled>${esc(t("enc.rk_continue"))}</button>
      </div>`;
  } else if (mode === "reset-recovery") {
    stepHtml = `
      <div class="auth-step-slide" data-no-i18n>
        <h1 class="auth-title">${esc(t("enc.reset_title"))}</h1>
        <p class="auth-sub">${esc(t("enc.reset_sub"))}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="reset-recovery-form" class="stack" style="gap:13px">
          <label class="auth-field">${esc(t("analytics.current_period") === "当前周期" ? "用户名" : (t("analytics.current_period") === "Gekozen periode" ? "Gebruikersnaam" : "Username"))}<input name="username" autocomplete="username" required autofocus></label>
          <label class="auth-field">${esc(t("enc.rk_label"))}<input name="recovery_key" autocomplete="off" placeholder="finora-rk-XXXX-..." required></label>
          <label class="auth-field">${esc(t("enc.new_pw"))}<input name="new_password" type="password" autocomplete="new-password" minlength="8" required></label>
          <label class="auth-field">${esc(t("enc.confirm_pw"))}<input name="confirm" type="password" autocomplete="new-password" minlength="8" required></label>
          <button class="ctl primary auth-submit" type="submit">${esc(t("enc.reset_btn"))}</button>
        </form>
        <div class="auth-footer-links">
          <button class="text-link" type="button" id="rk-reset-back">${esc(t("enc.reset_back"))}</button>
          <span>SQLCipher AES-256</span>
        </div>
      </div>`;
  } else if (mode === "setup-mfa") {
    const enroll = extra.enroll;
    const recovery = extra.recovery;
    if (recovery) {
      stepHtml = `
        <div class="auth-step-slide">
          <h1 class="auth-title">Save recovery codes</h1>
          <p class="auth-sub">Store these single-use backup codes safely. They are shown only once.</p>
          <div class="recovery-grid" style="margin-bottom:12px">${recovery.map(c => `<code>${esc(c)}</code>`).join("")}</div>
          <div style="display:flex;gap:8px;margin-bottom:12px">
            <button class="ctl sm" type="button" id="setup-rc-copy" style="flex:1">Copy codes</button>
            <button class="ctl sm" type="button" id="setup-rc-dl" style="flex:1">Download .txt</button>
          </div>
          <button class="ctl primary auth-submit" type="button" id="setup-mfa-done">Enter Finora →</button>
        </div>`;
    } else {
      stepHtml = `
        <div class="auth-step-slide">
          <h1 class="auth-title">Protect with 2FA</h1>
          <p class="auth-sub">Scan this offline QR code with Google Authenticator, 1Password, or Authy.</p>
          ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
          <div class="qr-box" style="margin-bottom:10px">${enroll.qr_svg}</div>
          <div class="tx-sub" style="text-align:center;margin-bottom:12px">Key: <code class="mfa-secret">${esc(enroll.secret)}</code></div>
          <form id="setup-mfa-confirm" class="stack u-gap-12">
            <label class="auth-field">6-digit confirmation code<input name="code" inputmode="numeric" maxlength="6" placeholder="123456" required autofocus></label>
            <button class="ctl primary auth-submit" type="submit">Activate 2FA</button>
          </form>
          <div class="auth-footer-links"><button class="text-link" type="button" id="setup-mfa-skip">Skip for now →</button><span>Can enable anytime in Settings</span></div>
        </div>`;
    }
  } else if (mode === "onboarding") {
    const defaultOb = {
      step: 1,
      ebSub: 1,
      mfaDone: Boolean(state.authStatus?.mfa_enabled),
      prefsSaved: false,
      currency: "EUR",
      day: 1,
      theme: localStorage.getItem("finora_theme") || "system",
      ebAppId: "",
      ebPemText: "",
      ebPemName: "",
      ebConfigured: Boolean(state.integrations?.enable_banking?.configured),
      ebSessions: Array.isArray(state.integrations?.enable_banking?.sessions) ? state.integrations.enable_banking.sessions : [],
      etConfigured: Boolean(state.integrations?.etoro?.configured),
      etPosCount: 0,
      mcpEnabled: Boolean(state.mcpStatus?.enabled),
      mcpToken: "",
    };
    const ob = { ...defaultOb, ...(extra.ob || {}) };
    const step = Math.min(6, Math.max(1, Number(ob.step || 1)));
    const ebSub = Math.min(4, Math.max(1, Number(ob.ebSub || 1)));
    const checkSvgHtml = (msg, inline = false) => `
      <div class="onb-celebrate-wrap ${inline ? "inline" : ""}">
        <div class="onb-check-stage">
          <span class="onb-check-ripple"></span>
          <span class="onb-spark"></span><span class="onb-spark"></span><span class="onb-spark"></span>
          <span class="onb-spark"></span><span class="onb-spark"></span><span class="onb-spark"></span>
          <svg class="onb-check-svg" viewBox="0 0 64 64" aria-hidden="true">
            <circle class="onb-check-bg" cx="32" cy="32" r="26"/>
            <circle class="onb-check-ring" cx="32" cy="32" r="26"/>
            <path class="onb-check-mark" d="M21 33.2l7.4 7.4L44 24.4"/>
          </svg>
        </div>
        ${msg ? `<div class="onb-celebrate-msg">${esc(msg)}</div>` : ""}
      </div>`;
    const progressHtml = `
      <div class="onb-progress" aria-label="${esc(t("onb.step_label", { n: step, total: 6 }))}">
        ${[1, 2, 3, 4, 5, 6].map(i => `<span class="onb-progress-bar ${i <= step ? "done" : ""}"></span>`).join("")}
        <span class="onb-progress-lbl">${esc(t("onb.step_label", { n: step, total: 6 }))}</span>
        ${step === 3 ? `<span class="onb-sub-badge">${esc(t("onb.sub_label", { n: ebSub, total: 4 }))}</span>` : ""}
      </div>`;
    let inner = "";
    if (step === 1) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s1_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s1_sub"))}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        ${ob.mfaDone
          ? `<div class="banner ok" style="margin-bottom:14px">✓ ${esc(t("onb.s1_done"))}</div>
             <div class="onb-actions"><button class="ctl primary auth-submit" type="button" id="onb-skip-step">${esc(t("onb.next"))}</button></div>`
          : `<div class="banner" style="margin-bottom:14px">${esc(t("onb.s1_hint"))}</div>
             <div class="stack" style="gap:10px">
               <button class="ctl primary auth-submit" type="button" id="onb-setup-mfa-btn">${esc(t("onb.s1_cta"))}</button>
               <div class="onb-actions" style="justify-content:flex-end">
                 <button class="ctl ghost" type="button" id="onb-skip-step">${esc(t("onb.skip_step"))} →</button>
               </div>
             </div>`}`;
    } else if (step === 2) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s2_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s2_sub"))}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="onb-step2-form" class="stack" style="gap:12px">
          <label class="auth-field">${esc(t("onb.s2_currency"))}
            <select name="base_currency" style="height:40px;border:1px solid var(--line);border-radius:var(--radius);padding:0 10px;background:var(--surface);color:var(--ink)">
              ${["EUR", "USD", "GBP", "CNY", "CHF", "JPY"].map(c => `<option value="${c}" ${ob.currency === c ? "selected" : ""}>${c}</option>`).join("")}
            </select>
          </label>
          <label class="auth-field">${esc(t("onb.s2_day"))}
            <input name="month_start_day" type="number" min="1" max="28" value="${esc(ob.day)}" required>
          </label>
          <label class="auth-field">${esc(t("onb.s2_theme"))}
            <select name="theme" style="height:40px;border:1px solid var(--line);border-radius:var(--radius);padding:0 10px;background:var(--surface);color:var(--ink)">
              <option value="system" ${ob.theme === "system" ? "selected" : ""}>${esc(t("onb.theme_system"))}</option>
              <option value="light" ${ob.theme === "light" ? "selected" : ""}>${esc(t("onb.theme_light"))}</option>
              <option value="dark" ${ob.theme === "dark" ? "selected" : ""}>${esc(t("onb.theme_dark"))}</option>
            </select>
          </label>
          <div class="onb-actions" style="margin-top:4px">
            <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
            <button class="ctl primary auth-submit" type="submit">${esc(t("onb.save_next"))}</button>
            <button class="ctl ghost" type="button" id="onb-skip-step">${esc(t("onb.skip_step"))}</button>
          </div>
        </form>`;
    } else if (step === 3 && ebSub === 1) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s3_1_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s3_1_sub"))}</p>
        <div class="banner" style="margin-bottom:12px">${esc(t("onb.s3_1_hint"))}</div>
        <div class="onb-copy-row" style="margin-bottom:16px">
          <code>https://enablebanking.com/sign-in/</code>
          <button class="ctl sm" type="button" id="onb-eb-open-cp">${esc(t("onb.open_site"))}</button>
        </div>
        <div class="onb-actions">
          <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
          <button class="ctl primary auth-submit" type="button" id="onb-eb-next">${esc(t("onb.s3_1_done"))}</button>
          <button class="ctl ghost" type="button" id="onb-skip-bank">${esc(t("onb.skip_bank"))}</button>
        </div>`;
    } else if (step === 3 && ebSub === 2) {
      const cbUrl = "https://bozelf200.github.io/finora/callback.html";
      const privUrl = "https://bozelf200.github.io/finora/privacy.html";
      const termsUrl = "https://bozelf200.github.io/finora/terms.html";
      inner = `
        <h1 class="auth-title">${esc(t("onb.s3_2_title"))}</h1>
        <div class="onb-guide-wrap" id="onb-guide-img" role="button" tabindex="0" aria-label="Enlarge Enable Banking guide">
          <img class="onb-guide-thumb" src="/enable-banking-guide.png" alt="Enable Banking setup guide">
          <span class="onb-guide-zoom-pill">⤢</span>
        </div>
        <div class="stack" style="gap:6px;margin-bottom:10px">
          <div class="onb-copy-row"><code>${esc(cbUrl)}</code><button class="ctl sm" type="button" data-onb-copy="${esc(cbUrl)}">${esc(t("onb.copy"))}</button></div>
          <div class="onb-copy-row"><code>${esc(privUrl)}</code><button class="ctl sm" type="button" data-onb-copy="${esc(privUrl)}">${esc(t("onb.copy"))}</button></div>
          <div class="onb-copy-row"><code>${esc(termsUrl)}</code><button class="ctl sm" type="button" data-onb-copy="${esc(termsUrl)}">${esc(t("onb.copy"))}</button></div>
        </div>
        <div class="banner" style="margin-bottom:12px;font-size:12px">${esc(t("onb.s3_2_hint"))}</div>
        <div class="stack" style="gap:8px">
          <button class="ctl primary auth-submit" type="button" id="onb-eb-next">${esc(t("onb.s3_2_done"))}</button>
          <div class="onb-actions" style="justify-content:space-between">
            <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
            <button class="ctl ghost" type="button" id="onb-skip-bank">${esc(t("onb.skip_bank"))}</button>
          </div>
        </div>`;
    } else if (step === 3 && ebSub === 3) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s3_3_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s3_3_sub"))}</p>
        ${errMsg ? `<div class="banner warn" style="margin-bottom:10px">${esc(errMsg)}</div>` : ""}
        ${ob.ebConfigured ? `<div class="banner ok" style="margin-bottom:10px">✓ ${esc(t("onb.s3_3_saved"))}</div>` : ""}
        <form id="onb-eb-cfg-form" class="stack" style="gap:11px">
          <label class="auth-field">${esc(t("onb.s3_3_appid"))}
            <input name="app_id" placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" value="${esc(ob.ebAppId)}" autocomplete="off">
          </label>
          <label class="onb-file-drop" for="onb-pem-file">
            <strong>${esc(t("onb.s3_3_drop"))}</strong>
            <span>${esc(t("onb.s3_3_drop_sub"))}</span>
            ${ob.ebPemName ? `<div class="onb-file-pill">✓ ${esc(t("onb.s3_3_loaded", { name: ob.ebPemName }))}</div>` : ""}
            <input id="onb-pem-file" type="file" accept=".pem,.key,.txt" hidden>
          </label>
          <details class="auth-adv">
            <summary>${esc(t("onb.s3_3_manual"))}</summary>
            <textarea name="pem_manual" rows="4" placeholder="-----BEGIN PRIVATE KEY-----" style="width:100%;margin-top:6px;font-family:monospace;font-size:11px">${esc(ob.ebPemText)}</textarea>
          </details>
          <div class="onb-actions" style="margin-top:2px">
            <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
            <button class="ctl primary auth-submit" type="submit" id="onb-eb-cfg-submit">${esc(t("onb.s3_3_save"))}</button>
            <button class="ctl ghost" type="button" id="onb-skip-bank">${esc(t("onb.skip_bank"))}</button>
          </div>
        </form>`;
    } else if (step === 3 && ebSub === 4) {
      const sessions = Array.isArray(ob.ebSessions) ? ob.ebSessions : [];
      inner = `
        <h1 class="auth-title">${esc(t("onb.s3_4_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s3_4_sub"))}</p>
        ${errMsg ? `<div class="banner warn" style="margin-bottom:10px">${esc(errMsg)}</div>` : ""}
        ${!ob.ebConfigured ? `<div class="banner warn" style="margin-bottom:10px">${esc(t("onb.s3_4_need_cfg"))}</div>` : ""}
        <div class="stack" style="gap:8px;margin-bottom:12px">
          ${sessions.length
            ? sessions.map(s => `<div class="onb-list-card"><div><strong>${esc(s.aspsp_name || "Bank")}</strong><span>${esc(s.aspsp_country || "")}</span></div><span class="tag ok">✓</span></div>`).join("")
            : `<div class="tx-sub" style="padding:10px 4px">${esc(t("onb.s3_4_empty"))}</div>`}
          <button class="ctl" type="button" id="onb-link-bank-btn" ${ob.ebConfigured ? "" : "disabled"} style="width:100%;justify-content:center;border-style:dashed;color:var(--accent);border-color:var(--accent-fill)">
            ${esc(t(sessions.length ? "onb.s3_4_add_more" : "onb.s3_4_add"))}
          </button>
        </div>
        <div class="onb-actions">
          <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
          <button class="ctl primary auth-submit" type="button" id="onb-eb-next">${esc(t("onb.s3_4_next"))}</button>
          <button class="ctl ghost" type="button" id="onb-skip-bank">${esc(t("onb.skip_step"))}</button>
        </div>`;
    } else if (step === 4) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s4_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s4_sub"))}</p>
        ${errMsg ? `<div class="banner warn" style="margin-bottom:10px">${esc(errMsg)}</div>` : ""}
        <div class="stack" style="gap:8px;margin-bottom:14px">
          <div class="onb-list-card">
            <div><strong>eToro Portfolio</strong><span>${ob.etConfigured ? esc(t("onb.s4_etoro_synced", { n: ob.etPosCount })) : esc(t("onb.s4_etoro_desc"))}</span></div>
            <button class="ctl sm ${ob.etConfigured ? "" : "primary"}" type="button" id="onb-etoro-btn">${esc(t(ob.etConfigured ? "onb.s4_edit" : "onb.s4_connect"))}</button>
          </div>
          <div class="onb-list-card" style="opacity:0.78">
            <div><strong>${esc(t("onb.s4_other_t"))}</strong><span>${esc(t("onb.s4_other_d"))}</span></div>
            <span class="tag">${esc(t("onb.s4_optional"))}</span>
          </div>
        </div>
        <div class="onb-actions">
          <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
          <button class="ctl primary auth-submit" type="button" id="onb-skip-step">${esc(t("onb.s4_next"))}</button>
          <button class="ctl ghost" type="button" id="onb-step4-skip">${esc(t("onb.skip_step"))}</button>
        </div>`;
    } else if (step === 5) {
      inner = `
        <h1 class="auth-title">${esc(t("onb.s5_title"))}</h1>
        <p class="auth-sub">${esc(t("onb.s5_sub"))}</p>
        ${errMsg ? `<div class="banner warn" style="margin-bottom:10px">${esc(errMsg)}</div>` : ""}
        <div class="banner" style="margin-bottom:12px;font-size:12px">${esc(t("onb.s5_privacy"))}</div>
        <div class="onb-list-card" style="margin-bottom:12px">
          <div><strong>MCP Server</strong><span>127.0.0.1:17422/mcp</span></div>
          <span class="tag ${ob.mcpEnabled ? "ok" : ""}">${esc(t(ob.mcpEnabled ? "onb.s5_status_on" : "onb.s5_status_off"))}</span>
        </div>
        ${ob.mcpToken
          ? `<div class="banner ok" style="margin-bottom:12px">
               <div style="font-size:11.5px;margin-bottom:6px">${esc(t("onb.s5_token_warn"))}</div>
               <div class="onb-copy-row"><code>${esc(ob.mcpToken)}</code><button class="ctl sm" type="button" data-onb-copy="${esc(ob.mcpToken)}">${esc(t("onb.copy"))}</button></div>
             </div>`
          : (!ob.mcpEnabled ? `<button class="ctl" type="button" id="onb-mcp-enable-btn" style="width:100%;justify-content:center;margin-bottom:12px;color:var(--accent);border-color:var(--accent-fill)">${esc(t("onb.s5_enable"))}</button>` : "")}
        <div class="onb-actions">
          <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
          <button class="ctl primary auth-submit" type="button" id="onb-skip-step">${esc(t("onb.next"))}</button>
          <button class="ctl ghost" type="button" id="onb-step5-skip">${esc(t("onb.skip_step"))}</button>
        </div>`;
    } else {
      const bankCount = Array.isArray(ob.ebSessions) ? ob.ebSessions.length : 0;
      inner = `
        ${checkSvgHtml("", true)}
        <h1 class="auth-title" style="text-align:center">${esc(t("onb.s6_title"))}</h1>
        <p class="auth-sub" style="text-align:center">${esc(t("onb.s6_sub"))}</p>
        <div class="onb-summary-list">
          <div class="onb-summary-row"><span class="onb-dot ${ob.mfaDone ? "ok" : ""}">${ob.mfaDone ? "✓" : "○"}</span><span>${esc(ob.mfaDone ? t("onb.sum_mfa_on") : t("onb.sum_mfa_off"))}</span></div>
          <div class="onb-summary-row"><span class="onb-dot ${ob.prefsSaved ? "ok" : ""}">${ob.prefsSaved ? "✓" : "○"}</span><span>${esc(ob.prefsSaved ? t("onb.sum_prefs", { cur: ob.currency, day: ob.day }) : t("onb.sum_prefs_skip"))}</span></div>
          <div class="onb-summary-row"><span class="onb-dot ${bankCount > 0 ? "ok" : ""}">${bankCount > 0 ? "✓" : "○"}</span><span>${esc(bankCount > 0 ? t("onb.sum_banks_on", { n: bankCount }) : t("onb.sum_banks_off"))}</span></div>
          <div class="onb-summary-row"><span class="onb-dot ${ob.etConfigured ? "ok" : ""}">${ob.etConfigured ? "✓" : "○"}</span><span>${esc(ob.etConfigured ? t("onb.sum_inv_on", { n: ob.etPosCount }) : t("onb.sum_inv_off"))}</span></div>
          <div class="onb-summary-row"><span class="onb-dot ${ob.mcpEnabled ? "ok" : ""}">${ob.mcpEnabled ? "✓" : "○"}</span><span>${esc(ob.mcpEnabled ? t("onb.sum_mcp_on") : t("onb.sum_mcp_off"))}</span></div>
        </div>
        <div class="onb-actions">
          <button class="ctl ghost" type="button" id="onb-prev-step">${esc(t("onb.back"))}</button>
          <button class="ctl primary auth-submit" type="button" id="onb-enter-app">${esc(t("onb.enter_btn"))}</button>
        </div>`;
    }
    stepHtml = `<div class="auth-step-slide onb-step-enter" data-no-i18n>${progressHtml}${inner}</div>`;
  } else if (mode === "unlock") {
    const kekMode = extra.kekMode || state.authStatus?.kek_mode || "password";
    stepHtml = `
      <div class="auth-step-slide">
        <h1 class="auth-title">Unlock your vault</h1>
        <p class="auth-sub">Enter your password to unwrap your vault encryption key.</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="vault-unlock-form" class="stack" style="gap:14px">
          <label class="auth-field">Password<input name="password" type="password" autocomplete="current-password" required autofocus></label>
          <button class="ctl primary auth-submit" type="submit">Unlock vault</button>
        </form>
        <div class="auth-footer-links">
          <button class="text-link" type="button" id="unlock-logout-btn">Sign out</button>
          <span>KEK mode: ${esc(kekMode)}</span>
        </div>
      </div>`;
  } else if (mode === "restore-fosbak") {
    stepHtml = `
      <div class="auth-step-slide onb-step-enter" data-no-i18n>
        <h1 class="auth-title">${esc(t("rec.fosbak_title"))}</h1>
        <p class="auth-sub">${esc(t("rec.fosbak_sub"))}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="rec-fosbak-form" class="stack" style="gap:11px">
          ${!state.authStatus?.authenticated ? `
            <label class="auth-field">Username<input name="username" autocomplete="username" minlength="2" required></label>
            <label class="auth-field">Password (min 8 chars)<input name="password" type="password" autocomplete="new-password" minlength="8" required></label>
          ` : ""}
          <label class="onb-file-drop" for="rec-fosbak-file">
            <strong>${esc(t("rec.fosbak_pick"))}</strong>
            ${extra.bakName ? `<div class="onb-file-pill">✓ ${esc(extra.bakName)}</div>` : `<span>.fosbak / .json</span>`}
            <input id="rec-fosbak-file" type="file" accept=".fosbak,.json" hidden>
          </label>
          <label class="auth-field">${esc(t("rec.fosbak_secret"))}
            <textarea name="secret" rows="2" placeholder="finora-bak-... / passphrase" required style="font-family:monospace;font-size:11.5px"></textarea>
          </label>
          <button class="ctl primary auth-submit" type="submit" id="rec-fosbak-btn">${esc(t("rec.fosbak_btn"))}</button>
        </form>
        <div class="auth-footer-links">
          <button class="text-link" type="button" id="rec-back-setup">${esc(t("onb.back"))}</button>
          <span>AES-256-GCM · X25519</span>
        </div>
      </div>`;
  } else if (mode === "restore-phone") {
    const qr = extra.qr || null;
    stepHtml = `
      <div class="auth-step-slide onb-step-enter" data-no-i18n>
        <h1 class="auth-title">${esc(t("rec.phone_title"))}</h1>
        <p class="auth-sub">${esc(t("rec.phone_sub"))}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <div class="banner warn" style="margin-bottom:12px;font-size:12px">${esc(t("rec.phone_note"))}</div>
        ${qr ? `
          <div class="qr-box" style="margin:0 auto 10px">${qr.qr_svg}</div>
          <div class="tx-sub" style="text-align:center;margin-bottom:8px"><code>${esc(qr.url)}</code></div>
          <div class="banner" style="text-align:center;font-size:12px" id="rec-phone-wait">${esc(t("rec.phone_waiting"))}</div>
          <div class="auth-footer-links" style="margin-top:12px">
            <button class="text-link" type="button" id="rec-phone-cancel">${esc(t("onb.back"))}</button>
            <span>${esc(qr.username || state.authStatus?.username || "")}</span>
          </div>
        ` : `
          <form id="rec-phone-form" class="stack" style="gap:11px">
            ${!state.authStatus?.authenticated ? `
              <label class="auth-field">Username<input name="username" autocomplete="username" minlength="2" required></label>
              <label class="auth-field">Password (min 8 chars)<input name="password" type="password" autocomplete="new-password" minlength="8" required></label>
            ` : ""}
            <button class="ctl primary auth-submit" type="submit" id="rec-phone-btn">${esc(t("rec.phone_start"))}</button>
          </form>
          <div class="auth-footer-links">
            <button class="text-link" type="button" id="rec-back-setup">${esc(t("onb.back"))}</button>
            <span>TLS SHA-256 Pin</span>
          </div>
        `}
      </div>`;
  } else if (isSetup) {
    const isNewAdditional = Boolean(state.authStatus?.auth_configured);
    stepHtml = `
      <div class="auth-step-slide">
        <h1 class="auth-title">${isNewAdditional ? "Create new vault" : "Set up your vault"}</h1>
        <p class="auth-sub">${isNewAdditional ? "Each account gets a completely isolated SQLite vault file and encryption key." : "Create a local Argon2id account to lock your ledger on this device and across sync."}</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        ${!isNewAdditional && state.authStatus?.legacy_unlinked_data ? `<div class="banner warn" data-no-i18n>${esc(t("enc.legacy_warn"))}</div>` : ""}
        <form id="auth-onb-setup" class="stack" style="gap:13px">
          <label class="auth-field">Username<input name="username" autocomplete="username" placeholder="e.g. alice" minlength="2" required autofocus></label>
          <label class="auth-field">Password (min 8 chars)
            <input name="password" id="onb-pw" type="password" autocomplete="new-password" minlength="8" required>
            <div class="pw-meter" id="onb-pw-meter" data-score="0"><i></i><i></i><i></i><i></i></div>
          </label>
          <label class="auth-field">Confirm password
            <input name="confirm" type="password" autocomplete="new-password" minlength="8" required>
          </label>
          <details class="auth-adv">
            <summary>${esc(t("analytics.current_period") === "当前周期" ? "高级：加密解锁模式" : (t("analytics.current_period") === "Gekozen periode" ? "Geavanceerd: Versleutelingsmodus" : "Advanced: Encryption unlock mode"))}</summary>
            <label class="auth-field">${esc(t("enc.mig_mode"))}
              <select name="kek_mode" id="onb-kek-mode" style="height:40px;border:1px solid var(--line);border-radius:var(--radius);padding:0 10px;background:var(--surface);color:var(--ink)">
                <option value="password">${esc(t("enc.mig_mode_pw"))}</option>
                <option value="managed">${esc(t("enc.mig_mode_mg"))}</option>
              </select>
            </label>
          </details>
          <button class="ctl primary auth-submit" type="submit">Create account &amp; continue</button>
        </form>
        <div class="auth-footer-links" style="flex-wrap:wrap;gap:8px 12px">
          ${isNewAdditional ? `<button class="text-link" type="button" id="setup-back-login-btn">← Back to sign in</button>` : `<button class="text-link" type="button" id="have-server-btn">Already have a server? →</button><button class="text-link" type="button" id="goto-rec-fosbak" data-no-i18n>${esc(t("rec.fosbak_link"))}</button><button class="text-link" type="button" id="goto-rec-phone" data-no-i18n>${esc(t("rec.phone_link"))}</button>`}
          <span>Argon2id · AES-256-GCM</span>
        </div>
      </div>`;
  } else {
    stepHtml = `
      <div class="auth-step-slide">
        <h1 class="auth-title">Welcome back</h1>
        <p class="auth-sub">Sign in to unlock your isolated encrypted vault.</p>
        ${errMsg ? `<div class="banner warn">${esc(errMsg)}</div>` : ""}
        <form id="login-form" class="stack" style="gap:14px">
          <label class="auth-field">Username<input name="username" autocomplete="username" required autofocus></label>
          <label class="auth-field">Password<input name="password" type="password" autocomplete="current-password" required></label>
          <button class="ctl primary auth-submit" type="submit">Sign in</button>
        </form>
        <div class="auth-footer-links">
          <button class="text-link" type="button" id="goto-reset-recovery-btn" data-no-i18n>${esc(t("enc.forgot_pw"))}</button>
          <button class="text-link" type="button" id="goto-register-btn">Create new account →</button>
          <button class="text-link" type="button" id="have-server-btn">Another server</button>
        </div>
      </div>`;
  }

  const paneHtml = `<div class="auth-step-viewport">${stepHtml}</div>`;

  const root = document.getElementById("auth-root");
  const existingViewport = root.querySelector(".auth-step-viewport");
  if (existingViewport) {
    updateAuthShowcaseLang(root);
    existingViewport.innerHTML = stepHtml;
    translateUiText(existingViewport);
    bindAuthPaneEvents(existingViewport, mode, extra);
    return;
  }

  mountAuthShell(paneHtml, mountedRoot => {
    bindAuthPaneEvents(mountedRoot, mode, extra);
  });
}

function bindAuthPaneEvents(scope, mode, extra) {
  {

    const gotoRecFosbak = document.getElementById("goto-rec-fosbak");
    if (gotoRecFosbak) gotoRecFosbak.onclick = () => renderAuthExperience("restore-fosbak", "");
    const gotoRecPhone = document.getElementById("goto-rec-phone");
    if (gotoRecPhone) gotoRecPhone.onclick = () => renderAuthExperience("restore-phone", "");
    const recBack = document.getElementById("rec-back-setup");
    if (recBack) recBack.onclick = () => { if (window._finoraRecPoll) { clearInterval(window._finoraRecPoll); window._finoraRecPoll = null; } renderAuthExperience("setup", ""); };
    const recPhoneCancel = document.getElementById("rec-phone-cancel");
    if (recPhoneCancel) recPhoneCancel.onclick = () => { if (window._finoraRecPoll) { clearInterval(window._finoraRecPoll); window._finoraRecPoll = null; } renderAuthExperience("restore-phone", ""); };

    const recBakFile = document.getElementById("rec-fosbak-file");
    if (recBakFile) recBakFile.onchange = async e => {
      const f = e.target.files?.[0];
      if (!f) return;
      try {
        const text = await f.text();
        const env = JSON.parse(text);
        window._finoraPendingBakEnv = env;
        const secretKeep = document.querySelector("#rec-fosbak-form [name=secret]")?.value || "";
        const userKeep = document.querySelector("#rec-fosbak-form [name=username]")?.value || "";
        renderAuthExperience("restore-fosbak", "", { bakName: f.name });
        const sEl = document.querySelector("#rec-fosbak-form [name=secret]"); if (sEl) sEl.value = secretKeep;
        const uEl = document.querySelector("#rec-fosbak-form [name=username]"); if (uEl) uEl.value = userKeep;
      } catch (er) {
        renderAuthExperience("restore-fosbak", er.message || "Invalid .fosbak file");
      }
    };
    const recBakForm = document.getElementById("rec-fosbak-form");
    if (recBakForm) recBakForm.onsubmit = async e => {
      e.preventDefault();
      const env = window._finoraPendingBakEnv;
      if (!env) return renderAuthExperience("restore-fosbak", "Please select a .fosbak file first", { bakName: extra.bakName });
      const btn = document.getElementById("rec-fosbak-btn");
      if (btn) { btn.disabled = true; btn.textContent = "Restoring…"; }
      try {
        if (!state.authStatus?.authenticated) {
          const setupRes = await api("/api/auth/setup", {
            method: "POST",
            body: JSON.stringify({
              username: e.target.username.value.trim(),
              password: e.target.password.value,
              kek_mode: "password",
              device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
            }),
          });
          setSessionToken(setupRes.session_token);
          state.authStatus = { ...state.authStatus, auth_configured: true, authenticated: true, username: setupRes.username, vault_locked: false, kek_mode: "password" };
        }
        const secret = e.target.secret.value.trim();
        const isV2 = Number(env.version || 1) >= 2 || env.mode === "public_key";
        const creds = isV2 ? { private_key: secret } : { passphrase: secret };
        const v = await api("/api/backups/verify", { method: "POST", body: JSON.stringify({ envelope: env, ...creds }) });
        await api("/api/backups/restore", { method: "POST", body: JSON.stringify({ envelope: env, ...creds, confirm: "RESTORE" }) });
        window._finoraPendingBakEnv = null;
        showWorkspaceShell();
        toast(t("rec.fosbak_ok", { n: v.transaction_count || 0 }));
        await loadAll();
      } catch (er) {
        renderAuthExperience("restore-fosbak", er.message || "Restore failed", { bakName: extra.bakName });
      }
    };

    const recPhoneForm = document.getElementById("rec-phone-form");
    if (recPhoneForm) recPhoneForm.onsubmit = async e => {
      e.preventDefault();
      const btn = document.getElementById("rec-phone-btn");
      if (btn) { btn.disabled = true; btn.textContent = "Starting…"; }
      try {
        if (!state.authStatus?.authenticated) {
          const setupRes = await api("/api/auth/setup", {
            method: "POST",
            body: JSON.stringify({
              username: e.target.username.value.trim(),
              password: e.target.password.value,
              kek_mode: "password",
              device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
            }),
          });
          setSessionToken(setupRes.session_token);
          state.authStatus = { ...state.authStatus, auth_configured: true, authenticated: true, username: setupRes.username, vault_locked: false, kek_mode: "password" };
        }
        await api("/api/network/settings", { method: "PUT", body: JSON.stringify({ lan_enabled: true, port: 17421, tls_enabled: true }) });
        const qr = await api("/api/sync/pairing-qr?restore=1");
        renderAuthExperience("restore-phone", "", { qr });
        if (window._finoraRecPoll) clearInterval(window._finoraRecPoll);
        window._finoraRecPoll = setInterval(async () => {
          try {
            const st = await api("/api/sync/status");
            const txCnt = Number(st?.transaction_count || 0);
            if (txCnt > 0) {
              clearInterval(window._finoraRecPoll);
              window._finoraRecPoll = null;
              showWorkspaceShell();
              toast(t("rec.phone_ok", { n: txCnt }));
              await loadAll();
            }
          } catch {}
        }, 2500);
      } catch (er) {
        renderAuthExperience("restore-phone", er.message || "Failed starting phone restore");
      }
    };

    const pwInp = document.getElementById("onb-pw");
    const pwMeter = document.getElementById("onb-pw-meter");
    if (pwInp && pwMeter) {
      pwInp.oninput = () => { pwMeter.dataset.score = String(passwordScore(pwInp.value)); };
    }
    const gotoReg = document.getElementById("goto-register-btn");
    if (gotoReg) gotoReg.onclick = () => renderAuthExperience("setup", "");
    const gotoReset = document.getElementById("goto-reset-recovery-btn");
    if (gotoReset) gotoReset.onclick = () => renderAuthExperience("reset-recovery", "");
    const backLogin = document.getElementById("setup-back-login-btn");
    if (backLogin) backLogin.onclick = () => renderAuthExperience("login", "");

    const rkBack = document.getElementById("rk-reset-back");
    if (rkBack) rkBack.onclick = () => renderAuthExperience("login", "");
    const resetForm = document.getElementById("reset-recovery-form");
    if (resetForm) resetForm.onsubmit = async e => {
      e.preventDefault();
      if (e.target.new_password.value !== e.target.confirm.value) {
        renderAuthExperience("reset-recovery", "Passwords do not match");
        return;
      }
      try {
        const res = await api("/api/auth/reset-with-recovery", {
          method: "POST",
          body: JSON.stringify({
            username: e.target.username.value.trim(),
            recovery_key: e.target.recovery_key.value.trim(),
            new_password: e.target.new_password.value,
            device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
          }),
        });
        setSessionToken(res.session_token);
        state.authStatus = { ...state.authStatus, auth_configured: true, authenticated: true, username: res.username, vault_locked: false };
        showWorkspaceShell();
        toast("Password reset — vault unlocked");
        await loadAll();
      } catch (err) {
        renderAuthExperience("reset-recovery", err.message);
      }
    };

    const rkAck = document.getElementById("rk-setup-ack");
    const rkCont = document.getElementById("rk-setup-continue");
    if (rkAck && rkCont) rkAck.onchange = () => { rkCont.disabled = !rkAck.checked; };
    const rkCopy = document.getElementById("rk-setup-copy");
    if (rkCopy && extra.recoveryKey) rkCopy.onclick = async () => {
      const ok = await copyTextSafe(extra.recoveryKey);
      rkCopy.textContent = ok ? "Copied ✓" : "Select & copy";
    };
    const rkDl = document.getElementById("rk-setup-dl");
    if (rkDl && extra.recoveryKey) rkDl.onclick = () => {
      downloadRecoveryKeyTxt(extra.recoveryKey, state.authStatus?.username, extra.recoveryFp);
      rkDl.textContent = "Downloaded ✓";
    };
    if (rkCont) rkCont.onclick = () => {
      renderAuthExperience("onboarding", "", { ob: { step: 1, prefsSaved: false, currency: "EUR", day: 1, theme: localStorage.getItem("finora_theme") || "system", mfaDone: false, source: "" } });
    };

    const unlockForm = document.getElementById("vault-unlock-form");
    if (unlockForm) unlockForm.onsubmit = async e => {
      e.preventDefault();
      try {
        await api("/api/vault/unlock", {
          method: "POST",
          body: JSON.stringify({
            password: e.target.password?.value || null,
          }),
        });
        showWorkspaceShell();
        toast("Vault unlocked");
        await loadAll();
      } catch (err) {
        renderAuthExperience("unlock", err.message, { kekMode: extra.kekMode || state.authStatus?.kek_mode });
      }
    };
    const unlockOut = document.getElementById("unlock-logout-btn");
    if (unlockOut) unlockOut.onclick = async () => {
      await api("/api/auth/logout", { method: "POST" }).catch(() => {});
      setSessionToken("");
      renderAuthExperience("login", "");
    };

    const onbForm = document.getElementById("auth-onb-setup");
    if (onbForm) onbForm.onsubmit = async e => {
      e.preventDefault();
      if (e.target.password.value !== e.target.confirm.value) {
        renderAuthExperience("setup", "Passwords do not match");
        return;
      }
      const modeVal = e.target.kek_mode?.value || "password";
      const endpoint = state.authStatus?.auth_configured ? "/api/auth/register" : "/api/auth/setup";
      try {
        const res = await api(endpoint, {
          method: "POST",
          body: JSON.stringify({
            username: e.target.username.value.trim(),
            password: e.target.password.value,
            kek_mode: modeVal,
            device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
          }),
        });
        setSessionToken(res.session_token);
        state.authStatus = { ...state.authStatus, auth_configured: true, authenticated: true, username: res.username, vault_locked: false, kek_mode: modeVal, db_encrypted: Boolean(res.db_encrypted) };
        if (res.recovery_key) {
          renderAuthExperience("save-recovery", "", { recoveryKey: res.recovery_key, recoveryFp: res.recovery_fingerprint });
        } else {
          renderAuthExperience("onboarding", "", { ob: { step: 1, prefsSaved: false, currency: "EUR", day: 1, theme: localStorage.getItem("finora_theme") || "system", mfaDone: false, source: "" } });
        }
      } catch (err) {
        renderAuthExperience("setup", err.message);
      }
    };

    const playOnbSuccess = (msg, nextFn) => {
      const vp = document.querySelector("#auth-root .auth-step-viewport");
      const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (!vp || reduced) { nextFn(); return; }
      vp.innerHTML = `
        <div class="onb-celebrate-wrap">
          <div class="onb-check-stage">
            <span class="onb-check-ripple"></span>
            <span class="onb-spark"></span><span class="onb-spark"></span><span class="onb-spark"></span>
            <span class="onb-spark"></span><span class="onb-spark"></span><span class="onb-spark"></span>
            <svg class="onb-check-svg" viewBox="0 0 64 64" aria-hidden="true">
              <circle class="onb-check-bg" cx="32" cy="32" r="26"/>
              <circle class="onb-check-ring" cx="32" cy="32" r="26"/>
              <path class="onb-check-mark" d="M21 33.2l7.4 7.4L44 24.4"/>
            </svg>
          </div>
          <div class="onb-celebrate-msg">${esc(msg)}</div>
        </div>`;
      setTimeout(nextFn, 880);
    };
    const defaultObState = {
      step: 1,
      ebSub: 1,
      mfaDone: Boolean(state.authStatus?.mfa_enabled),
      prefsSaved: false,
      currency: "EUR",
      day: 1,
      theme: localStorage.getItem("finora_theme") || "system",
      ebAppId: "",
      ebPemText: "",
      ebPemName: "",
      ebConfigured: Boolean(state.integrations?.enable_banking?.configured),
      ebSessions: Array.isArray(state.integrations?.enable_banking?.sessions) ? state.integrations.enable_banking.sessions : [],
      etConfigured: Boolean(state.integrations?.etoro?.configured),
      etPosCount: 0,
      mcpEnabled: Boolean(state.mcpStatus?.enabled),
      mcpToken: "",
    };
    const ob = { ...defaultObState, ...(extra.ob || {}) };
    const goOb = nextOb => renderAuthExperience("onboarding", "", { ob: nextOb });
    const goPrev = () => {
      if (ob.step === 3 && ob.ebSub > 1) return goOb({ ...ob, ebSub: ob.ebSub - 1 });
      if (ob.step === 4) return goOb({ ...ob, step: 3, ebSub: ob.ebConfigured ? 4 : 1 });
      return goOb({ ...ob, step: Math.max(1, Number(ob.step || 1) - 1) });
    };
    const openOnbExternal = async url => {
      const inv = window.__TAURI__?.core?.invoke;
      if (inv) { try { await inv("open_external_url", { url }); return; } catch {} }
      window.open(url, "_blank", "noopener,noreferrer");
    };
    const refreshOnbEb = async baseOb => {
      try {
        const ov = await api("/api/integrations/status");
        state.integrations = ov;
        return {
          ...baseOb,
          ebConfigured: Boolean(ov?.enable_banking?.configured),
          ebSessions: Array.isArray(ov?.enable_banking?.sessions) ? ov.enable_banking.sessions : [],
          etConfigured: Boolean(ov?.etoro?.configured),
        };
      } catch {
        return baseOb;
      }
    };

    const onbPrev = document.getElementById("onb-prev-step");
    if (onbPrev) onbPrev.onclick = goPrev;
    const onbSkipStep = document.getElementById("onb-skip-step");
    if (onbSkipStep) onbSkipStep.onclick = () => goOb({ ...ob, step: Math.min(6, Number(ob.step || 1) + 1), ebSub: 1 });
    const onbStep4Skip = document.getElementById("onb-step4-skip");
    if (onbStep4Skip) onbStep4Skip.onclick = () => goOb({ ...ob, step: 5 });
    const onbStep5Skip = document.getElementById("onb-step5-skip");
    if (onbStep5Skip) onbStep5Skip.onclick = () => goOb({ ...ob, step: 6 });
    const onbSkipBank = document.getElementById("onb-skip-bank");
    if (onbSkipBank) onbSkipBank.onclick = () => goOb({ ...ob, step: 4 });
    const onbEbNext = document.getElementById("onb-eb-next");
    if (onbEbNext) onbEbNext.onclick = async () => {
      if (ob.ebSub < 4) {
        const nextSub = ob.ebSub + 1;
        const cur = nextSub === 4 ? await refreshOnbEb(ob) : ob;
        goOb({ ...cur, step: 3, ebSub: nextSub });
      } else {
        goOb({ ...ob, step: 4 });
      }
    };

    scope.querySelectorAll("[data-onb-copy]").forEach(btn => {
      btn.onclick = async () => {
        const ok = await copyTextSafe(btn.dataset.onbCopy || "");
        btn.textContent = ok ? t("onb.copied") : t("onb.copy");
        if (ok) setTimeout(() => { if (document.contains(btn)) btn.textContent = t("onb.copy"); }, 1500);
      };
    });

    const onbMfaBtn = document.getElementById("onb-setup-mfa-btn");
    if (onbMfaBtn) onbMfaBtn.onclick = async () => {
      try {
        const enroll = await api("/api/auth/mfa/enroll", { method: "POST" });
        renderAuthExperience("setup-mfa", "", { enroll, fromOnboarding: true, ob });
      } catch (err) {
        renderAuthExperience("onboarding", err.message, { ob });
      }
    };

    const onbS2 = document.getElementById("onb-step2-form");
    if (onbS2) onbS2.onsubmit = async e => {
      e.preventDefault();
      const currency = e.target.base_currency.value || "EUR";
      const day = Math.min(28, Math.max(1, Number(e.target.month_start_day.value) || 1));
      const themeVal = e.target.theme.value || "system";
      try {
        await api("/api/settings", { method: "PUT", body: JSON.stringify({ base_currency: currency, month_start_day: day }) });
        applyTheme(themeVal);
        const nextOb = { ...ob, step: 3, ebSub: 1, prefsSaved: true, currency, day, theme: themeVal };
        playOnbSuccess(t("onb.s2_ok_anim"), () => goOb(nextOb));
      } catch (err) {
        renderAuthExperience("onboarding", err.message, { ob: { ...ob, step: 2, currency, day, theme: themeVal } });
      }
    };

    const onbOpenCp = document.getElementById("onb-eb-open-cp");
    if (onbOpenCp) onbOpenCp.onclick = () => openOnbExternal("https://enablebanking.com/sign-in/");

    const onbGuideImg = document.getElementById("onb-guide-img");
    const openGuideLightbox = () => {
      document.getElementById("onb-lightbox")?.remove();
      const overlay = document.createElement("div");
      overlay.id = "onb-lightbox";
      overlay.className = "onb-lightbox";
      overlay.setAttribute("role", "dialog");
      overlay.setAttribute("aria-modal", "true");
      overlay.innerHTML = `<button type="button" class="onb-lightbox-close" aria-label="Close">×</button><img src="/enable-banking-guide.png" alt="Enable Banking setup guide">`;
      const close = () => {
        document.removeEventListener("keydown", onEsc);
        overlay.remove();
      };
      const onEsc = ev => { if (ev.key === "Escape") close(); };
      overlay.onclick = ev => { if (ev.target === overlay || ev.target.closest(".onb-lightbox-close")) close(); };
      document.addEventListener("keydown", onEsc);
      document.body.appendChild(overlay);
    };
    if (onbGuideImg) {
      onbGuideImg.onclick = openGuideLightbox;
      onbGuideImg.onkeydown = ev => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); openGuideLightbox(); } };
    }

    const onbPemFile = document.getElementById("onb-pem-file");
    if (onbPemFile) onbPemFile.onchange = async e => {
      const file = e.target.files?.[0];
      if (!file) return;
      try {
        const text = await file.text();
        const appIdVal = document.querySelector("#onb-eb-cfg-form input[name=app_id]")?.value || ob.ebAppId;
        const guessUuid = (!appIdVal && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\.pem$/i.test(file.name))
          ? file.name.replace(/\.pem$/i, "")
          : appIdVal;
        goOb({ ...ob, step: 3, ebSub: 3, ebAppId: guessUuid, ebPemText: text, ebPemName: file.name });
      } catch (err) {
        renderAuthExperience("onboarding", err.message || "Could not read .pem file", { ob });
      }
    };

    const onbEbCfg = document.getElementById("onb-eb-cfg-form");
    if (onbEbCfg) onbEbCfg.onsubmit = async e => {
      e.preventDefault();
      const appId = e.target.app_id.value.trim();
      const pem = (e.target.pem_manual?.value || ob.ebPemText || "").trim();
      const btn = document.getElementById("onb-eb-cfg-submit");
      if (btn) { btn.disabled = true; btn.textContent = "Verifying…"; }
      try {
        await api("/api/credentials/enablebanking", {
          method: "PUT",
          body: JSON.stringify({ application_id: appId || null, private_key_pem: pem || null, verify: true }),
        });
        const refreshed = await refreshOnbEb({ ...ob, ebAppId: appId, ebPemText: pem, ebConfigured: true });
        playOnbSuccess(t("onb.s3_3_ok_anim"), () => goOb({ ...refreshed, step: 3, ebSub: 4 }));
      } catch (err) {
        renderAuthExperience("onboarding", err.message || "Verification failed", { ob: { ...ob, ebAppId: appId, ebPemText: pem } });
      }
    };

    const onbLinkBankBtn = document.getElementById("onb-link-bank-btn");
    if (onbLinkBankBtn) onbLinkBankBtn.onclick = () => {
      const wiz = { step: 1, country: localStorage.getItem("finora_eb_last_country") || "NL", psuType: "personal", banks: [], search: "", selectedBank: null, redirectUrl: getEbRedirectUrl(), validDays: 89, err: "", loading: false, authUrl: "" };
      let unlisten = null;
      const cleanup = () => { if (typeof unlisten === "function") { try { unlisten(); } catch {} unlisten = null; } };
      const countries = [
        ["NL", countryName("NL")], ["BE", countryName("BE")], ["DE", countryName("DE")], ["FR", countryName("FR")],
        ["ES", countryName("ES")], ["IT", countryName("IT")], ["AT", countryName("AT")], ["IE", countryName("IE")],
        ["PT", countryName("PT")], ["PL", countryName("PL")], ["LU", countryName("LU")], ["SE", countryName("SE")],
        ["NO", countryName("NO")], ["DK", countryName("DK")], ["FI", countryName("FI")], ["GB", countryName("GB")],
        ["CZ", countryName("CZ")], ["SK", countryName("SK")], ["HU", countryName("HU")], ["RO", countryName("RO")],
      ];
      const renderModal = () => {
        let html = "";
        if (wiz.step === 1) {
          html = `<div class="stack u-gap-10" data-no-i18n>
            ${wiz.err ? `<div class="banner warn" style="margin:0">${esc(wiz.err)}</div>` : ""}
            <label class="field">${esc(t("ebw.country"))}<select id="obw-country">${countries.map(([c, l]) => `<option value="${c}" ${wiz.country === c ? "selected" : ""}>${esc(l)}</option>`).join("")}</select></label>
            <div class="u-row-end"><button class="ctl ghost" type="button" id="obw-cancel">${esc(t("drawer.cancel"))}</button><button class="ctl primary" type="button" id="obw-next-1" ${wiz.loading ? "disabled" : ""}>${wiz.loading ? esc(t("ebw.loading")) : esc(t("ebw.next"))}</button></div>
          </div>`;
        } else if (wiz.step === 2) {
          const q = wiz.search.trim().toLowerCase();
          const list = q ? wiz.banks.filter(b => `${b.name} ${b.country}`.toLowerCase().includes(q)) : wiz.banks;
          html = `<div class="stack u-gap-10" data-no-i18n>
            <input class="input" id="obw-search" placeholder="${esc(t("ebw.search_ph"))}" value="${esc(wiz.search)}">
            <div style="max-height:240px;overflow-y:auto;display:grid;gap:6px">${list.map(b => {
              const picked = wiz.selectedBank && wiz.selectedBank.name === b.name && wiz.selectedBank.country === b.country;
              return `<button type="button" class="event-card" data-obw-bank="${esc(b.name)}|${esc(b.country)}" style="text-align:left;padding:9px 11px;${picked ? "border-color:var(--cobalt);background:rgba(29,78,216,0.08)" : ""}"><strong>${esc(b.name)}</strong> <span class="tag">${esc(b.country)}</span></button>`;
            }).join("")}</div>
            <div class="u-row-end"><button class="ctl ghost" type="button" id="obw-back-2">${esc(t("ebw.back"))}</button><button class="ctl primary" type="button" id="obw-next-2" ${wiz.selectedBank ? "" : "disabled"}>${esc(t("ebw.go"))}</button></div>
          </div>`;
        } else {
          html = `<form id="obw-code-form" class="stack u-gap-10" data-no-i18n>
            <div class="guide-box" style="margin:0"><strong>${esc(wiz.selectedBank?.name || "")}</strong><div class="tx-sub">${esc(t("ebw.wait_hint"))}</div></div>
            <label class="field">${esc(t("ebcode.label"))}<textarea name="code" rows="2" placeholder="https://...?code=..." required></textarea></label>
            <div id="obw-status">${wiz.err ? `<div class="banner warn" style="margin:0">${esc(wiz.err)}</div>` : ""}</div>
            <div class="u-row-end" style="justify-content:space-between">
              <button class="ctl sm ghost" type="button" id="obw-open-browser">${esc(t("ebw.open_browser"))}</button>
              <div style="display:flex;gap:8px"><button class="ctl ghost" type="button" id="obw-cancel">${esc(t("drawer.cancel"))}</button><button class="ctl primary" type="submit" id="obw-submit">${esc(t("ebcode.submit"))}</button></div>
            </div>
          </form>`;
        }
        openActionDialog(t("ebw.title"), "", html, () => {
          const cancel = document.getElementById("obw-cancel"); if (cancel) cancel.onclick = () => { cleanup(); closeActionDialog(); };
          if (wiz.step === 1) {
            document.getElementById("obw-country").onchange = ev => { wiz.country = ev.target.value; };
            document.getElementById("obw-next-1").onclick = async () => {
              wiz.loading = true; wiz.err = ""; renderModal();
              try {
                localStorage.setItem("finora_eb_last_country", wiz.country);
                const list = await api(`/api/integrations/enable-banking/aspsps?country=${encodeURIComponent(wiz.country)}&psu_type=personal`);
                wiz.banks = Array.isArray(list) ? list : [];
                wiz.selectedBank = wiz.banks.length === 1 ? wiz.banks[0] : null;
                wiz.step = 2;
              } catch (er) { wiz.err = er.message; } finally { wiz.loading = false; renderModal(); }
            };
          } else if (wiz.step === 2) {
            document.getElementById("obw-search").oninput = ev => { wiz.search = ev.target.value; renderModal(); document.getElementById("obw-search")?.focus(); };
            document.querySelectorAll("[data-obw-bank]").forEach(btn => {
              btn.onclick = () => { const [n, c] = btn.dataset.obwBank.split("|"); wiz.selectedBank = wiz.banks.find(b => b.name === n && b.country === c) || null; renderModal(); };
            });
            document.getElementById("obw-back-2").onclick = () => { wiz.step = 1; renderModal(); };
            document.getElementById("obw-next-2").onclick = async () => {
              try {
                const res = await api("/api/integrations/enable-banking/authorize", { method: "POST", body: JSON.stringify({ aspsp_name: wiz.selectedBank.name, country: wiz.selectedBank.country, redirect_url: wiz.redirectUrl, psu_type: "personal", valid_days: 89 }) });
                if (res.url) {
                  wiz.authUrl = res.url; wiz.step = 3; renderModal();
                  const inv = window.__TAURI__?.core?.invoke;
                  if (inv) await inv("open_bank_auth_window", { url: res.url }).catch(() => openOnbExternal(res.url));
                  else openOnbExternal(res.url);
                }
              } catch (er) { wiz.err = er.message; wiz.step = 1; renderModal(); }
            };
          } else {
            const doExchange = async codeRaw => {
              const st = document.getElementById("obw-status");
              const sub = document.getElementById("obw-submit");
              if (sub) { sub.disabled = true; sub.textContent = t("ebcode.verifying"); }
              try {
                await api("/api/integrations/enable-banking/exchange", { method: "POST", body: JSON.stringify({ code: codeRaw }) });
                cleanup(); closeActionDialog();
                const refreshed = await refreshOnbEb(ob);
                playOnbSuccess(t("onb.s3_4_ok_anim"), () => goOb({ ...refreshed, step: 3, ebSub: 4 }));
              } catch (er) {
                if (st) st.innerHTML = `<div class="banner warn" style="margin:0">${esc(er.message)}</div>`;
                if (sub) { sub.disabled = false; sub.textContent = t("ebcode.submit"); }
              }
            };
            document.getElementById("obw-open-browser").onclick = () => { if (wiz.authUrl) openOnbExternal(wiz.authUrl); };
            cleanup();
            if (window.__TAURI__?.event?.listen) {
              window.__TAURI__.event.listen("bank-auth-result", ev => {
                const p = ev?.payload || {};
                if (p.code) doExchange(p.code);
                else if (p.error) document.getElementById("obw-status").innerHTML = `<div class="banner warn" style="margin:0">${esc(p.error)}</div>`;
              }).then(fn => { unlisten = fn; }).catch(() => {});
            }
            document.getElementById("obw-code-form").onsubmit = ev => { ev.preventDefault(); doExchange(ev.target.code.value.trim()); };
          }
        });
      };
      renderModal();
    };

    const onbEtoroBtn = document.getElementById("onb-etoro-btn");
    if (onbEtoroBtn) onbEtoroBtn.onclick = () => {
      openActionDialog("eToro Portfolio", "Read-only holdings sync (auto-syncs after connecting)", `
        <form id="onb-et-form" class="stack u-gap-10">
          <label class="field">Environment<select name="env"><option value="real">Real</option><option value="demo">Demo</option></select></label>
          <label class="field">Public API key<input name="pub" type="password" required></label>
          <label class="field">User key<input name="sec" type="password" required></label>
          <div id="onb-et-err" class="tx-sub" style="color:var(--bad)" role="alert"></div>
          <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button><button class="ctl primary" type="submit" id="onb-et-sub">Verify &amp; sync</button></div>
        </form>`, () => {
        document.getElementById("ad-cancel").onclick = closeActionDialog;
        document.getElementById("onb-et-form").onsubmit = async ev => {
          ev.preventDefault();
          const btn = document.getElementById("onb-et-sub");
          const errEl = document.getElementById("onb-et-err");
          errEl.textContent = ""; btn.disabled = true; btn.textContent = "Verifying…";
          try {
            await api("/api/credentials/etoro", { method: "PUT", body: JSON.stringify({ environment: ev.target.env.value, public_key: ev.target.pub.value.trim(), secret_key: ev.target.sec.value.trim(), verify: true }) });
            btn.textContent = t("etoro.syncing");
            let count = 0;
            try { const sr = await api("/api/integrations/etoro/sync", { method: "POST" }); count = Number(sr?.position_count ?? 0); } catch {}
            closeActionDialog();
            playOnbSuccess(t("onb.s4_ok_anim"), () => goOb({ ...ob, step: 4, etConfigured: true, etPosCount: count }));
          } catch (er) {
            errEl.textContent = er.message || "Verification failed";
            btn.disabled = false; btn.textContent = "Verify & sync";
          }
        };
      });
    };

    const onbMcpBtn = document.getElementById("onb-mcp-enable-btn");
    if (onbMcpBtn) onbMcpBtn.onclick = async () => {
      onbMcpBtn.disabled = true;
      try {
        const res = await api("/api/mcp/settings", { method: "PUT", body: JSON.stringify({ enabled: true, port: Number(state.mcpStatus?.port || 17422) }) });
        state.mcpStatus = res;
        const tok = res?.new_token || "";
        playOnbSuccess(t("onb.s5_ok_anim"), () => goOb({ ...ob, step: 5, mcpEnabled: true, mcpToken: tok }));
      } catch (er) {
        renderAuthExperience("onboarding", er.message, { ob });
      }
    };

    const onbEnter = document.getElementById("onb-enter-app");
    if (onbEnter) onbEnter.onclick = async () => {
      state.page = "dashboard";
      showWorkspaceShell();
      await loadAll();
    };

    const smSkip = document.getElementById("setup-mfa-skip");
    if (smSkip) smSkip.onclick = async () => {
      if (extra.fromOnboarding) {
        goOb({ ...ob, step: 2, mfaDone: false });
      } else {
        showWorkspaceShell(); await loadAll();
      }
    };

    const smConfirm = document.getElementById("setup-mfa-confirm");
    if (smConfirm) smConfirm.onsubmit = async e => {
      e.preventDefault();
      try {
        const res = await api("/api/auth/mfa/confirm", {
          method: "POST",
          body: JSON.stringify({ code: e.target.code.value.trim() }),
        });
        renderAuthExperience("setup-mfa", "", { recovery: res.recovery_codes, fromOnboarding: extra.fromOnboarding, ob: extra.ob });
      } catch (err) {
        renderAuthExperience("setup-mfa", err.message, { enroll: extra.enroll, fromOnboarding: extra.fromOnboarding, ob: extra.ob });
      }
    };

    const setupRcCopy = document.getElementById("setup-rc-copy");
    if (setupRcCopy && extra.recovery) setupRcCopy.onclick = async () => {
      const ok = await copyTextSafe(extra.recovery.join("\n"));
      setupRcCopy.textContent = ok ? "Copied ✓" : "Select & copy";
    };
    const setupRcDl = document.getElementById("setup-rc-dl");
    if (setupRcDl && extra.recovery) setupRcDl.onclick = () => {
      downloadRecoveryCodesTxt(extra.recovery);
      setupRcDl.textContent = "Downloaded ✓";
    };
    const smDone = document.getElementById("setup-mfa-done");
    if (smDone) smDone.onclick = async () => {
      if (extra.fromOnboarding) {
        playOnbSuccess(t("onb.s1_ok_anim"), () => goOb({ ...ob, step: 2, mfaDone: true }));
      } else {
        showWorkspaceShell(); await loadAll();
      }
    };

    const mfaBack = document.getElementById("mfa-back-btn");
    if (mfaBack) mfaBack.onclick = () => { state.mfaChallengeToken = ""; renderAuthExperience("login", ""); };

    const mfaForm = document.getElementById("mfa-verify-form");
    if (mfaForm) mfaForm.onsubmit = async e => {
      e.preventDefault();
      try {
        const res = await api("/api/auth/login/mfa", {
          method: "POST",
          body: JSON.stringify({
            challenge_token: state.mfaChallengeToken,
            code: e.target.code.value.trim(),
            device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
          }),
        });
        setSessionToken(res.session_token);
        state.mfaChallengeToken = "";
        showWorkspaceShell();
        toast(`Signed in as ${res.username}`);
        await loadAll();
      } catch (err) {
        renderAuthExperience("mfa", err.message);
      }
    };

    const loginForm = document.getElementById("login-form");
    if (loginForm) loginForm.onsubmit = async e => {
      e.preventDefault();
      try {
        const res = await api("/api/auth/login", {
          method: "POST",
          body: JSON.stringify({
            username: e.target.username.value.trim(),
            password: e.target.password.value,
            device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
          }),
        });
        if (res.mfa_required) {
          state.mfaChallengeToken = res.challenge_token;
          renderAuthExperience("mfa", "");
          return;
        }
        setSessionToken(res.session_token);
        showWorkspaceShell();
        toast(`Signed in as ${res.username}`);
        await loadAll();
      } catch (err) {
        renderAuthExperience("login", err.message);
      }
    };

    const runLanScan = async () => {
      state.scanningLan = true;
      renderAuthExperience("server", "");
      try {
        let servers = [];
        if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === "function") {
          servers = await window.__TAURI_INTERNALS__.invoke("discover_lan_servers");
        } else {
          servers = await api("/api/discovery/servers");
        }
        state.discoveredServers = Array.isArray(servers) ? servers : [];
        state.scanningLan = false;
        renderAuthExperience("server", state.discoveredServers.length ? "" : "No servers found automatically on Wi-Fi. Enter your URL manually below.");
      } catch (err) {
        state.scanningLan = false;
        renderAuthExperience("server", err.message || "Network scan failed");
      }
    };

    const haveServer = document.getElementById("have-server-btn");
    if (haveServer) haveServer.onclick = () => {
      state.discoveredServers = [];
      renderAuthExperience("server", "");
      // Auto-scan Wi-Fi inside Tauri apps (just like Home Assistant!)
      if (window.__TAURI_INTERNALS__) runLanScan();
    };
    const srvBack = document.getElementById("server-back-btn");
    if (srvBack) srvBack.onclick = () => {
      state.scanningLan = false;
      renderAuthExperience(state.authStatus?.auth_configured ? "login" : "setup", "");
    };
    const lanScan = document.getElementById("lan-scan-btn");
    if (lanScan) lanScan.onclick = runLanScan;
    scope.querySelectorAll("[data-pick-srv]").forEach(btn => {
      btn.onclick = () => {
        const s = state.discoveredServers[Number(btn.dataset.pickSrv)];
        const inp = document.getElementById("connect-base-input");
        if (s && inp) {
          inp.value = s.url;
          toast(`Selected ${s.url} (fp ${s.key_fingerprint || "—"})`);
        }
      };
    });

    const srvForm = document.getElementById("connect-server-form");
    if (srvForm) srvForm.onsubmit = async e => {
      e.preventDefault();
      const base = e.target.base.value.trim().replace(/\/+$/, "");
      const token = e.target.token.value.trim();
      try {
        const headers = token ? { Authorization: `Bearer ${token}` } : {};
        const res = await fetch(`${base}/api/health`, { headers });
        if (!res.ok) throw new Error(`Server responded HTTP ${res.status}`);
        const h = await res.json();
        if (h.status !== "ok") throw new Error("Endpoint is not a Finora server");
        localStorage.setItem("finance_os_api_base", base);
        if (token) localStorage.setItem("finance_os_api_token", token);
        else localStorage.removeItem("finance_os_api_token");
        showWorkspaceShell();
        toast(`Connected (${h.key_fingerprint || "ok"})`);
        await loadAll();
      } catch (err) {
        renderAuthExperience("server", err.message || "Could not reach server");
      }
    };

    const clr = document.getElementById("connect-clear-btn");
    if (clr) clr.onclick = () => {
      localStorage.removeItem("finance_os_api_base");
      localStorage.removeItem("finance_os_api_token");
      renderAuthExperience("server", "");
    };
  }
}

function renderLoginScreen(errMsg = "", mfaStep = false) {
  renderAuthExperience(mfaStep ? "mfa" : "login", errMsg);
}

function renderServerConnectScreen(errMsg = "") {
  renderAuthExperience("server", errMsg);
}

async function downloadAuthenticatedPdf(eventId) {
  try {
    const base = getApiBase();
    const token = getApiToken();
    const sess = getSessionToken();
    const headers = {};
    if (token) headers.Authorization = `Bearer ${token}`;
    if (sess) headers["X-Session-Token"] = sess;
    const res = await fetch(`${base}/api/events/${eventId}/report.pdf`, { credentials: "include", headers });
    if (!res.ok) throw new Error(`PDF download failed (${res.status})`);
    const disp = res.headers.get("content-disposition") || "";
    const match = disp.match(/filename="([^"]+)"/i);
    const filename = match ? match[1] : `trip-${eventId}-summary.pdf`;
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    a.click();
    URL.revokeObjectURL(url);
    toast(`Downloaded ${filename}`);
  } catch (err) {
    toast(err.message);
  }
}

async function loadAll() {
  if (isRemoteShellUnconfigured()) {
    renderServerConnectScreen();
    return;
  }
  try {
    localStorage.removeItem("finance_os_skip_setup");
    const authStatus = await api("/api/auth/status");
    state.authStatus = authStatus;
    if (authStatus.auth_configured && !authStatus.authenticated) {
      renderAuthExperience("login", "");
      return;
    }
    if (!authStatus.auth_configured) {
      renderAuthExperience("setup", "");
      return;
    }
    if (authStatus.screen_locked) {
      showLockScreen("Locked");
      return;
    }
    if (authStatus.vault_locked) {
      renderAuthExperience("unlock", "", { kekMode: authStatus.kek_mode });
      return;
    }
    showWorkspaceShell();

    // On initial app load, resolve the active billing cycle using the saved payday/month_start_day
    if (!state.monthInitialized) {
      const initialSettings = await api("/api/settings").catch(() => null);
      if (initialSettings) state.settings = initialSettings;
      if (state.dateMode === "cycle") {
        state.month = cycleMonthForDate(localIsoToday(), state.settings?.month_start_day || 1);
      }
      state.monthInitialized = true;
    }

    const q = new URLSearchParams();
    const txq = new URLSearchParams();
    if (state.dateMode === "custom" && (state.dateFrom || state.dateTo)) {
      if (state.dateFrom) { q.set("date_from", state.dateFrom); txq.set("date_from", state.dateFrom); }
      if (state.dateTo) { q.set("date_to", state.dateTo); txq.set("date_to", state.dateTo); }
    } else {
      q.set("month", state.month);
      txq.set("month", state.month);
    }
    if (state.account !== "all") { q.set("account_id", state.account); txq.set("account_id", state.account); }
    if (state.txSearch.trim()) txq.set("search", state.txSearch.trim());

    const anq = new URLSearchParams();
    anq.set("range", state.analyticsRange);
    anq.set("include_trips", state.analyticsIncludeTrips ? "1" : "0");
    if (state.account !== "all") anq.set("account_id", state.account);
    if (state.analyticsRange === "period") {
      if (state.dateMode === "custom" && (state.dateFrom || state.dateTo)) {
        if (state.dateFrom) anq.set("date_from", state.dateFrom);
        if (state.dateTo) anq.set("date_to", state.dateTo);
      } else {
        anq.set("month", state.month);
      }
    }

    const [
      health, security, dashboard, txData, analytics, categories, rules, transferRules,
      transfers, refunds, events, goalsData, salaryPlan, cash, fixedCosts, receivablesData, wealth, investmentsData, tax, mcpStatus, externalAssetsData, settings,
      credentials, accountsList, backupStatus, networkStatus, syncStatus, syncConflictsResp, accessLog, integrations, pendingBankAccounts,
    ] = await Promise.all([
      api("/api/health"),
      api("/api/security/status"),
      api(`/api/dashboard?${q}`),
      api(`/api/transactions?${txq}`),
      api(`/api/analytics?${anq}`).catch(() => null),
      api("/api/categories"),
      api("/api/rules"),
      api("/api/transfer-rules").catch(() => []),
      api("/api/transfers/candidates"),
      api("/api/refunds/candidates"),
      api("/api/events"),
      api("/api/goals").catch(() => ({ goals: [], summary: { total_saved: 0, total_target: 0, monthly_pace_total: 0, goal_count: 0 } })),
      api("/api/salary-plan").catch(() => null),
      api("/api/cash").catch(() => null),
      api("/api/fixed-costs").catch(() => null),
      api("/api/receivables").catch(() => ({ receivables: [], by_person: [], summary: { open_total: 0, repaid_total: 0, open_count: 0, repaid_count: 0, people_count: 0 } })),
      api("/api/wealth"),
      api(`/api/investments/trends?range=${encodeURIComponent(state.invRange || "1m")}`).catch(() => null),
      api(`/api/wealth/tax-summary?year=${state.taxYear}`),
      api("/api/mcp/status").catch(err => (err.status === 403 ? { __blocked: true } : state.mcpStatus)),
      api("/api/mcp/external-assets").catch(() => ({ count: 0, account_count: 0, accounts: [], items: [] })),
      api("/api/settings"),
      api("/api/credentials"),
      api("/api/accounts"),
      api("/api/backups/status"),
      api("/api/network/settings").catch(() => null),
      api("/api/sync/status").catch(() => ({ device_id: "", latest_cursor: "", pending_conflicts: 0, tombstone_count: 0, peers: [] })),
      api("/api/sync/conflicts").catch(() => ({ conflicts: [], count: 0 })),
      api("/api/access-log"),
      api("/api/integrations/status"),
      api("/api/integrations/enable-banking/pending-accounts").catch(() => ({ pending: [], local_accounts: [] })),
    ]);

    Object.assign(state, {
      health, security, dashboard, txData, analytics, categories, rules, transferRules: Array.isArray(transferRules) ? transferRules : [],
      transfers, refunds, events, goalsData, salaryPlan, cash, fixedCosts, receivablesData, wealth, investmentsData, tax, settings,
      externalAssetsData: externalAssetsData || { count: 0, account_count: 0, accounts: [], items: [] },
      credentials, accountsList, backupStatus, networkStatus, syncStatus,
      syncConflicts: syncConflictsResp?.conflicts || [],
      accessLog, integrations, pendingBankAccounts,
    });
    if (mcpStatus && mcpStatus.__blocked) {
      state.mcpBlockedRemote = true;
    } else if (mcpStatus) {
      state.mcpBlockedRemote = false;
      state.mcpStatus = mcpStatus;
    }
    const cbParams = new URLSearchParams(location.search);
    const cbParam = cbParams.get("cb");
    const cbErrDetail = cbParams.get("error") || "";
    if (cbParam) {
      state.page = "accounts";
      history.replaceState(null, "", location.pathname);
      const isOk = cbParam === "connected" || cbParam === "review_accounts";
      const cbMsg = cbParam === "review_accounts"
        ? t("ebcode.ok_pending", { n: (state.pendingBankAccounts?.pending || []).length || 1 })
        : cbParam === "connected"
          ? t("ebcode.ok_done")
          : cbParam === "missing_code"
            ? `${t("ebcode.err_prefix")}Missing authorization code`
            : cbParam === "not_configured"
              ? `${t("ebcode.err_prefix")}Enable Banking not configured`
              : `${t("ebcode.err_prefix")}${cbErrDetail || "Authorization not completed"}`;
      setTimeout(() => {
        openActionDialog(
          t("ebcode.title"),
          isOk ? t("ebcode.ok_done") : t("ebcode.sub"),
          `<div class="stack u-gap-12" data-no-i18n>
            <div class="banner ${isOk ? "" : "warn"}" style="margin:0;${isOk ? "border-color:var(--good);color:var(--good)" : ""}">${esc(cbMsg)}</div>
            <div class="u-row-end"><button class="ctl primary" type="button" id="ad-cancel">${esc(t("ebcode.done"))}</button></div>
          </div>`,
          () => { document.getElementById("ad-cancel").onclick = closeActionDialog; },
        );
      }, 60);
    }
    if (state.authStatus?.auth_configured && state.authStatus?.authenticated) {
      const [authSessions, vaultStatus, biometricStatus] = await Promise.all([
        api("/api/auth/sessions").catch(() => []),
        api("/api/vault/status").catch(() => null),
        api("/api/auth/biometric/status").catch(() => ({ enabled: false, supported_for_mode: true })),
        probeTouchIdStatus(),
      ]);
      state.authSessions = authSessions;
      state.vaultStatus = vaultStatus;
      state.biometricStatus = biometricStatus;
    } else {
      state.authSessions = [];
      state.vaultStatus = null;
    }

    if (state.events.length && !state.events.some(e => e.id === state.selectedEventId)) {
      state.selectedEventId = state.events[0].id;
    }
    if (state.selectedEventId) {
      state.eventDetail = await api(`/api/events/${state.selectedEventId}`).catch(() => null);
    } else {
      state.eventDetail = null;
    }
    if (state.wealth?.history?.length && (state.wealthHoverIdx < 0 || state.wealthHoverIdx >= state.wealth.history.length)) {
      state.wealthHoverIdx = state.wealth.history.length - 1;
    }
    render();
  } catch (err) {
    if (err.status === 401) {
      if (err.vaultLocked) {
        renderAuthExperience("unlock", err.message, { kekMode: err.kekMode });
        return;
      }
      if (state.authStatus?.auth_configured) {
        setSessionToken("");
        renderLoginScreen(err.message, false);
      } else {
        renderServerConnectScreen(err.message);
      }
      return;
    }
    if (isRemoteShellUnconfigured()) {
      renderServerConnectScreen(err.message);
      return;
    }
    toast(err.message);
    document.getElementById("view").innerHTML = `<div class="card"><h2>Backend unavailable</h2><p class="tx-sub">${esc(err.message)}</p>${getApiBase() ? `<button class="ctl sm" id="retry-connect-btn" type="button" style="margin-top:10px">Change server URL</button>` : ""}</div>`;
    const rc = document.getElementById("retry-connect-btn");
    if (rc) rc.onclick = () => renderServerConnectScreen();
  }
}

/* ================= Modal & Drawer Helpers ================= */
let lastFocusedBeforeDialog = null;
let lastFocusedBeforeDrawer = null;

function openActionDialog(title, sub, html, onMount) {
  lastFocusedBeforeDialog = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  document.getElementById("ad-title").textContent = title;
  document.getElementById("ad-sub").textContent = sub;
  document.getElementById("ad-body").innerHTML = html;
  const dlg = document.getElementById("action-dialog");
  translateUiText(dlg);
  dlg.showModal();
  if (onMount) onMount(dlg);
}
const closeActionDialog = () => {
  const dlg = document.getElementById("action-dialog");
  if (dlg.open) dlg.close();
  if (lastFocusedBeforeDialog && document.contains(lastFocusedBeforeDialog)) {
    lastFocusedBeforeDialog.focus();
  }
  lastFocusedBeforeDialog = null;
};

function openConfirmDialog({ title, message, confirmLabel, cancelLabel, danger = true, onConfirm }) {
  const safeConfirm = esc(confirmLabel || t("mcp.rotate_cta"));
  const safeCancel = esc(cancelLabel || t("common.cancel"));
  openActionDialog(
    title,
    "",
    `<p class="tx-sub" style="margin:0 0 18px;font-size:13.5px;line-height:1.5;color:var(--ink-2)">${esc(message)}</p>
     <div class="u-row-end">
       <button class="ctl ghost" type="button" id="confirm-dlg-cancel">${safeCancel}</button>
       <button class="ctl ${danger ? "danger-solid" : "primary"}" type="button" id="confirm-dlg-ok">${safeConfirm}</button>
     </div>`,
    dlg => {
      const cancelBtn = dlg.querySelector("#confirm-dlg-cancel");
      const okBtn = dlg.querySelector("#confirm-dlg-ok");
      if (cancelBtn) cancelBtn.onclick = () => closeActionDialog();
      if (okBtn) {
        okBtn.onclick = async () => {
          okBtn.disabled = true;
          closeActionDialog();
          await onConfirm();
        };
      }
      if (cancelBtn) cancelBtn.focus();
    }
  );
}

function closeDrawers() {
  document.getElementById("scrim").classList.remove("open");
  const drawer = document.getElementById("tx-drawer");
  drawer.classList.remove("open");
  drawer.setAttribute("aria-hidden", "true");
  if (lastFocusedBeforeDrawer && document.contains(lastFocusedBeforeDrawer)) {
    lastFocusedBeforeDrawer.focus();
  }
  lastFocusedBeforeDrawer = null;
}

function openFeatures() {
  const titleEl = document.getElementById("features-title");
  if (titleEl) titleEl.textContent = t("cap.title");
  const subEl = document.querySelector("#features-dialog .drawer-head p");
  if (subEl) subEl.textContent = t("cap.sub");
  const avail = CAPABILITIES.map(([key, target]) => `<li><span>${esc(t(key))}</span><button class="text-link" data-cap-jump="${target}" type="button">${esc(t("cap.open"))}</button></li>`).join("");
  const capEl = document.getElementById("cap-content");
  capEl.setAttribute("data-no-i18n", "");
  capEl.innerHTML = `
    <div><strong style="font-size:12px;text-transform:uppercase;color:var(--ink-2)">${esc(t("cap.implemented", { n: CAPABILITIES.length }))}</strong><ul class="cap-list">${avail}</ul></div>
    <div>
      <strong style="font-size:12px;text-transform:uppercase;color:var(--ink-2)">${esc(t("cap.sec_title"))}</strong>
      <div class="banner u-mt-8">
        <div><strong>${esc(t("cap.cipher"))}</strong> ${esc(state.security?.cipher || "AES-256-GCM")}</div>
        <div><strong>${esc(t("cap.key_fp"))}</strong> <code>${esc(state.security?.key_fingerprint || "—")}</code></div>
        <div><strong>${esc(t("cap.special_rules"))}</strong> ${esc(t("cap.special_rules_val"))}</div>
        <div><strong>${esc(t("cap.mcp_label"))}</strong> ${esc(t("cap.mcp_val"))}</div>
      </div>
      <div class="banner warn">${esc(t("cap.planned"))}</div>
    </div>`;
  document.querySelectorAll("[data-cap-jump]").forEach(b => {
    b.onclick = () => {
      document.getElementById("features-dialog").close();
      state.page = b.dataset.capJump;
      render();
    };
  });
  document.getElementById("features-dialog").showModal();
}

/* ================= Chrome ================= */
function computeTodos() {
  const s = state.dashboard?.summary || {};
  const uncat = s.uncategorized_count || 0;
  const pendingBanks = (state.pendingBankAccounts?.pending || []).length;
  const trCount = (state.transfers || []).length;
  const rfCount = (state.refunds || []).length;

  const actionItems = [];
  if (uncat > 0) {
    actionItems.push({
      title: `Categorize ${uncat} uncategorized transaction${uncat === 1 ? "" : "s"}`,
      sub: "Keep your budgets and charts accurate",
      nav: "review",
      cta: "Review",
    });
  }
  if (pendingBanks > 0) {
    actionItems.push({
      title: `Confirm ${pendingBanks} bank account${pendingBanks === 1 ? "" : "s"}`,
      sub: "Match discovered bank accounts to avoid duplicates",
      nav: "accounts",
      cta: "Confirm",
    });
  }
  const conflictCount = Number(state.syncStatus?.pending_conflicts || state.syncConflicts?.length || 0);
  if (conflictCount > 0) {
    actionItems.unshift({
      title: t("sync.conflicts_pill", { n: conflictCount }),
      sub: "Review side-by-side differences to finish syncing",
      nav: "__conflicts__",
      cta: t("sync.resolve_btn"),
    });
  }
  if (trCount > 0) {
    actionItems.push({
      title: `Review ${trCount} possible internal transfer${trCount === 1 ? "" : "s"}`,
      sub: "Exclude transfers between your own accounts",
      nav: "review",
      cta: "Review",
    });
  }
  if (rfCount > 0) {
    actionItems.push({
      title: `Review ${rfCount} possible refund match${rfCount === 1 ? "" : "es"}`,
      sub: "Link refunds back to the original purchase",
      nav: "review",
      cta: "Review",
    });
  }

  const eb = state.integrations?.enable_banking || {};
  const connDone = Boolean(
    eb.configured
    || (eb.active_sessions || 0) > 0
    || Object.keys(BROKERS).some(id => state.integrations?.[id]?.configured)
    || (s.transaction_count || 0) > 0
    || (state.accountsList?.length || 0) > 0
    || (state.dashboard?.accounts?.length || 0) > 0
  );
  const prefsDone = localStorage.getItem("finora_prefs_reviewed") === "1" || (state.settings?.month_start_day || 1) !== 1;
  const mfaDone = Boolean(state.authStatus?.mfa_enabled);
  const backupDone = Boolean(state.backupStatus?.backup_public_key);
  const setupItems = [
    { done: prefsDone, title: "Confirm currency & payday", sub: `${state.settings?.base_currency || "EUR"} · cycle day ${state.settings?.month_start_day || 1}`, nav: "general", cta: "Open" },
    { done: connDone, title: "Connect a bank or add transactions", sub: eb.configured ? "Enable Banking connected" : "Link Enable Banking, a broker, or add manually", nav: "accounts", cta: "Connect" },
    { done: mfaDone, title: "Turn on 2-step login (2FA)", sub: "Adds a 6-digit phone authenticator check", nav: "settings", cta: "Set up" },
    { done: backupDone, title: "Save a backup recovery key", sub: "Protect against losing this computer", nav: "settings", cta: "Create" },
  ];

  const openSetupCount = setupItems.filter(i => !i.done).length;
  return {
    actionItems,
    setupItems,
    doneSetupCount: setupItems.length - openSetupCount,
    openCount: actionItems.length + openSetupCount,
  };
}

function openTodoModal() {
  const { actionItems, setupItems, doneSetupCount, openCount } = computeTodos();
  openActionDialog(
    openCount ? `To-do (${openCount})` : "All caught up",
    openCount ? "Review items that need attention and finish setting up Finora" : "No uncategorized transactions or setup steps left",
    `<div class="stack" style="gap:14px">
      ${actionItems.length ? `<div>
        <div class="tx-sub" style="margin-bottom:6px"><strong>Needs attention</strong></div>
        <div class="stack" style="gap:6px">
          ${actionItems.map(it => `<button type="button" class="setup-step" data-todo-nav="${it.nav}" style="background:var(--surface)">
            <span class="setup-step-icon warn">!</span>
            <span class="setup-step-text"><strong>${esc(it.title)}</strong><small>${esc(it.sub)}</small></span>
            <span class="setup-step-cta">${esc(it.cta)} →</span>
          </button>`).join("")}
        </div>
      </div>` : ""}
      <div>
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px">
          <span class="tx-sub"><strong>Setup guide</strong></span>
          <span class="tx-sub num">${doneSetupCount} of ${setupItems.length} done</span>
        </div>
        <div class="setup-guide-bar" style="margin-bottom:10px"><i style="width:${(doneSetupCount / setupItems.length) * 100}%"></i></div>
        <div class="stack" style="gap:6px">
          ${setupItems.map((it, idx) => `<button type="button" class="setup-step ${it.done ? "done" : ""}" data-todo-nav="${it.nav}" style="background:var(--surface)">
            <span class="setup-step-icon">${it.done ? "✓" : idx + 1}</span>
            <span class="setup-step-text"><strong>${esc(it.title)}</strong><small>${esc(it.sub)}</small></span>
            <span class="setup-step-cta">${it.done ? "Done" : `${esc(it.cta)} →`}</span>
          </button>`).join("")}
        </div>
      </div>
    </div>`,
    () => {
      document.querySelectorAll("[data-todo-nav]").forEach(btn => {
        btn.onclick = () => {
          closeActionDialog();
          if (btn.dataset.todoNav === "__conflicts__") {
            openConflictModal(0);
            return;
          }
          state.page = btn.dataset.todoNav;
          render();
        };
      });
    },
  );
}

function openConflictModal(startIdx = 0) {
  const list = state.syncConflicts || [];
  if (!list.length) {
    toast("No pending sync conflicts");
    return;
  }
  const idx = Math.max(0, Math.min(list.length - 1, startIdx));
  const c = list[idx];
  const loc = c.local_snapshot || {};
  const rem = c.remote_snapshot || {};
  const diffs = new Set(c.diff_fields || []);
  const kindKey = `sync.kind_${c.conflict_kind}`;
  const kindLbl = t(kindKey) === kindKey ? c.conflict_kind : t(kindKey);
  const peerName = c.peer_device_name || c.peer_device_id || "Remote device";

  const fmtTs = iso => {
    if (!iso) return "";
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? String(iso).slice(0, 16) : d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  };
  const catLabel = id => state.categories.find(x => x.id === id)?.name || id || "Uncategorized";

  const isDel = c.conflict_kind === "delete_vs_edit";
  const isBank = c.conflict_kind === "bank_duplicate";
  const locDeleted = Boolean(loc.deleted_at);
  const remDeleted = Boolean(rem.deleted_at);

  const renderCard = (snap, label, ts, sideClass, deleted, btnId, btnLabel, btnCls) => `
    <div class="sync-side-card ${sideClass}">
      <div class="sync-side-head">
        <span>${esc(label)}</span>
        <span class="tx-sub num">${esc(fmtTs(ts))}</span>
      </div>
      ${deleted ? `
        <div style="color:var(--danger);font-weight:700;font-size:15px;padding:6px 0">Deleted</div>
        <p class="tx-sub" style="margin:0">Removed on ${esc(label)}. Choosing this side keeps it deleted on both devices.</p>
      ` : `
        <div class="sync-field-row ${diffs.has("merchant_name") ? "diff" : ""}"><span class="k">Merchant</span><span class="v">${esc(snap.merchant_name || "Unknown")}</span></div>
        <div class="sync-field-row ${diffs.has("booked_at") ? "diff" : ""}"><span class="k">Date</span><span class="v num">${esc(snap.booked_at || "")}</span></div>
        <div class="sync-field-row ${diffs.has("amount") ? "diff" : ""}"><span class="k">Amount</span><span class="v num">${fmt(snap.amount || 0, true, snap.currency || "EUR")}</span></div>
        <div class="sync-field-row"><span class="k">Category</span><span class="v">${esc(catLabel(snap.category_id))}</span></div>
        ${snap.note ? `<div class="sync-field-row"><span class="k">Note</span><span class="v" style="font-weight:500">${esc(snap.note)}</span></div>` : ""}
        ${c.conflict_kind === "splits" ? `<div class="sync-field-row diff"><span class="k">Splits</span><span class="v num">${(snap.splits || []).length} lines</span></div>` : ""}
      `}
      <button type="button" class="ctl ${btnCls}" id="${btnId}" style="width:100%;justify-content:center;margin-top:auto">${esc(btnLabel)}</button>
    </div>
  `;

  const locBtnLabel = isDel ? (locDeleted ? t("sync.confirm_delete") : t("sync.restore_keep")) : t("sync.keep_local");
  const remBtnLabel = isBank ? t("sync.merge_bank") : (isDel ? (remDeleted ? t("sync.confirm_delete") : t("sync.restore_keep")) : t("sync.use_remote"));
  const locBtnCls = isDel && locDeleted ? "danger" : "";
  const remBtnCls = isDel && remDeleted ? "danger" : "primary";

  openActionDialog(
    `Resolve sync conflict (${idx + 1}/${list.length})`,
    `${kindLbl} · ${peerName}`,
    `
      <div class="sync-info-banner" data-no-i18n>${esc(t("sync.banner_auto"))}</div>
      <div class="sync-compare-grid">
        ${renderCard(loc, t("sync.this_mac"), loc.updated_at, locDeleted ? "deleted" : "", locDeleted, "sc-btn-local", locBtnLabel, locBtnCls)}
        ${renderCard(rem, peerName, rem.updated_at, `remote ${remDeleted ? "deleted" : "phone-bar"}`, remDeleted, "sc-btn-remote", remBtnLabel, remBtnCls)}
      </div>
      ${isBank ? `<div class="sync-merge-preview">✓ Choosing <strong>${esc(t("sync.merge_bank"))}</strong> keeps the bank record and preserves your category &amp; note without double-counting.</div>` : ""}
      <div class="sync-sheet-foot">
        <div class="u-row-wrap">
          <button type="button" class="ctl ghost" id="sc-btn-cancel">${esc(t("drawer.cancel"))}</button>
          ${!isDel ? `<button type="button" class="ctl ghost" id="sc-btn-both" style="color:var(--accent-text)">${esc(t("sync.keep_both"))}</button>` : ""}
        </div>
        ${list.length > 1 ? `<button type="button" class="ctl sm" id="sc-btn-skip">${esc(t("sync.skip"))}</button>` : ""}
      </div>
    `,
    () => {
      const resolve = async resolution => {
        try {
          await api(`/api/sync/conflicts/${c.id}/resolve`, {
            method: "POST",
            body: JSON.stringify({ resolution }),
          });
          toast(t("sync.resolved_toast"));
          closeActionDialog();
          await loadAll();
          if ((state.syncConflicts || []).length > 0) {
            openConflictModal(0);
          }
        } catch (err) { toast(err.message); }
      };
      document.getElementById("sc-btn-local").onclick = () => resolve("keep_local");
      document.getElementById("sc-btn-remote").onclick = () => resolve("use_remote");
      const btnBoth = document.getElementById("sc-btn-both");
      if (btnBoth) btnBoth.onclick = () => resolve("keep_both");
      document.getElementById("sc-btn-cancel").onclick = closeActionDialog;
      const btnSkip = document.getElementById("sc-btn-skip");
      if (btnSkip) btnSkip.onclick = () => openConflictModal((idx + 1) % list.length);
    },
  );
}

function renderChrome() {
  const s = state.dashboard?.summary || {};
  const cap = Number(s.monthly_budget_cap || 0);
  const spend = Number(s.regular_spend || 0);
  const pct = cap > 0 ? Math.min(100, (spend / cap) * 100) : 0;
  const uncat = Number(s.uncategorized_count || 0) + state.refunds.length + state.transfers.length;
  const ws = workspaceOf(state.page);

  const navIcons = {
    dashboard: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M3 10.5 12 3l9 7.5V20a1.5 1.5 0 0 1-1.5 1.5h-5V15h-5v6.5h-5A1.5 1.5 0 0 1 3 20z"/></svg>`,
    transactions: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>`,
    budget: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 9h18M8 14h5"/></svg>`,
    wealth: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 16l5-5 4 4 7-7"/><path d="M16 8h4v4"/></svg>`,
    investments: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M5 18v-5M10 18V8M15 18v-7M20 18V5"/></svg>`,
    accounts: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 9.5 12 4l9 5.5M4.5 20h15M6 10v7M10 10v7M14 10v7M18 10v7"/></svg>`,
    general: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`,
  };
  const navItems = [
    { id: "dashboard", match: ["dashboard"], label: t("nav.overview") },
    { id: "transactions", match: ["transactions", "analytics", "review"], label: t("nav.activity"), badge: uncat || "" },
    { id: "budget", match: ["budget", "salary", "cash", "subscriptions", "travel", "goals"], label: t("nav.plan") },
    { id: "wealth", match: ["wealth", "holdings", "wealthAccounts", "receivables", "taxStatements"], label: t("nav.wealth") },
    { id: "investments", match: ["investments"], label: t("nav.investments") },
    { id: "accounts", match: ["accounts"], label: t("nav.accounts"), badge: (state.pendingBankAccounts?.pending || []).length || "" },
    { id: "general", match: ["general", ...(window.innerWidth <= 640 ? ["accounts"] : []), "categorySettings", "mcpSettings", "devices", "settings"], label: t("nav.settings") },
  ];

  const todos = computeTodos();
  const isCollapsed = localStorage.getItem("finora_sidebar_collapsed") === "1";
  const appShellEl = document.getElementById("app-shell");
  if (appShellEl) appShellEl.classList.toggle("sidebar-collapsed", isCollapsed);
  const sbToggleLabel = t(isCollapsed ? "sidebar.expand" : "sidebar.collapse");
  const sbToggleSvg = isCollapsed
    ? `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="3.5" width="15" height="13" rx="2.5"/><path d="M7 3.5v13"/><path d="M10.5 7.5 13 10l-2.5 2.5"/></svg>`
    : `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="3.5" width="15" height="13" rx="2.5"/><path d="M7 3.5v13"/><path d="M13 7.5 10.5 10 13 12.5"/></svg>`;

  document.getElementById("sidebar").innerHTML = `
    <div class="brand-row-mobile" data-tauri-drag-region="deep">
      <div class="brand" data-tauri-drag-region="deep">${BRAND_MARK_HTML}<span class="brand-name">${esc(getBrandName())}</span></div>
      <div class="sidebar-utils">
        <button type="button" class="sidebar-toggle-btn" id="btn-sidebar-toggle" aria-expanded="${isCollapsed ? "false" : "true"}" title="${esc(sbToggleLabel)}" aria-label="${esc(sbToggleLabel)}">${sbToggleSvg}</button>
        <button type="button" class="privacy-toggle-btn" id="btn-privacy-toggle" aria-pressed="${isAmountsHidden() ? "true" : "false"}" title="${esc(t(isAmountsHidden() ? "privacy.show" : "privacy.hide"))}" aria-label="${esc(t(isAmountsHidden() ? "privacy.show" : "privacy.hide"))}">
          ${isAmountsHidden()
            ? `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3l14 14"/><path d="M8.5 8.5a2.3 2.3 0 0 0 3.2 3.2"/><path d="M6.4 6.5C4.5 7.7 3.1 9.4 2.5 10c1.3 2.4 4.1 5 7.5 5 1.2 0 2.3-.3 3.3-.8"/><path d="M9.9 5c3.4 0 6.2 2.6 7.6 5-.4.8-1 1.6-1.8 2.4"/></svg>`
            : `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 10c1.3-2.5 4.1-5 7.5-5s6.2 2.5 7.5 5c-1.3 2.5-4.1 5-7.5 5s-6.2-2.5-7.5-5Z"/><circle cx="10" cy="10" r="2.3"/></svg>`}
        </button>
        <button type="button" class="theme-toggle-btn" id="btn-theme-toggle" title="${esc(t("settings.theme_label"))}" aria-label="${esc(t("settings.theme_label"))}">
          ${resolveEffectiveTheme() === "dark"
            ? `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="10" cy="10" r="3.6"/><path d="M10 2.5v1.8M10 15.7v1.8M2.5 10h1.8M15.7 10h1.8M4.7 4.7l1.3 1.3M14 14l1.3 1.3M15.3 4.7L14 6M6 14l-1.3 1.3" stroke-linecap="round"/></svg>`
            : `<svg viewBox="0 0 20 20" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M15.8 11.9A6.4 6.4 0 0 1 8.1 4.2a6.6 6.6 0 1 0 7.7 7.7Z" stroke-linejoin="round"/></svg>`}
        </button>
        ${todos.openCount ? `<button type="button" class="mobile-todo-pill" id="open-todo-mobile" aria-label="Open to-do list">${t("nav.todo")} <span>${todos.openCount}</span></button>` : ""}
      </div>
    </div>
    <div class="mobile-kpi-strip" aria-label="Key metrics">
      <div><span class="anchor-lbl">${t("sidebar.cashflow")}</span><strong class="num">${fmt(s.net_cash_flow || 0, true)}</strong></div>
      <div><span class="anchor-lbl">${t("sidebar.budget")}</span><strong class="num">${pct.toFixed(0)}%</strong></div>
      <div><span class="anchor-lbl">${t("sidebar.net_worth_short")}</span><strong class="num">${fmt(state.wealth?.net_worth || 0)}</strong></div>
    </div>
    <div class="anchor-hero">
      <div>
        <div class="anchor-lbl">${esc(t("sidebar.net_cashflow", { month: state.month }))}</div>
        <div class="anchor-val num">${fmt(s.net_cash_flow || 0, true)}</div>
      </div>
      <div>
        <div class="anchor-lbl" style="display:flex;justify-content:space-between;margin-bottom:5px">
          <span>${t("sidebar.budget_used")}</span><strong class="num" style="color:#fff">${pct.toFixed(1)}%</strong>
        </div>
        <div class="anchor-track"><i style="width:${pct}%"></i></div>
      </div>
    </div>
    <nav class="nav" aria-label="Primary workspaces">
      ${navItems.map(n => `<button type="button" class="nav-btn ${n.match.includes(state.page) ? "active" : ""}" data-nav="${n.id}" title="${esc(n.label)}" aria-label="${esc(n.label)}"><span class="nav-ico" aria-hidden="true">${navIcons[n.id] || ""}</span><span class="nav-lbl">${n.label}</span>${n.badge ? `<span class="nav-badge">${n.badge}</span>` : ""}</button>`).join("")}
    </nav>
    <div class="anchor-foot">
      ${todos.openCount ? `<button type="button" class="todo-rail-btn" id="open-todo">
        <span>${t("nav.todo")}</span>
        <span class="nav-badge warn">${todos.openCount}</span>
      </button>` : ""}
      <div class="anchor-lbl">${t("sidebar.net_worth")}</div>
      <strong class="num">${fmt(state.wealth?.net_worth || 0)}</strong>
      <div class="anchor-foot-links">
        <button class="sidebar-link" id="open-features" type="button">${t("nav.whats_included")}</button>
        ${state.authStatus?.auth_configured && state.authStatus?.authenticated
          ? `<button class="sidebar-link" id="sidebar-lock" type="button" title="Lock screen (⌃⌘L)">${t("nav.lock")}</button>`
          : `<span class="enc-pill">AES-256-GCM</span>`}
      </div>
    </div>
  `;

  const [h1Raw, sub] = PAGE_META[state.page];
  const h1Map = { Overview: "nav.overview", Activity: "nav.activity", Plan: "nav.plan", Wealth: "nav.wealth", Investments: "nav.investments", Settings: "nav.settings", "Accounts & connections": "nav.accounts" };
  const h1 = h1Map[h1Raw] ? t(h1Map[h1Raw]) : h1Raw;
  const isSettingsPage = ws === "settings";
  const showFilters = ["dashboard", "transactions", "review", "analytics", "budget", "subscriptions"].includes(state.page);
  const accounts = state.dashboard?.accounts || [];
  const period = state.dashboard?.period || {};
  const startDay = state.settings?.month_start_day || period.month_start_day || 1;
  const periodText = period.date_from || period.date_to
    ? `${period.date_from || "…"} → ${period.date_to || "…"}`
    : state.month;
  const periodSub = showFilters
    ? (state.dateMode === "custom"
      ? `${periodText} · ${t("topbar.custom_range")}`
      : `${periodText} · ${t("topbar.cycle_starts", { day: startDay })}`)
    : sub;
  document.getElementById("topbar").innerHTML = `
    <div data-tauri-drag-region="deep"><h1>${h1}</h1><p>${esc(periodSub)}</p></div>
    <div class="controls">
      <select class="select" data-lang-switch aria-label="${esc(t("settings.lang_label"))}" title="${esc(t("settings.lang_label"))}" data-no-i18n>
        ${LANG_OPTIONS.map(o => `<option value="${o.id}" ${getLang() === o.id ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
      </select>
      ${Number(state.syncStatus?.pending_conflicts || 0) > 0 ? `<button type="button" class="sync-pill-btn" id="btn-topbar-conflicts" data-no-i18n>● ${esc(t("sync.conflicts_pill", { n: state.syncStatus.pending_conflicts }))}</button>` : ""}
      ${showFilters ? `
        <span class="seg-toggle" role="group" aria-label="Date mode">
          <button type="button" data-dmode="cycle" class="${state.dateMode === "cycle" ? "active" : ""}">${t("topbar.month")}</button>
          <button type="button" data-dmode="custom" class="${state.dateMode === "custom" ? "active" : ""}">${t("topbar.range")}</button>
        </span>
        <select class="select" id="acct-filter" aria-label="Account filter">
          <option value="all" ${state.account === "all" ? "selected" : ""}>${t("topbar.all_accounts")}</option>
          ${accounts.map(a => `<option value="${esc(a.id)}" ${state.account === a.id ? "selected" : ""}>${esc(a.name)}</option>`).join("")}
        </select>
        ${state.dateMode === "cycle" ? (() => {
          const [my, mm] = (state.month || localIsoToday().slice(0, 7)).split("-").map(Number);
          const loc = getDateLocale();
          const curLabel = new Date(my, (mm || 1) - 1, 1).toLocaleDateString(loc, { year: "numeric", month: "short" });
          const curCycle = cycleMonthForDate(localIsoToday(), startDay);
          const curYearMax = Number(curCycle.slice(0, 4));
          const py = Math.min(Number(state.monthPickerYear) || my, curYearMax);
          const nextDisabled = state.month >= curCycle;
          const nextYearDisabled = py >= curYearMax;
          const chevL = `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 3.5L5.5 8 10 12.5"/></svg>`;
          const chevR = `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3.5L10.5 8 6 12.5"/></svg>`;
          const chevD = `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 6.25L8 10.25 12 6.25"/></svg>`;
          const monthsHtml = Array.from({ length: 12 }, (_, idx) => {
            const mNum = idx + 1;
            const ym = `${py}-${String(mNum).padStart(2, "0")}`;
            const lbl = new Date(py, idx, 1).toLocaleDateString(loc, { month: "short" });
            const isFuture = ym > curCycle;
            const cls = ym === state.month ? "is-selected" : (ym === curCycle ? "is-current" : (isFuture ? "is-future" : ""));
            return `<button type="button" class="mp-cell ${cls}" data-mp-select="${ym}" data-no-i18n ${isFuture ? "disabled aria-disabled=\"true\"" : ""}>${esc(lbl)}</button>`;
          }).join("");
          return `<div class="month-stepper-wrap" id="month-stepper-wrap">
            <div class="month-stepper" role="group" aria-label="${esc(t("topbar.pick_month"))}">
              <button type="button" class="month-step-btn" id="btn-month-prev" aria-label="${esc(t("topbar.prev_month"))}" title="${esc(t("topbar.prev_month"))}">${chevL}</button>
              <button type="button" class="month-step-label" id="btn-month-picker" aria-haspopup="dialog" aria-expanded="${state.monthPickerOpen ? "true" : "false"}" data-no-i18n>
                <span>${esc(curLabel)}</span>${chevD}
              </button>
              <button type="button" class="month-step-btn" id="btn-month-next" aria-label="${esc(t("topbar.next_month"))}" title="${esc(t("topbar.next_month"))}" ${nextDisabled ? "disabled aria-disabled=\"true\"" : ""}>${chevR}</button>
            </div>
            ${state.monthPickerOpen ? `<div class="month-popover" id="month-popover" role="dialog" aria-label="${esc(t("topbar.pick_month"))}" data-tauri-drag-region="false">
              <div class="mp-head">
                <div class="mp-year-ctrl">
                  <button type="button" class="mp-year-btn" id="mp-year-prev" aria-label="Previous year">${chevL}</button>
                  <span class="mp-year-label">${py}</span>
                  <button type="button" class="mp-year-btn" id="mp-year-next" aria-label="Next year" ${nextYearDisabled ? "disabled aria-disabled=\"true\"" : ""}>${chevR}</button>
                </div>
                <button type="button" class="mp-today-btn" id="mp-jump-current" data-no-i18n>${esc(t("topbar.current_cycle"))}</button>
              </div>
              <div class="mp-grid">${monthsHtml}</div>
            </div>` : ""}
          </div>`;
        })() : `
          <input class="month-input date-input" id="range-from" type="date" value="${esc(state.dateFrom)}" aria-label="Start date">
          <input class="month-input date-input" id="range-to" type="date" value="${esc(state.dateTo)}" aria-label="End date">
        `}
      ` : ""}
      ${isSettingsPage ? "" : `
      <button class="ctl" id="btn-sync-all" type="button" ${state.syncingAll ? "disabled" : ""}>${state.syncingAll ? t("topbar.syncing") : t("topbar.sync_all")}</button>
      <button class="ctl primary" id="btn-quick-add" type="button">${t("topbar.add_tx")}</button>
      `}
    </div>
    ${showFilters && state.dateMode === "custom" ? `
      <div class="range-presets" aria-label="Quick date ranges">
        <button class="ctl sm" type="button" data-preset="30d">${t("topbar.last_30d")}</button>
        <button class="ctl sm" type="button" data-preset="90d">${t("topbar.last_90d")}</button>
        <button class="ctl sm" type="button" data-preset="ytd">${t("topbar.ytd")}</button>
        <button class="ctl sm" type="button" data-preset="last_month">${t("topbar.last_month")}</button>
        <button class="ctl sm ghost" type="button" data-preset="apply">${t("topbar.apply")}</button>
      </div>
    ` : ""}
  `;

  const tabsEl = document.getElementById("ws-tabs");
  if (ws) {
    const mobileTabs = (ws === "wealth" && window.innerWidth <= 640)
      ? [...WORKSPACE_TABS[ws].slice(0, 1), ["investments", t("nav.investments")], ...WORKSPACE_TABS[ws].slice(1)]
      : WORKSPACE_TABS[ws].filter(([id]) => id !== "accounts" || window.innerWidth <= 640).filter(([id]) => id !== "cash" || state.salaryPlan?.plan?.has_cash);
    tabsEl.innerHTML = `<nav class="ws-tabs">${mobileTabs.map(([id, lbl]) => `
      <button type="button" class="ws-tab ${state.page === id ? "active" : ""}" data-nav="${id}">
        ${id === "investments" ? esc(t("nav.investments")) : (t(`tab.${id === "wealth" ? "overview" : id}`) !== `tab.${id === "wealth" ? "overview" : id}` ? t(`tab.${id === "wealth" ? "overview" : id}`) : lbl)}
        ${id === "review" && uncat ? `<span class="ws-count">${uncat}</span>` : ""}
        ${id === "holdings" && state.wealth ? `<span class="ws-count blue">${state.wealth.positions.length}</span>` : ""}
      </button>`).join("")}</nav>`;
    centerTab(tabsEl.querySelector(".ws-tabs"));
  } else {
    tabsEl.innerHTML = "";
  }
}

/* ================= Views ================= */
function renderDashboard() {
  const d = state.dashboard;
  const s = d.summary;
  const cats = d.categories.filter(c => !c.is_system);
  const rulerSpend = state.includeTripInRuler ? s.regular_spend + s.trip_spend : s.regular_spend;
  const scale = Math.max(s.monthly_budget_cap * 1.15, s.regular_spend + s.trip_spend, 100);
  const wFixed = (s.fixed_floor / scale) * 100;
  const wFlex = (s.flexible_spend / scale) * 100;
  const free = Math.max(0, s.monthly_budget_cap - s.regular_spend);
  const wFree = state.includeTripInRuler ? 0 : (free / scale) * 100;
  const wTrip = (s.trip_spend / scale) * 100;
  const capLeft = (s.monthly_budget_cap / scale) * 100;

  if (s.transaction_count === 0 && !state.wealth?.positions?.length && !state.wealth?.cash_accounts?.length) {
    return `
      <div class="card onboarding" data-no-i18n>
        <h2>${esc(t("onb.welcome"))}</h2>
        <p>${esc(t("onb.desc"))}</p>
        <div style="display:flex;gap:10px;justify-content:center;flex-wrap:wrap">
          <button class="ctl primary" id="onb-add-tx" type="button">${esc(t("topbar.add_tx"))}</button>
          <button class="ctl" data-nav="accounts" type="button">${esc(t("onb.connect_bank"))}</button>
          <button class="ctl" data-nav="wealthAccounts" type="button">${esc(t("onb.add_cash_debt"))}</button>
          <button class="ctl" data-nav="holdings" type="button">${esc(t("onb.add_holding"))}</button>
        </div>
      </div>`;
  }

  const daily = d.daily_cashflow || [];
  let chartSvg = `<p class="tx-sub">No activity recorded in ${esc(state.month)} yet.</p>`;
  if (daily.length) {
    const vals = daily.map(p => p.cumulative);
    const min = Math.min(0, ...vals), max = Math.max(100, ...vals), span = max - min || 1;
    const pts = daily.map((p, i) => ({
      x: 24 + (daily.length === 1 ? 300 : (i / (daily.length - 1)) * 612),
      y: 126 - ((p.cumulative - min) / span) * 104,
      p,
    }));
    const poly = pts.map(pt => `${pt.x.toFixed(1)},${pt.y.toFixed(1)}`).join(" ");
    const zeroY = 126 - ((0 - min) / span) * 104;
    chartSvg = `<svg class="chart-svg" viewBox="0 0 660 154">
      <line x1="24" y1="${zeroY.toFixed(1)}" x2="636" y2="${zeroY.toFixed(1)}" stroke="var(--line)" stroke-dasharray="3 3"/>
      <polygon points="24,${zeroY.toFixed(1)} ${poly} ${pts[pts.length - 1].x.toFixed(1)},${zeroY.toFixed(1)}" fill="var(--accent)" fill-opacity="0.10"/>
      <polyline points="${poly}" fill="none" stroke="var(--accent)" stroke-width="2.2"/>
      ${pts.map(pt => `<circle cx="${pt.x.toFixed(1)}" cy="${pt.y.toFixed(1)}" r="3.8" fill="var(--card)" stroke="var(--accent)" stroke-width="2"/>`).join("")}
      <text x="24" y="146" font-size="11" fill="var(--ink-3)">${esc(daily[0].date.slice(5))}</text>
      <text x="636" y="146" text-anchor="end" font-size="11" fill="var(--ink-3)">${esc(daily[daily.length - 1].date.slice(5))}</text>
    </svg>`;
  }

  const recent = (state.txData.transactions || []).slice(0, 6);
  const tripCard = s.trip_count > 0
    ? `<div class="card" style="background:var(--trip-soft);border-color:#cfe0f5">
        <div class="kpi-label" style="color:var(--trip)">Trips &amp; events · excluded</div>
        <div class="kpi-val disp-num">${fmt(s.trip_spend)}</div>
        <p class="tx-sub">${s.trip_count} charge(s) kept outside monthly caps.</p>
        <button class="text-link" data-nav="travel" type="button">Manage trips →</button>
      </div>`
    : `<div class="card">
        <h3>Trips &amp; events <span class="sub">None in ${esc(state.month)}</span></h3>
        <p class="tx-sub" style="margin:0 0 8px">${state.events.length} total event(s). Pre-trip flight/hotel bookings can be tagged any time.</p>
        <button class="text-link" data-nav="travel" type="button">Open Trips &amp; events →</button>
      </div>`;

  return `
    <div class="grid-3 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label">Income (+ linked refunds)</div><div class="kpi-val disp-num">${fmt(s.income + s.refunds)}</div><div class="kpi-sub">${s.transaction_count} rows ${state.dateMode === "custom" ? "in range" : `in ${esc(state.month)}`}</div></div>
      <div class="card kpi-card"><div class="kpi-label">${state.includeTripInRuler ? "Spend (incl. trip)" : "Regular spending"}</div><div class="kpi-val disp-num neg">${fmt(rulerSpend)}</div><div class="kpi-sub">${s.monthly_budget_cap - rulerSpend >= 0 ? `${fmt(s.monthly_budget_cap - rulerSpend)} left under cap` : `${fmt(rulerSpend - s.monthly_budget_cap)} over cap`}</div></div>
      <div class="card kpi-card kpi-span-mobile"><div class="kpi-label">Fixed recurring floor</div><div class="kpi-val disp-num">${fmt(s.fixed_floor)}</div><div class="kpi-sub">${s.monthly_budget_cap > 0 ? `${Math.round((s.fixed_floor / s.monthly_budget_cap) * 100)}% of budget cap` : "Set category caps in Plan"}</div></div>
    </div>

    <div class="overview-grid">
      <div class="stack">
        <div class="card">
          <h3><span>Monthly budget ruler <span class="num sub">${fmt(rulerSpend)} / ${fmt(s.monthly_budget_cap)}</span></span>
            ${s.trip_spend > 0 ? `<label class="switch"><input type="checkbox" id="toggle-trip-ruler" ${state.includeTripInRuler ? "checked" : ""}> Simulate incl. trip</label>` : ""}
          </h3>
          <div class="ruler-track">
            <div class="r-seg fixed" style="width:${wFixed}%"></div>
            <div class="r-seg flex" style="width:${wFlex}%"></div>
            <div class="r-seg free" style="width:${wFree}%"></div>
            ${s.trip_spend > 0 ? `<div class="r-seg ${state.includeTripInRuler ? "trip-over" : "trip"}" style="width:${wTrip}%"></div>` : ""}
            <div class="ruler-cap" style="left:${Math.min(99.5, capLeft)}%"></div>
          </div>
          <div class="ruler-legend">
            <span><i class="sw" style="background:var(--fixed)"></i>Fixed ${fmt(s.fixed_floor)}</span>
            <span><i class="sw" style="background:var(--accent)"></i>Flexible ${fmt(s.flexible_spend)}</span>
            <span><i class="sw" style="background:var(--surface-2);border:1px solid var(--line)"></i>Left ${fmt(free)}</span>
            <span><i class="sw" style="background:var(--ink)"></i>Cap ${fmt(s.monthly_budget_cap)}</span>
            ${s.trip_spend > 0 ? `<span><i class="sw" style="background:${state.includeTripInRuler ? "var(--danger)" : "var(--trip)"}"></i>Trip ${fmt(s.trip_spend)}</span>` : ""}
          </div>
        </div>

        <div class="card">
          <h3>Cumulative cashflow <button class="text-link" data-nav="budget" type="button">Edit caps →</button></h3>
          ${chartSvg}
        </div>

        <div class="card">
          <h3>Recent activity <button class="text-link" data-nav="transactions" type="button">View all →</button></h3>
          ${recent.length ? `<div class="table-wrap"><table class="mobile-tx-table"><thead><tr><th>Date</th><th>Merchant</th><th>Category</th><th class="r">Amount</th></tr></thead><tbody>
            ${recent.map(tx => {
              const cat = catById(tx.category_id);
              const splitTag = tx.splits?.length ? `<span class="tag ok">Split · ${tx.splits.length}</span>` : "";
              return `<tr class="clickable" data-open-tx="${tx.id}">
                <td class="num tx-sub col-date">${renderTxDateCell(tx)}</td>
                <td class="col-main"><div class="tx-name">${esc(tx.note || tx.merchant_name)}</div><div class="tx-sub">${esc(tx.account_name)}${tx.is_recurring ? " · floor" : ""}</div></td>
                <td class="col-cat">${splitTag || (tx.event_name ? `<span class="tag trip">${esc(tx.event_name)}</span>` : `<span class="tag ${tx.category_id === "other" ? "warn" : ""}"><i class="cat-dot" style="background:${esc(cat.color)};width:7px;height:7px"></i>${esc(cat.name)}</span>`)}</td>
                <td class="r num col-amt ${tx.amount >= 0 ? "amt-pos" : "amt-neg"}">${fmt(tx.amount, true, tx.currency)}</td>
              </tr>`;
            }).join("")}
          </tbody></table></div>` : `<p class="tx-sub">No transactions in ${esc(state.month)}.</p>`}
        </div>
      </div>

      <aside class="stack">
        <div class="card">
          <h3>Categories <button class="text-link" data-nav="categorySettings" type="button">Manage →</button></h3>
          ${cats.slice(0, 6).map(c => {
            const over = c.monthly_budget > 0 && c.spent > c.monthly_budget;
            const w = c.monthly_budget > 0 ? Math.min(100, (c.spent / c.monthly_budget) * 100) : 0;
            return `<div style="margin-bottom:10px">
              <div style="display:flex;justify-content:space-between;font-size:12.5px">
                <span><i class="cat-dot" style="background:${esc(c.color)};margin-right:6px"></i>${esc(c.name)}</span>
                <strong class="num" style="color:${over ? "var(--danger)" : "inherit"}">${fmt(c.spent)} / ${fmt(c.monthly_budget)}</strong>
              </div>
              <div class="cat-bar"><i class="${over ? "over" : ""}" style="width:${w}%;background:${esc(c.color)}"></i></div>
            </div>`;
          }).join("")}
        </div>
        ${tripCard}
        ${state.salaryPlan?.salary?.arrived ? `<div class="card" data-no-i18n>
          <h3>${esc(t("tab.salary"))} <button class="text-link" data-nav="salary" type="button">${esc(t("salary.adjust"))} →</button></h3>
          ${allocationRowsHtml(state.salaryPlan, { fmt, esc })}
        </div>` : ""}
        ${(state.goalsData?.goals || []).filter(g => !g.is_archived).length ? `<div class="card">
          <h3>Savings goals <button class="text-link" data-nav="goals" type="button">Manage →</button></h3>
          ${state.goalsData.goals.filter(g => !g.is_archived).slice(0, 3).map(g => `<div style="margin-bottom:10px">
            <div style="display:flex;justify-content:space-between;font-size:12.5px">
              <span><i class="cat-dot" style="background:${esc(g.color)};margin-right:6px"></i>${esc(g.name)}</span>
              <strong class="num">${fmt(g.current_amount)} / ${fmt(g.target_amount)}</strong>
            </div>
            <div class="cat-bar"><i style="width:${g.progress_pct}%;background:${esc(g.color)}"></i></div>
          </div>`).join("")}
        </div>` : ""}
        <div class="card">
          <h3>Portfolio <button class="text-link" data-nav="holdings" type="button">Holdings →</button></h3>
          <div style="display:flex;justify-content:space-between;align-items:baseline">
            <div><div class="tx-sub">Gross assets</div><strong class="num" style="font-size:19px">${fmt(state.wealth?.gross_assets || 0)}</strong></div>
            <div style="text-align:right"><div class="tx-sub">Liabilities</div><strong class="num" style="font-size:17px;color:var(--danger)">−${fmt(state.wealth?.liability_total || 0)}</strong></div>
          </div>
        </div>
      </aside>
    </div>
  `;
}

function renderTransactions() {
  const catFilter = state.txCategoryFilter;
  const rows = (state.txData.transactions || []).filter(t => {
    if (catFilter) {
      const inSplits = t.splits?.some(s => s.category_id === catFilter);
      if (t.category_id !== catFilter && !inSplits) return false;
    }
    if (state.txFilter === "uncat") return t.category_id === "other";
    if (state.txFilter === "rec") return t.is_recurring;
    if (state.txFilter === "trip") return !!t.event_id;
    if (state.txFilter === "split") return t.splits?.length > 0;
    return true;
  });
  const activeCatObj = catFilter ? catById(catFilter) : null;

  return `
    <div class="search-row">
      <div class="tabs" style="margin:0;flex-wrap:wrap">
        ${[["all", `All (${state.txData.transactions.length})`], ["uncat", "Uncategorized"], ["rec", "Recurring"], ["trip", "Trips"], ["split", "Splits"]].map(([id, lbl]) => `<button type="button" class="tab ${!catFilter && state.txFilter === id ? "active" : ""}" data-txf="${id}">${lbl}</button>`).join("")}
        ${activeCatObj ? `<button type="button" class="tab active" id="tx-cat-clear" title="Clear category filter" style="display:inline-flex;align-items:center;gap:6px"><i class="cat-dot" style="background:${esc(activeCatObj.color)};width:7px;height:7px"></i>${esc(activeCatObj.name)} (${rows.length}) ×</button>` : ""}
      </div>
      <div class="search-actions">
        <input class="input" id="tx-search" placeholder="Search merchant or note..." value="${esc(state.txSearch)}">
        <button class="ctl primary hide-mobile" id="tx-add-inline" type="button">+ Add transaction</button>
      </div>
    </div>
    <div class="card tx-list-card" style="padding:8px 20px">
      ${rows.length ? `<div class="table-wrap"><table class="mobile-tx-table">
        <thead><tr><th>Date</th><th>Merchant</th><th>Category</th><th>Flags</th><th class="r">Amount</th></tr></thead>
        <tbody>${rows.map(tx => {
          const cat = catById(tx.category_id);
          return `<tr class="clickable" data-open-tx="${tx.id}">
            <td class="num tx-sub col-date">${renderTxDateCell(tx)}</td>
            <td class="col-main"><div class="tx-name">${esc(tx.note || tx.merchant_name)}</div><div class="tx-sub">${esc(tx.account_name)}</div></td>
            <td class="col-cat"><span class="tag ${tx.category_id === "other" ? "warn" : ""}"><i class="cat-dot" style="background:${esc(cat.color)};width:7px;height:7px"></i>${esc(cat.name)}</span></td>
            <td class="col-flag">${(() => {
              if (tx.repaid_receivables?.length) return `<span class="tag ok">${esc(t("rec.status_repaid"))}</span>`;
              if (tx.splits?.length) {
                const loanSplits = tx.splits.filter(s => s.is_loan);
                if (loanSplits.length) {
                  const openLoans = loanSplits.filter(s => s.loan?.status !== "repaid");
                  return openLoans.length
                    ? `<span class="tag warn">${esc(t("rec.split_loan"))} · ${tx.splits.length}</span>`
                    : `<span class="tag ok">✓ ${esc(t("rec.status_repaid"))} · ${tx.splits.length}</span>`;
                }
                return `<span class="tag ok">Split · ${tx.splits.length}</span>`;
              }
              if (tx.event_name) return `<span class="tag trip">${esc(tx.event_name)}</span>`;
              if (tx.is_recurring) return `<span class="tag ok">Floor</span>`;
              if (tx.is_transfer) return `<span class="tag">Transfer</span>`;
              return `<span class="tx-sub">—</span>`;
            })()}</td>
            <td class="r num col-amt ${tx.amount >= 0 ? "amt-pos" : "amt-neg"}">${fmt(tx.amount, true, tx.currency)}</td>
          </tr>`;
        }).join("")}</tbody>
      </table></div>` : `<p class="tx-sub" style="padding:20px 0">No transactions found.</p>`}
    </div>
  `;
}

function renderReview() {
  const uncat = (state.txData.transactions || []).filter(t => t.category_id === "other");
  return `
    ${state.refunds.map(r => `<div class="banner warn" style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap">
      <div><strong>Possible refund:</strong> ${esc(r.merchant)} · Purchase ${r.purchase_date} (${fmt(r.purchase_amount)}) ↔ Credit ${r.refund_date} (${fmt(r.refund_amount, true)})</div>
      <div style="display:flex;gap:8px"><button class="ctl sm ghost" data-rj-rf="${r.refund_id}:${r.purchase_id}" type="button">Reject</button><button class="ctl sm primary" data-ok-rf="${r.refund_id}:${r.purchase_id}" type="button">Link refund</button></div>
    </div>`).join("")}
    ${state.transfers.map(tr => `<div class="banner trip" style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap">
      <div><strong>Possible internal transfer:</strong> ${tr.debit_date} ${fmt(tr.amount)} ↔ ${tr.credit_date} ${fmt(-tr.amount, true)}</div>
      <button class="ctl sm primary" data-ok-tr="${tr.debit_id}:${tr.credit_id}" type="button">Confirm transfer</button>
    </div>`).join("")}
    <div class="card">
      <h3>Uncategorized transactions (${uncat.length}) <button class="ctl sm" data-nav="categorySettings" type="button">Edit rules</button></h3>
      ${uncat.length ? uncat.map(tx => `<div class="list-row">
        <div><strong>${esc(tx.merchant_name)}</strong><div class="tx-sub">${esc(tx.booked_at)} · ${esc(tx.account_name)} · ${fmt(tx.amount, true, tx.currency)}</div></div>
        <div style="display:flex;gap:8px">
          <select class="mini-select" data-quick-cat="${tx.id}">
            ${state.categories.map(c => `<option value="${esc(c.id)}" ${tx.category_id === c.id ? "selected" : ""}>${esc(tr(c.name))}</option>`).join("")}
          </select>
          <button class="ctl sm" data-open-tx="${tx.id}" type="button">Organize</button>
        </div>
      </div>`).join("") : `<p class="tx-sub" style="margin:0">Everything in ${esc(state.month)} is categorized.</p>`}
    </div>
  `;
}

function renderBudget() {
  const s = state.dashboard?.summary || {};
  const cats = (state.dashboard?.categories || []).filter(c => !c.is_system);
  const baseCur = state.settings?.base_currency || "EUR";
  const curSym = { EUR: "€", USD: "$", GBP: "£", CHF: "CHF " }[baseCur] || `${baseCur} `;
  const unsetCount = cats.filter(c => Number(c.monthly_budget || 0) === 0 && Number(c.last_month_spent || 0) > 0).length;
  return `
    <div class="grid-3 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label">Total monthly cap</div><div class="kpi-val disp-num">${fmt(s.monthly_budget_cap || 0)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Fixed recurring floor</div><div class="kpi-val disp-num">${fmt(s.fixed_floor || 0)}</div></div>
      <div class="card kpi-card kpi-span-mobile"><div class="kpi-label">Flexible headroom</div><div class="kpi-val disp-num">${fmt(Math.max(0, (s.monthly_budget_cap || 0) - (s.fixed_floor || 0)))}</div></div>
    </div>
    <div class="card">
      <h3>
        <span data-no-i18n>${esc(t("budget.title"))}</span>
        <span class="u-row-wrap">
          ${unsetCount ? `<button class="ctl sm" id="btn-fill-last-mo" type="button" data-no-i18n>${esc(t("budget.fill_last"))}</button>` : ""}
          <button class="ctl sm" data-nav="categorySettings" type="button">+ Add category</button>
        </span>
      </h3>
      ${cats.map(c => {
        const cap = Number(c.monthly_budget || 0);
        const spent = Number(c.spent || 0);
        const lastMo = Number(c.last_month_spent || 0);
        const lastRounded = Math.round(lastMo);
        const over = cap > 0 && spent > cap;
        const pct = cap > 0 ? Math.min(100, (spent / cap) * 100) : 0;
        const meta = lastMo > 0
          ? t("budget.spent_meta", { spent: fmt(spent), last: fmt(lastMo) })
          : t("budget.spent_only", { spent: fmt(spent) });
        return `<div class="budget-row">
          <div class="budget-row-info">
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px">
              <strong><i class="cat-dot" style="background:${esc(c.color)};margin-right:6px"></i>${esc(c.name)}</strong>
              <span class="tx-sub num" data-no-i18n style="color:${over ? "var(--danger)" : "var(--ink-3)"}">${esc(meta)}</span>
            </div>
            ${cap > 0 ? `<div class="cat-bar" style="margin-top:6px"><i class="${over ? "over" : ""}" style="width:${pct}%;background:${esc(c.color)}"></i></div>` : ""}
          </div>
          <div class="budget-row-ctrl">
            ${lastMo > 0 && Math.abs(cap - lastRounded) >= 1 ? `<button type="button" class="ctl sm ghost" data-use-last="${esc(c.id)}" data-last-val="${lastRounded}" data-no-i18n>${esc(t("budget.use_last"))}</button>` : ""}
            <div class="budget-inp-wrap">
              <span>${esc(curSym)}</span>
              <input type="number" min="0" step="1" class="num" value="${cap > 0 ? cap : ""}" placeholder="${lastRounded > 0 ? lastRounded : "0"}" aria-label="${esc(c.name)}" data-budget-id="${esc(c.id)}" data-budget-name="${esc(c.name)}" data-budget-color="${esc(c.color)}">
            </div>
          </div>
        </div>`;
      }).join("")}
    </div>
  `;
}

// Fixed costs, next to the salary split and on the Recurring page.
function fixedCostsPanel() {
  if (!state.fixedCosts) return "";
  const need = (state.salaryPlan?.allocation || []).find(a => a.bucket === "need");
  return fixedCostsHtml(state.fixedCosts, need ? need.total : null, { fmt, esc });
}

function renderSubscriptions() {
  const dashItems = Array.isArray(state.dashboard?.recurring_items) ? state.dashboard.recurring_items : null;
  const recs = dashItems ?? (state.txData.transactions || []).filter(t => t.is_recurring);
  const periodFloor = Number(state.dashboard?.summary?.fixed_floor || 0);
  const allFloor = dashItems
    ? Number(state.dashboard?.summary?.recurring_floor_all || 0)
    : recs.filter(t => t.amount < 0).reduce((sum, t) => sum + (-t.amount), 0);
  return `
    ${fixedCostsPanel()}
    <div class="card" style="margin-top:16px" data-no-i18n>
      <h3>${esc(t("rec_floor.title", { all: fmt(allFloor) }))} <span class="sub">${esc(t("rec_floor.sub", { period: fmt(periodFloor), tol: state.settings.recurring_tolerance_pct }))}</span></h3>
      ${recs.length ? recs.map(r => `<div class="list-row">
        <div>
          <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
            <strong>${esc(r.note || r.merchant_name)}</strong>
            ${r.in_period === false ? `<span class="tag">${esc(t("rec_floor.other_period"))}</span>` : ""}
          </div>
          <div class="tx-sub">${esc(String(r.booked_at || "").slice(0, 10))} · ${esc(r.account_name || "")}</div>
        </div>
        <div style="display:flex;gap:12px;align-items:center"><strong class="num">${fmt(r.amount, true, r.currency)}</strong><button class="ctl sm ghost" data-unrec="${r.id}" type="button">${esc(t("rec_floor.remove"))}</button></div>
      </div>`).join("") : `<p class="tx-sub">${esc(t("rec_floor.empty"))}</p>`}
    </div>
  `;
}

function renderTravel() {
  const ev = state.eventDetail?.event;
  const txs = state.eventDetail?.transactions || [];
  return `
    <div class="events-layout">
      <div class="card">
        <h3>Trips &amp; events <button class="ctl sm primary" id="new-ev-btn" type="button">+ New</button></h3>
        <div class="stack" style="gap:8px">
          ${state.events.map(item => `<button type="button" class="event-card ${item.id === state.selectedEventId ? "active" : ""}" data-ev-pick="${item.id}">
            <div style="display:flex;justify-content:space-between;align-items:center"><strong><i class="cat-dot" style="background:${esc(item.color)};margin-right:6px"></i>${esc(item.name)}</strong><span class="tag">${item.is_completed ? "done" : "active"}</span></div>
            <div class="tx-sub">${esc(item.date_from)} → ${esc(item.date_to)}</div>
            <div class="num" style="font-weight:600">${item.transaction_count} rows · ${fmt(item.total_spend)}</div>
          </button>`).join("") || `<p class="tx-sub">No events yet.</p>`}
        </div>
      </div>
      <div class="card">
        ${ev ? `
          <h3><span>${esc(ev.name)} <span class="sub">${esc(ev.date_from)} → ${esc(ev.date_to)}</span></span>
            <span class="u-row-wrap">
              <button class="ctl sm" type="button" data-pdf-ev="${ev.id}">Download PDF</button>
              <button class="ctl sm" id="ev-complete" type="button">${ev.is_completed ? "Completed ✓" : "Mark complete"}</button>
              <button class="ctl sm danger" id="ev-delete" type="button">Delete</button>
            </span>
          </h3>
          <p class="tx-sub" style="margin:0 0 10px">Pre-trip bookings outside date window are fully allowed — marked as <strong>outside dates</strong> for clarity.</p>
          ${txs.length ? txs.map(t => `<div class="list-row trip-tx-row">
            <label class="switch" style="color:var(--ink)"><input type="checkbox" data-ev-cb="${t.id}" ${t.selected ? "checked" : ""}><span><strong>${esc(t.merchant_name)}</strong> <span class="tx-sub">· ${esc(t.booked_at)}${t.in_trip_dates ? "" : ` · ${tr("outside dates")}`}</span></span></label>
            <strong class="num">${fmt(t.amount, true, t.currency)}</strong>
          </div>`).join("") : `<p class="tx-sub">No expenses available to assign.</p>`}
        ` : `<p class="tx-sub">Create a trip on the left to isolate travel spending.</p>`}
      </div>
    </div>
  `;
}

/* ================= WEALTH (P0: Stacked + Debt below 0 + Rebalancing + Tax) ================= */
function renderStackedSvg(history) {
  if (!history.length) return `<p class="tx-sub">Add cash, holdings, or liabilities to render your stacked wealth trend.</p>`;
  const mode = state.wealthChartMode;
  const assetLayers = [
    { key: "cash_total", label: "Cash", color: "var(--fixed)" },
    { key: "etf_total", label: "ETFs", color: "var(--accent)" },
    { key: "stock_total", label: "Stocks", color: "#3b82f6" },
    { key: "crypto_total", label: "Crypto", color: "var(--crypto)" },
  ].filter(l => state.wealthLayers[l.key.replace("_total", "")]);
  const showDebt = mode === "value" && state.wealthLayers.liability;

  const series = history.length === 1 ? [history[0], history[0]] : history;
  const n = series.length;
  const W = 720, H = 244, padL = 56, padR = 20, padT = 16, padB = 28;
  const plotW = W - padL - padR, plotH = H - padT - padB;
  const assetTotals = series.map(h => assetLayers.reduce((s, l) => s + Number(h[l.key] || 0), 0));
  const debtTotals = series.map(h => showDebt ? Number(h.liability_total || 0) : 0);
  const netTotals = series.map((_, i) => assetTotals[i] - debtTotals[i]);
  const rawMax = mode === "pct" ? 100 : Math.max(1000, ...assetTotals) * 1.08;
  const rawMin = mode === "pct" ? 0 : (showDebt ? -Math.max(0, ...debtTotals) * 1.15 : 0);
  const step = mode === "pct" ? 25 : (rawMax > 100000 ? 25000 : rawMax > 40000 ? 15000 : 10000);
  const maxY = mode === "pct" ? 100 : Math.ceil(rawMax / step) * step;
  const minY = mode === "pct" ? 0 : (showDebt && rawMin < 0 ? -Math.ceil(Math.abs(rawMin) / step) * step : 0);
  const spanY = maxY - minY || 1;
  const xAt = i => padL + (i / (n - 1)) * plotW;
  const yAt = v => padT + ((maxY - v) / spanY) * plotH;

  const prev = new Array(n).fill(0);
  const paths = assetLayers.map(layer => {
    const next = series.map((h, i) => prev[i] + (mode === "pct" ? (assetTotals[i] ? (h[layer.key] / assetTotals[i]) * 100 : 0) : h[layer.key]));
    const poly = `${next.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ")} ${prev.slice().reverse().map((v, ri) => `${xAt(n - 1 - ri).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ")}`;
    for (let i = 0; i < n; i++) prev[i] = next[i];
    return { layer, poly };
  });
  const debtPoly = showDebt ? `${series.map((_, i) => `${xAt(i).toFixed(1)},${yAt(0).toFixed(1)}`).join(" ")} ${series.slice().reverse().map((h, ri) => `${xAt(n - 1 - ri).toFixed(1)},${yAt(-h.liability_total).toFixed(1)}`).join(" ")}` : "";
  const netLine = showDebt ? netTotals.map((v, i) => `${xAt(i).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ") : "";
  const ticks = [];
  for (let t = minY; t <= maxY + 0.01; t += step) ticks.push(t);
  const hi = Math.max(0, Math.min(history.length - 1, state.wealthHoverIdx));
  const curRow = history[hi];
  const regNames = new Set((state.wealth?.asset_classes || []).map(c => c.name.toLowerCase()));
  const showLayer = (cls, key) => regNames.has(cls.toLowerCase()) || history.some(h => Math.abs(Number(h[key] || 0)) > 0.001);
  const allLayersMeta = [
    ["cash", "Cash", "cash_total", "var(--fixed)"],
    ["etf", "ETF", "etf_total", "var(--accent)"],
    ["stock", "Stock", "stock_total", "#3b82f6"],
    ["crypto", "Crypto", "crypto_total", "var(--crypto)"],
  ].filter(([, lbl, key]) => showLayer(lbl, key));
  const readoutParts = allLayersMeta
    .map(([, lbl, key]) => `${tr(lbl)} ${fmt(curRow[key])}`)
    .concat([tr(`Debt −${fmt(curRow.liability_total)}`)])
    .join(" · ");

  return `
    <div class="stack-readout">
      <span><strong>${esc(curRow.snapshot_date)}</strong> · Net worth <strong class="num">${fmt(curRow.net_worth)}</strong></span>
      <span class="num">${readoutParts}</span>
    </div>
    <svg class="stacked-svg" viewBox="0 0 ${W} ${H}">
      ${ticks.map(t => `<line x1="${padL}" y1="${yAt(t).toFixed(1)}" x2="${W - padR}" y2="${yAt(t).toFixed(1)}" stroke="${t === 0 ? "var(--ink-3)" : "var(--line-soft)"}" stroke-width="${t === 0 ? 1.2 : 1}"/><text x="${padL - 8}" y="${(yAt(t) + 4).toFixed(1)}" text-anchor="end" font-size="11" fill="var(--ink-3)">${mode === "pct" ? `${t}%` : (isAmountsHidden() ? "€••" : `${t < 0 ? "−" : ""}€${Math.abs(Math.round(t / 1000))}k`)}</text>`).join("")}
      ${paths.map(p => `<polygon points="${p.poly}" fill="${p.layer.color}" fill-opacity="0.82"/>`).join("")}
      ${showDebt ? `<polygon points="${debtPoly}" fill="var(--danger)" fill-opacity="0.45"/><polyline points="${netLine}" fill="none" stroke="var(--ink)" stroke-width="2" stroke-dasharray="5 3"/>` : ""}
      ${series.map((h, i) => `<text x="${xAt(i).toFixed(1)}" y="${H - 8}" text-anchor="middle" font-size="11" fill="var(--ink-3)">${esc(h.snapshot_date.slice(5))}</text>`).join("")}
    </svg>
    <div class="stack-legend">
      ${[...allLayersMeta.map(([k, lbl, , col]) => [k, lbl, col]), ["liability", "Liabilities (−)", "var(--danger)"]].map(([k, lbl, col]) => `
        <button type="button" class="stack-pill ${state.wealthLayers[k] ? "" : "off"}" data-wlayer="${k}"><i class="sw" style="background:${col}"></i>${lbl}</button>`).join("")}
    </div>`;
}

function renderMonthlyTrendSvg(trend) {
  const W = 820, H = 258, PL = 52, PR = 18, PT = 18, PB = 34;
  const pw = W - PL - PR, ph = H - PT - PB;
  const maxPos = Math.max(100, ...trend.map(t => Math.max(t.income || 0, t.spend || 0, t.net || 0)));
  const minNeg = Math.min(0, ...trend.map(t => t.net || 0));
  const step = Math.pow(10, Math.floor(Math.log10(maxPos)));
  const niceMax = Math.ceil(maxPos / step) * step;
  const niceMin = minNeg < 0 ? -Math.ceil(Math.abs(minNeg) / (step / 2)) * (step / 2) : 0;
  const span = Math.max(1, niceMax - niceMin);
  const yOf = v => PT + ph - ((v - niceMin) / span) * ph;
  const yZero = yOf(0);
  const n = Math.max(1, trend.length);
  const slot = pw / n;
  const bw = Math.min(26, Math.max(9, slot * 0.28));
  const ticks = [niceMin, niceMin + span * 0.25, niceMin + span * 0.5, niceMin + span * 0.75, niceMax]
    .filter((v, i, arr) => i === 0 || Math.abs(v - arr[i - 1]) > 0.01);
  const shortAmt = v => {
    if (isAmountsHidden()) return "••";
    const abs = Math.abs(v);
    const s = abs >= 1000 ? `${(abs / 1000).toFixed(abs % 1000 === 0 ? 0 : 1)}k` : `${Math.round(abs)}`;
    return v < 0 ? `-${s}` : s;
  };
  const linePts = trend.map((t, i) => `${(PL + slot * i + slot / 2).toFixed(1)},${yOf(t.net).toFixed(1)}`).join(" ");

  return `<svg class="analytics-svg" viewBox="0 0 ${W} ${H}" role="img" aria-label="Monthly income vs spend chart">
    ${ticks.map(t => {
      const y = yOf(t).toFixed(1);
      const isZero = Math.abs(t) < 0.01;
      return `<line x1="${PL}" y1="${y}" x2="${W - PR}" y2="${y}" stroke="${isZero ? "#cfd9e6" : "#edf2f7"}" stroke-width="1"/>
        <text x="${PL - 8}" y="${Number(y) + 4}" text-anchor="end" font-size="12.5" fill="#56657c" class="num">${shortAmt(t)}</text>`;
    }).join("")}
    ${trend.map((t, i) => {
      const cx = PL + slot * i + slot / 2;
      const ih = Math.max(0, yZero - yOf(t.income));
      const sh = Math.max(0, yZero - yOf(t.spend));
      const label = fmtMonthShort(t.month);
      return `<g class="chart-bar-hit" data-an-month="${esc(t.month)}" data-an-inc="${t.income}" data-an-sp="${t.spend}" data-an-net="${t.net}">
        <rect x="${(cx - slot / 2).toFixed(1)}" y="${PT}" width="${slot.toFixed(1)}" height="${ph}" fill="transparent"/>
        <rect x="${(cx - bw - 1.5).toFixed(1)}" y="${yOf(t.income).toFixed(1)}" width="${bw.toFixed(1)}" height="${Math.max(ih > 0 ? 2 : 0, ih).toFixed(1)}" rx="3" fill="#0e7c5a"/>
        <rect x="${(cx + 1.5).toFixed(1)}" y="${yOf(t.spend).toFixed(1)}" width="${bw.toFixed(1)}" height="${Math.max(sh > 0 ? 2 : 0, sh).toFixed(1)}" rx="3" fill="#132b52"/>
        <text x="${cx.toFixed(1)}" y="${H - 10}" text-anchor="middle" font-size="12.5" fill="#56657c" class="num">${esc(label)}</text>
      </g>`;
    }).join("")}
    ${trend.length > 1 ? `<polyline points="${linePts}" fill="none" stroke="#1d4ed8" stroke-width="2.4" stroke-linejoin="round" stroke-linecap="round"/>` : ""}
    ${trend.map((t, i) => {
      const cx = PL + slot * i + slot / 2;
      return `<circle cx="${cx.toFixed(1)}" cy="${yOf(t.net).toFixed(1)}" r="4" fill="#fff" stroke="#1d4ed8" stroke-width="2.2"/>`;
    }).join("")}
  </svg>`;
}

function renderDonutSvg(cats, total) {
  const R = 74, C = 2 * Math.PI * R;
  let offset = 0;
  const activeCat = state.analyticsHoverCat;
  const slices = cats.map(c => {
    const frac = total > 0 ? c.amount / total : 0;
    const len = frac * C;
    const dash = `${Math.max(0, len - (cats.length > 1 ? 2 : 0)).toFixed(2)} ${C.toFixed(2)}`;
    const o = (-offset).toFixed(2);
    offset += len;
    const dim = activeCat && activeCat !== c.id ? 0.28 : 1;
    return `<circle cx="100" cy="100" r="${R}" fill="none" stroke="${esc(c.color)}" stroke-width="${activeCat === c.id ? 26 : 22}"
      stroke-dasharray="${dash}" stroke-dashoffset="${o}" transform="rotate(-90 100 100)"
      style="opacity:${dim};cursor:pointer;transition:opacity 160ms ease,stroke-width 160ms ease"
      data-an-cat="${esc(c.id)}"/>`;
  }).join("");
  const focus = activeCat ? cats.find(c => c.id === activeCat) : null;
  return `<div class="donut-wrap">
    <svg viewBox="0 0 200 200" width="100%" height="100%" role="img" aria-label="Spending by category donut chart">
      <circle cx="100" cy="100" r="${R}" fill="none" stroke="#edf2f7" stroke-width="22"/>
      ${slices}
    </svg>
    <div class="donut-center">
      <strong class="disp-num">${fmt(focus ? focus.amount : total)}</strong>
      <span>${focus ? `${esc(focus.name)} · ${focus.pct.toFixed(1)}%` : `${cats.length} categories`}</span>
    </div>
  </div>`;
}

function renderMiniBarSvg(items, labelFn, valFn, highlightMax = true, attrFn = null, opts = {}) {
  const W = opts.width || 440, H = opts.height || 166, PL = 10, PR = 10, PT = 22, PB = 28;
  const accent = opts.color || "var(--accent-fill)";
  const muted = opts.mutedColor || "#9db8e2";
  const pw = W - PL - PR, ph = H - PT - PB;
  const vals = items.map(valFn);
  const maxVal = Math.max(1, ...vals);
  const n = Math.max(1, items.length);
  const slot = pw / n;
  const bw = Math.min(opts.maxBarW || 28, Math.max(4, slot * 0.66));
  const peakIdx = vals.indexOf(Math.max(...vals));
  return `<svg class="analytics-svg" viewBox="0 0 ${W} ${H}" role="img">
    <line x1="${PL}" y1="${PT + ph}" x2="${W - PR}" y2="${PT + ph}" stroke="var(--line)" stroke-width="1"/>
    ${items.map((it, i) => {
      const v = vals[i];
      const h = (v / maxVal) * ph;
      const x = PL + slot * i + (slot - bw) / 2;
      const y = PT + ph - h;
      const isPeak = highlightMax && v > 0 && i === peakIdx;
      const lbl = labelFn(it, i);
      const attrs = attrFn ? attrFn(it, i, v) : "";
      const tipText = it.date ? `${it.date}: ${fmt(v)}` : `${it.label || lbl}: ${fmt(v)}`;
      return `<g class="${attrs ? "chart-bar-hit" : ""}" ${attrs}>
        ${attrs ? `<rect class="bar-bg-hit" x="${(PL + slot * i).toFixed(1)}" y="${PT}" width="${slot.toFixed(1)}" height="${ph}" fill="transparent" rx="3"/>` : ""}
        <rect class="bar-fill" x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${bw.toFixed(1)}" height="${Math.max(v > 0 ? 2 : 0, h).toFixed(1)}" rx="3" fill="${isPeak ? accent : muted}">
          <title>${esc(tipText)}</title>
        </rect>
        ${isPeak ? `<text x="${(x + bw / 2).toFixed(1)}" y="${(y - 6).toFixed(1)}" text-anchor="middle" font-size="11" font-weight="600" fill="var(--accent-text)" class="num">${fmt(v)}</text>` : ""}
        ${lbl ? `<text x="${(x + bw / 2).toFixed(1)}" y="${H - 10}" text-anchor="middle" font-size="11" fill="var(--ink-3)" class="num">${esc(lbl)}</text>` : ""}
      </g>`;
    }).join("")}
  </svg>`;
}

function renderAnalytics() {
  const a = state.analytics;
  if (!a) {
    return `<div class="card onboarding"><h2>Loading analytics…</h2><p>Aggregating your ledger charts locally.</p></div>`;
  }
  const s = a.summary || {};
  const trend = a.monthly_trend || [];
  const cats = a.category_breakdown || [];
  const daily = a.daily_spend || [];
  const weekdays = a.weekday_spend || [];
  const merchants = a.top_merchants || [];
  const hasSpend = (s.effective_spend || 0) > 0 || (s.income || 0) > 0;
  const maxMerch = merchants.length ? merchants[0].amount : 1;

  return `
    <div class="analytics-toolbar">
      <div class="seg-toggle" role="group" aria-label="Analytics range">
        ${[["period", t("analytics.current_period")], ["6m", "6M"], ["12m", "12M"], ["ytd", "YTD"], ["all", "All"]].map(([k, lbl]) =>
          `<button type="button" data-an-range="${k}" class="${state.analyticsRange === k ? "active" : ""}" data-no-i18n>${esc(tr(lbl))}</button>`
        ).join("")}
      </div>
      <div style="display:flex;align-items:center;gap:14px;flex-wrap:wrap">
        <label class="switch" style="font-size:12.5px">
          <input type="checkbox" id="an-inc-trips" ${state.analyticsIncludeTrips ? "checked" : ""}>
          Include trips (${fmt(s.trip_spend || 0)})
        </label>
        <span class="tx-sub num">${esc(a.period_from)} → ${esc(a.period_to)}</span>
      </div>
    </div>

    <div class="kpi-grid-4">
      <div class="card kpi-card">
        <div class="kpi-label">Total income</div>
        <div class="kpi-val disp-num pos">${fmt(s.income || 0)}</div>
        <div class="kpi-sub">Avg ${fmt(s.avg_monthly_income || 0)}/mo</div>
      </div>
      <div class="card kpi-card">
        <div class="kpi-label">${state.analyticsIncludeTrips ? "Total spend" : "Regular spend"}</div>
        <div class="kpi-val disp-num">${fmt(s.effective_spend || 0)}</div>
        <div class="kpi-sub">Avg ${fmt(s.avg_monthly_spend || 0)}/mo</div>
      </div>
      <div class="card kpi-card">
        <div class="kpi-label">Net cashflow</div>
        <div class="kpi-val disp-num ${(s.net_cash_flow || 0) >= 0 ? "pos" : "neg"}">${fmt(s.net_cash_flow || 0, true)}</div>
        <div class="kpi-sub">${s.tx_count || 0} transactions</div>
      </div>
      <div class="card kpi-card">
        <div class="kpi-label">Savings rate</div>
        <div class="kpi-val disp-num ${(s.savings_rate_pct || 0) >= 0 ? "pos" : "neg"}">${(s.savings_rate_pct || 0).toFixed(1)}%</div>
        <div class="kpi-sub">${s.refunds > 0 ? `${fmt(s.refunds)} refunded` : `${s.active_days || 0} active days`}</div>
      </div>
    </div>

    ${!hasSpend ? `<div class="card onboarding">
      <h2>No transactions in this period</h2>
      <p>Import a CSV statement, connect your bank, or add a transaction to unlock monthly trend, category donut, daily pace, weekday rhythm, and merchant charts.</p>
      <div style="display:flex;gap:10px;justify-content:center;flex-wrap:wrap">
        <button class="ctl primary" type="button" id="an-empty-add">+ Add transaction</button>
        <button class="ctl" type="button" data-nav="accounts">Connect bank</button>
      </div>
    </div>` : `
      ${trend.length > 1 ? `<div class="card" style="margin-bottom:16px">
        <h3 style="margin-bottom:10px">
          <span>Income vs. Spend &amp; Net Cashflow</span>
          <span class="chart-legend">
            <span class="chart-legend-item"><i class="chart-swatch" style="background:#0e7c5a"></i>Income</span>
            <span class="chart-legend-item"><i class="chart-swatch" style="background:#132b52"></i>Spend</span>
            <span class="chart-legend-item"><i class="chart-swatch line" style="background:#1d4ed8"></i>Net trend</span>
          </span>
        </h3>
        <div class="analytics-hero-chart">
          ${renderMonthlyTrendSvg(trend)}
          <div class="chart-tooltip" id="an-trend-tip"></div>
        </div>
        <div class="tx-sub" style="margin-top:4px">${esc(t("analytics.current_period") === "当前周期" ? "点击任意月份柱查看交易明细。" : "Click any month bar to view transactions.")}</div>
      </div>` : ""}

      <div class="analytics-grid-mid">
        <div class="card">
          <h3><span>Spending by category</span><span class="sub">Click a category to filter</span></h3>
          ${cats.length ? `<div class="donut-layout">
            ${renderDonutSvg(cats, s.effective_spend || 0)}
            <div class="cat-legend-list">
              ${cats.slice(0, 8).map(c => `<button type="button" class="cat-legend-btn ${state.analyticsHoverCat === c.id ? "active" : ""}" data-an-cat="${esc(c.id)}">
                <div class="cat-legend-top">
                  <span><i class="cat-dot" style="background:${esc(c.color)};margin-right:7px"></i>${esc(c.name)}</span>
                  <span class="num"><strong>${fmt(c.amount)}</strong> <span class="tx-sub">${c.pct.toFixed(1)}%</span></span>
                </div>
                <div class="cat-bar" style="height:4px"><i style="width:${Math.min(100, c.pct)}%;background:${esc(c.color)}"></i></div>
              </button>`).join("")}
            </div>
          </div>` : `<p class="tx-sub">No spending recorded in this window.</p>`}
        </div>

        <div class="card">
          <h3><span>Top merchants</span><span class="sub">Click to view rows</span></h3>
          ${merchants.length ? `<div class="merchant-rank-list">
            ${merchants.map(m => `<button type="button" class="merchant-rank-btn" data-an-merchant="${esc(m.name)}">
              <div class="merchant-rank-top">
                <span class="merchant-rank-name"><i class="cat-dot" style="background:${esc(m.category_color)}"></i>${esc(m.name)}</span>
                <span class="num" style="white-space:nowrap"><strong>${fmt(m.amount)}</strong> <span class="tx-sub">${m.tx_count}×</span></span>
              </div>
              <div class="merchant-bar"><i style="width:${Math.max(4, (m.amount / maxMerch) * 100).toFixed(1)}%"></i></div>
            </button>`).join("")}
          </div>` : `<p class="tx-sub">No merchant spending yet.</p>`}
        </div>
      </div>

      <div class="card">
        <h3><span>Daily spend rhythm</span><span class="sub">Last 30 days</span></h3>
        <div class="chart-wrap">
          <div class="chart-tooltip" id="an-daily-tip"></div>
          ${renderMiniBarSvg(daily, (d, i) => (i === 0 || i === 14 || i === 29) ? d.date.slice(5) : "", d => d.spend, true, (d, _i, v) => `data-an-day="${esc(d.date)}" data-an-amt="${v}"`, { width: 820, height: 170, maxBarW: 20 })}
        </div>
      </div>
    `}
  `;
}

function renderGoals() {
  const gs = state.goalsData?.summary || { total_saved: 0, total_target: 0, monthly_pace_total: 0, goal_count: 0 };
  const goals = state.goalsData?.goals || [];
  const overallPct = gs.total_target > 0 ? Math.min(100, (gs.total_saved / gs.total_target) * 100) : 0;
  return `
    <div class="grid-3 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label">Total saved</div><div class="kpi-val disp-num pos">${fmt(gs.total_saved)}</div><div class="kpi-sub">${overallPct.toFixed(0)}% of ${fmt(gs.total_target)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Combined targets</div><div class="kpi-val disp-num">${fmt(gs.total_target)}</div><div class="kpi-sub">${gs.goal_count} active goal(s)</div></div>
      <div class="card kpi-card kpi-span-mobile"><div class="kpi-label">Monthly pace needed</div><div class="kpi-val disp-num">${fmt(gs.monthly_pace_total)}</div><div class="kpi-sub">For goals with a target date</div></div>
    </div>
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;gap:10px;flex-wrap:wrap">
      <span class="tx-sub">Sinking funds keep future purchases separate from monthly spending caps.</span>
      <button class="ctl sm primary" id="new-goal-btn" type="button">+ New savings goal</button>
    </div>
    ${goals.length ? `<div class="grid-2">
      ${goals.map(g => {
        const done = g.remaining_amount <= 0.01;
        return `<div class="card">
          <h3 style="margin-bottom:6px">
            <span><i class="cat-dot" style="background:${esc(g.color)};margin-right:8px"></i>${esc(g.name)}</span>
            <span class="tag ${done ? "ok" : ""}">${done ? "Reached ✓" : `${Math.round(g.progress_pct)}%`}</span>
          </h3>
          <div style="display:flex;justify-content:space-between;align-items:baseline;margin-bottom:8px;gap:8px;flex-wrap:wrap">
            <strong class="disp-num" style="font-size:21px">${fmt(g.current_amount)} <span class="tx-sub" style="font-size:13px;font-weight:500">/ ${fmt(g.target_amount)}</span></strong>
            ${g.suggested_monthly ? `<span class="tag">${fmt(g.suggested_monthly)}/mo${g.months_left !== null ? ` · ${g.months_left} mo` : ""}</span>` : (g.target_date ? `<span class="tx-sub">due ${esc(g.target_date)}</span>` : "")}
          </div>
          <div class="cat-bar" style="height:8px;margin-bottom:10px"><i style="width:${g.progress_pct}%;background:${esc(g.color)}"></i></div>
          ${g.note || g.target_date ? `<div class="tx-sub" style="margin-bottom:10px">${g.target_date ? `Target date: ${esc(g.target_date)}` : ""}${g.target_date && g.note ? " · " : ""}${esc(g.note || "")}</div>` : ""}
          <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:${g.entries?.length ? "10px" : "0"}">
            <button class="ctl sm primary" data-goal-dep="${g.id}" data-goal-name="${esc(g.name)}" type="button">+ Deposit</button>
            <button class="ctl sm" data-goal-wd="${g.id}" data-goal-name="${esc(g.name)}" type="button">− Withdraw</button>
            <button class="ctl sm ghost" data-goal-edit="${g.id}" type="button">Edit</button>
            <button class="ctl sm danger" data-goal-del="${g.id}" type="button" style="margin-left:auto">Delete</button>
          </div>
          ${g.entries?.length ? `<div style="border-top:1px solid var(--line-soft);padding-top:8px">
            ${g.entries.slice(0, 3).map(e => `<div class="list-row" style="padding:4px 0;font-size:12px">
              <span class="tx-sub">${esc(e.entry_date)} ${e.note ? `· ${esc(e.note)}` : ""}</span>
              <strong class="num" style="color:${e.amount >= 0 ? "var(--good)" : "var(--danger)"}">${fmt(e.amount, true)}</strong>
            </div>`).join("")}
          </div>` : ""}
        </div>`;
      }).join("")}
    </div>` : `<div class="card onboarding">
      <h2>Create your first savings goal</h2>
      <p>Set aside money every month for an emergency fund, new laptop, vacation, or down payment. Each deposit tracks progress and shows the monthly pace needed to hit your target date.</p>
      <button class="ctl primary" id="empty-goal-btn" type="button">+ New savings goal</button>
    </div>`}
  `;
}

const INV_PALETTE = [
  "#1d4ed8", "#0e7c5a", "#6366f1", "#d97706", "#0284c7",
  "#be123c", "#0f766e", "#7c3aed", "#c2410c", "#334155",
  "#059669", "#2563eb", "#9333ea", "#b45309", "#dc2626",
];

function invColorFor(idx) {
  return INV_PALETTE[idx % INV_PALETTE.length];
}

function buildInvestmentsChartSvg(data, selectedPositions, mode) {
  const dates = data.dates || [];
  const points = data.points || [];
  const cur = data.base_currency || "EUR";
  const W = 820, H = 260, padL = 62, padR = 20, padT = 18, padB = 34;
  const innerW = W - padL - padR;
  const innerH = H - padT - padB;
  if (!dates.length || !selectedPositions.length) return "";

  const isSingleDay = dates.length === 1;
  const xAt = i => isSingleDay ? padL + innerW / 2 : padL + (i / (dates.length - 1)) * innerW;

  const seriesValues = selectedPositions.map(p => points.map(pt => Number(pt.values?.[p.key] ?? 0)));
  let yMin = 0, yMax = 100;
  let plotSeries = seriesValues;

  if (mode === "stacked") {
    const stackedTop = dates.map((_, di) => seriesValues.reduce((sum, sv) => sum + Math.max(0, sv[di]), 0));
    yMax = Math.max(10, ...stackedTop) * 1.12;
    yMin = 0;
  } else if (mode === "pct") {
    plotSeries = seriesValues.map(sv => {
      const base = sv.find(v => Math.abs(v) > 0.0001) ?? 0;
      return sv.map(v => base > 0 ? ((v - base) / base) * 100 : 0);
    });
    const allP = plotSeries.flat();
    const mn = Math.min(0, ...allP);
    const mx = Math.max(0, ...allP);
    const span = Math.max(2, mx - mn);
    yMin = mn - span * 0.15;
    yMax = mx + span * 0.15;
  } else {
    const allV = seriesValues.flat();
    yMax = Math.max(10, ...allV) * 1.12;
    yMin = 0;
  }

  const yAt = v => padT + innerH - ((v - yMin) / Math.max(1e-6, yMax - yMin)) * innerH;
  const hide = isAmountsHidden();
  const fmtAxis = v => {
    if (mode === "pct") return `${v >= 0 ? "+" : ""}${v.toFixed(1)}%`;
    if (hide) return "€••";
    if (Math.abs(v) >= 1000) return `${fmt(v, false, cur).replace(/\.00$/, "")}`;
    return fmt(v, false, cur);
  };

  let gridSvg = "";
  for (let i = 0; i <= 4; i++) {
    const v = yMin + ((yMax - yMin) * i) / 4;
    const y = yAt(v);
    gridSvg += `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${W - padR}" y2="${y.toFixed(1)}" stroke="var(--line-soft)" stroke-width="1"/>`;
    gridSvg += `<text x="${padL - 8}" y="${(y + 4).toFixed(1)}" text-anchor="end" fill="var(--ink-3)" font-size="11">${esc(fmtAxis(v))}</text>`;
  }
  if (mode === "pct") {
    const zy = yAt(0);
    gridSvg += `<line x1="${padL}" y1="${zy.toFixed(1)}" x2="${W - padR}" y2="${zy.toFixed(1)}" stroke="var(--ink-3)" stroke-dasharray="4 4" stroke-width="1"/>`;
  }

  const tickStep = Math.max(1, Math.ceil(dates.length / 6));
  let xLabelsSvg = "";
  for (let i = 0; i < dates.length; i += tickStep) {
    const d = dates[i];
    const lbl = d.length >= 10 ? d.slice(5) : d;
    xLabelsSvg += `<text x="${xAt(i).toFixed(1)}" y="${H - 10}" text-anchor="middle" fill="var(--ink-3)" font-size="11">${esc(lbl)}</text>`;
  }
  if (!isSingleDay && (dates.length - 1) % tickStep !== 0) {
    const li = dates.length - 1;
    xLabelsSvg += `<text x="${xAt(li).toFixed(1)}" y="${H - 10}" text-anchor="end" fill="var(--ink-3)" font-size="11">${esc(dates[li].slice(5))}</text>`;
  }

  let bodySvg = "";
  const hoverKey = state.invHoverKey;

  if (mode === "stacked") {
    if (isSingleDay) {
      const barW = 84;
      let acc = 0;
      selectedPositions.forEach((p, si) => {
        const val = Math.max(0, seriesValues[si][0]);
        const yBottom = yAt(acc);
        const yTop = yAt(acc + val);
        acc += val;
        const dim = hoverKey && hoverKey !== p.key;
        bodySvg += `<rect x="${(xAt(0) - barW / 2).toFixed(1)}" y="${yTop.toFixed(1)}" width="${barW}" height="${Math.max(2, yBottom - yTop).toFixed(1)}" fill="${p._color}" fill-opacity="${dim ? 0.25 : 0.85}" stroke="var(--surface)" stroke-width="1.2" rx="2"/>`;
      });
    } else {
      const cumPrev = dates.map(() => 0);
      selectedPositions.forEach((p, si) => {
        const cumNext = dates.map((_, di) => cumPrev[di] + Math.max(0, seriesValues[si][di]));
        const upperPts = cumNext.map((v, di) => `${xAt(di).toFixed(1)},${yAt(v).toFixed(1)}`);
        const lowerPts = cumPrev.slice().reverse().map((v, rdi) => `${xAt(dates.length - 1 - rdi).toFixed(1)},${yAt(v).toFixed(1)}`);
        const dim = hoverKey && hoverKey !== p.key;
        bodySvg += `<polygon points="${upperPts.concat(lowerPts).join(" ")}" fill="${p._color}" fill-opacity="${dim ? 0.14 : 0.72}" stroke="${p._color}" stroke-width="${hoverKey === p.key ? 2.4 : 0.8}"/>`;
        for (let di = 0; di < dates.length; di++) cumPrev[di] = cumNext[di];
      });
      const topPts = cumPrev.map((v, di) => `${xAt(di).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
      bodySvg += `<polyline points="${topPts}" fill="none" stroke="var(--ink)" stroke-opacity="0.45" stroke-width="1.2"/>`;
    }
  } else {
    plotSeries.forEach((sv, si) => {
      const p = selectedPositions[si];
      const dim = hoverKey && hoverKey !== p.key;
      if (isSingleDay) {
        bodySvg += `<circle cx="${xAt(0).toFixed(1)}" cy="${yAt(sv[0]).toFixed(1)}" r="${dim ? 4 : 6.5}" fill="${p._color}" fill-opacity="${dim ? 0.3 : 1}" stroke="var(--surface)" stroke-width="2"/>`;
      } else {
        const pts = sv.map((v, di) => `${xAt(di).toFixed(1)},${yAt(v).toFixed(1)}`).join(" ");
        bodySvg += `<polyline points="${pts}" fill="none" stroke="${p._color}" stroke-width="${hoverKey === p.key ? 3 : 2}" stroke-opacity="${dim ? 0.2 : 1}" stroke-linejoin="round" stroke-linecap="round"/>`;
        const last = dates.length - 1;
        bodySvg += `<circle cx="${xAt(last).toFixed(1)}" cy="${yAt(sv[last]).toFixed(1)}" r="3.5" fill="${p._color}" fill-opacity="${dim ? 0.2 : 1}"/>`;
      }
    });
  }

  let hitSvg = `<line id="inv-crosshair" x1="0" y1="${padT}" x2="0" y2="${H - padB}" stroke="var(--ink-3)" stroke-dasharray="3 3" stroke-width="1" style="display:none;pointer-events:none"/>`;
  const sliceW = isSingleDay ? innerW : innerW / Math.max(1, dates.length - 1);
  dates.forEach((_, di) => {
    const cx = xAt(di);
    const sx = isSingleDay ? padL : Math.max(padL, cx - sliceW / 2);
    const sw = isSingleDay ? innerW : Math.min(W - padR - sx, sliceW);
    hitSvg += `<rect data-inv-idx="${di}" x="${sx.toFixed(1)}" y="${padT}" width="${sw.toFixed(1)}" height="${innerH}" fill="transparent" style="cursor:crosshair"/>`;
  });

  return `<svg viewBox="0 0 ${W} ${H}" class="inv-svg" style="width:100%;height:auto;display:block" role="img" aria-label="Investment trend chart">${gridSvg}${xLabelsSvg}${bodySvg}${hitSvg}</svg>`;
}

function buildGroupedInvestments(data, groupBy, accountFilter) {
  const rawPos = data.positions || [];
  const rawPoints = data.points || [];
  const filteredPos = accountFilter && accountFilter !== "all"
    ? rawPos.filter(p => (p.account_name || "Manual") === accountFilter)
    : rawPos;

  let groupedPos = [];
  let groupedPoints = [];
  if (groupBy === "position") {
    groupedPos = filteredPos.map((p, idx) => ({ ...p, _color: invColorFor(idx), _count: 1 }));
    groupedPoints = rawPoints;
  } else {
    const keyOf = p => groupBy === "account"
      ? (p.account_name || "Manual")
      : (p.asset_class || "Other");
    const buckets = new Map();
    for (const p of filteredPos) {
      const k = keyOf(p);
      if (!buckets.has(k)) {
        buckets.set(k, {
          key: `${groupBy}:${k}`,
          symbol: k,
          name: k,
          account_name: groupBy === "account" ? k : "",
          asset_class: groupBy === "class" ? k : "",
          source: p.source,
          latest_value: 0,
          cost_base: 0,
          pnl_base: 0,
          pnl_pct: 0,
          quantity: 0,
          _count: 0,
          _allExt: true,
          _rawKeys: [],
        });
      }
      const b = buckets.get(k);
      b.latest_value += Number(p.latest_value || 0);
      b.cost_base += Number(p.cost_base || 0);
      b.pnl_base += Number(p.pnl_base || 0);
      b._count += 1;
      if (p.source !== "external") b._allExt = false;
      b._rawKeys.push(p.key);
    }
    groupedPos = [...buckets.values()]
      .sort((a, b) => b.latest_value - a.latest_value)
      .map((b, idx) => ({
        ...b,
        source: b._allExt ? "external" : "native",
        pnl_pct: b.cost_base > 0.0001 ? (b.pnl_base / b.cost_base) * 100 : 0,
        _color: invColorFor(idx),
      }));
    groupedPoints = rawPoints.map(pt => {
      const vals = {};
      let tot = 0;
      for (const b of groupedPos) {
        let s = 0;
        for (const rk of b._rawKeys) s += Number(pt.values?.[rk] ?? 0);
        vals[b.key] = s;
        tot += s;
      }
      return { date: pt.date, total: tot, values: vals };
    });
  }

  const allAccounts = [...new Set(rawPos.map(p => p.account_name || "Manual"))].sort();
  return {
    allAccounts,
    series: groupedPos,
    points: groupedPoints,
    filteredTotal: filteredPos.reduce((a, p) => a + Number(p.latest_value || 0), 0),
    filteredCost: filteredPos.reduce((a, p) => a + Number(p.cost_base || 0), 0),
    filteredExtCount: filteredPos.filter(p => p.source === "external").length,
  };
}

function renderInvestments() {
  const data = state.investmentsData || { base_currency: "EUR", snapshot_days: 0, summary: {}, dates: [], positions: [], points: [] };
  const cur = data.base_currency || "EUR";
  const rawPos = data.positions || [];

  if (!rawPos.length) {
    return `
      <div class="card">
        <div class="guide-box" data-no-i18n>
          <strong>${esc(t("inv.empty_title"))}</strong>
          <p class="tx-sub" style="margin:4px 0 0">${esc(t("inv.empty_desc"))}</p>
        </div>
      </div>`;
  }

  const groupBy = state.invGroupBy || "position";
  if (!state.invSelectedByMode) state.invSelectedByMode = { position: null, account: null, class: null };
  const acctFilter = state.invAccountFilter || "all";
  const { allAccounts, series: allPos, points: chartPoints, filteredTotal, filteredCost, filteredExtCount } =
    buildGroupedInvestments(data, groupBy, acctFilter);
  if (acctFilter !== "all" && !allAccounts.includes(acctFilter)) {
    state.invAccountFilter = "all";
  }

  let selSet = state.invSelectedByMode[groupBy];
  if (!selSet) {
    selSet = new Set(allPos.map(p => p.key));
    state.invSelectedByMode[groupBy] = selSet;
  } else {
    const valid = new Set(allPos.map(p => p.key));
    const pruned = new Set([...selSet].filter(k => valid.has(k)));
    selSet = pruned;
    state.invSelectedByMode[groupBy] = selSet;
  }

  const selectedPos = allPos.filter(p => selSet.has(p.key));
  const chartData = { ...data, points: chartPoints };
  const selTotal = selectedPos.reduce((acc, p) => acc + Number(p.latest_value || 0), 0);
  const pnlPos = filteredTotal - filteredCost;
  const noCost = (state.wealth?.positions || []).filter(p => p.avg_cost === 0).length;
  const pnlPct = filteredCost > 0.0001 ? (pnlPos / filteredCost) * 100 : 0;

  const ranges = [["1w", "1W"], ["1m", "1M"], ["3m", "3M"], ["6m", "6M"], ["ytd", "YTD"], ["1y", "1Y"], ["all", "All"]];
  const modes = [["stacked", t("inv.mode_stacked")], ["line", t("inv.mode_line")], ["pct", t("inv.mode_pct")]];
  const groups = [["position", t("inv.group_pos")], ["account", t("inv.group_acct")], ["class", t("inv.group_class")]];

  return `
    <div class="grid-3" style="grid-template-columns:repeat(auto-fit,minmax(190px,1fr));margin-bottom:14px" data-no-i18n>
      <div class="card kpi-card">
        <div class="tx-sub">${esc(t("inv.total_value"))}</div>
        <div class="kpi num">${fmt(filteredTotal, false, cur)}</div>
        <div class="tx-sub">${esc(t("inv.snap_badge", { n: data.snapshot_days || 1 }))}</div>
      </div>
      <div class="card kpi-card">
        <div class="tx-sub">${esc(t("inv.selected_total"))}</div>
        <div class="kpi num">${fmt(selTotal, false, cur)}</div>
        <div class="tx-sub">${esc(t("inv.selected_count", { sel: selectedPos.length, total: allPos.length }))}</div>
      </div>
      <div class="card kpi-card">
        <div class="tx-sub">${esc(t("inv.cost_basis"))}</div>
        <div class="kpi num">${fmt(filteredCost, false, cur)}</div>
        <div class="tx-sub">${filteredExtCount > 0 ? `+${filteredExtCount} ${esc(t("inv.external_tag"))}` : esc(tr("native"))}</div>
        ${noCost ? `<div class="tx-sub">${esc(t("broker.no_cost_total", { n: noCost }))}</div>` : ""}
      </div>
      <div class="card kpi-card">
        <div class="tx-sub">${esc(t("inv.unrealized_pnl"))}</div>
        <div class="kpi num ${pnlPos >= 0 ? "good" : "bad"}">${pnlPos >= 0 ? "+" : ""}${fmt(pnlPos, false, cur)}</div>
        <div class="tx-sub num ${pnlPct >= 0 ? "good" : "bad"}">${pnlPct >= 0 ? "+" : ""}${pnlPct.toFixed(2)}%</div>
      </div>
    </div>

    <div class="card" style="margin-bottom:14px" data-no-i18n>
      <div class="card-head" style="gap:10px;flex-wrap:wrap">
        <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
          <div class="seg" role="group" aria-label="Chart mode">
            ${modes.map(([m, lbl]) => `<button type="button" data-inv-mode="${m}" class="${state.invMode === m ? "active" : ""}">${esc(lbl)}</button>`).join("")}
          </div>
          <div class="seg" role="group" aria-label="Group by">
            ${groups.map(([g, lbl]) => `<button type="button" data-inv-group="${g}" class="${groupBy === g ? "active" : ""}">${esc(lbl)}</button>`).join("")}
          </div>
        </div>
        <div class="seg" role="group" aria-label="Time range">
          ${ranges.map(([r, lbl]) => `<button type="button" data-inv-range="${r}" class="${state.invRange === r ? "active" : ""}">${esc(tr(lbl))}</button>`).join("")}
        </div>
      </div>
      ${allAccounts.length > 1 ? `<div style="display:flex;gap:6px;flex-wrap:wrap;margin:2px 0 8px">
        <button type="button" class="ctl sm ${state.invAccountFilter === "all" ? "primary" : "ghost"}" data-inv-acct="all">${esc(t("inv.all_accounts"))}</button>
        ${allAccounts.map(ac => `<button type="button" class="ctl sm ${state.invAccountFilter === ac ? "primary" : "ghost"}" data-inv-acct="${esc(ac)}">${esc(ac)}</button>`).join("")}
      </div>` : ""}
      <div class="chart-wrap" id="inv-chart-wrap" style="position:relative;margin-top:8px">
        ${selectedPos.length
          ? `${buildInvestmentsChartSvg(chartData, selectedPos, state.invMode)}<div class="chart-tip" id="inv-chart-tip" hidden></div>`
          : `<div class="guide-box" style="margin:12px 0">${esc(t("inv.none_selected"))}</div>`}
      </div>
      <div class="tx-sub" style="margin-top:8px">${esc(t("inv.snap_tip"))}</div>
    </div>

    <div class="card" data-no-i18n>
      <div class="card-head" style="gap:10px;flex-wrap:wrap">
        <div>
          <h2>${esc(t("inv.checklist_title"))}</h2>
          <p class="tx-sub" style="margin:2px 0 0">${esc(t("inv.selected_count", { sel: selectedPos.length, total: allPos.length }))}</p>
        </div>
        <div style="display:flex;gap:8px">
          <button type="button" class="ctl sm" id="inv-sel-all">${esc(t("inv.select_all"))}</button>
          <button type="button" class="ctl sm ghost" id="inv-sel-none">${esc(t("inv.clear_all"))}</button>
        </div>
      </div>
      <div class="stack" style="gap:2px">
        ${allPos.map(p => {
          const checked = selSet.has(p.key);
          const pPnl = Number(p.pnl_base || 0);
          const pPct = Number(p.pnl_pct || 0);
          const label = groupBy === "position" ? (p.symbol || p.name) : p.name;
          const subLine = groupBy === "position"
            ? `${esc(p.name)}${p.quantity && p.quantity !== 1 ? ` · ${tr(`${fmtQty(p.quantity)} sh`)}` : ""}`
            : esc(t("inv.n_holdings", { n: p._count || 1 }));
          return `<label class="list-row" data-inv-row="${esc(p.key)}" style="cursor:pointer;gap:12px;align-items:center;${checked ? "" : "opacity:0.55"}">
            <input type="checkbox" data-inv-check="${esc(p.key)}" ${checked ? "checked" : ""}>
            <span style="width:10px;height:10px;border-radius:50%;background:${p._color};flex:0 0 auto"></span>
            <div style="flex:1;min-width:160px">
              <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                <strong>${esc(label)}</strong>
                ${p.source === "external" ? `<span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)">${esc(t("inv.external_tag"))}</span>` : ""}
                ${groupBy === "position" ? `<span class="tx-sub">${esc(p.account_name || p.asset_class)}</span>` : ""}
              </div>
              <div class="tx-sub">${subLine}</div>
            </div>
            <div style="text-align:right">
              <strong class="num">${fmt(p.latest_value || 0, false, cur)}</strong>
              <div class="tx-sub num ${pPnl >= 0 ? "good" : "bad"}">${pPnl >= 0 ? "+" : ""}${pPct.toFixed(2)}%</div>
            </div>
          </label>`;
        }).join("")}
      </div>
    </div>
  `;
}

function renderWealth() {
  const w = state.wealth;
  const g = w.gross_assets || 1;
  const colors = { Cash: "var(--fixed)", ETF: "var(--accent)", Stock: "#3b82f6", Crypto: "var(--crypto)" };
  const missingFx = w.missing_fx_currencies || [];
  const fxBanner = missingFx.length
    ? `<div class="banner warn u-mb-18" style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap">
        <span>Missing FX rate for <strong>${esc(missingFx.join(", "))} → ${esc(w.base_currency)}</strong> (currently using 1:1 fallback). Refresh ECB FX rates for accurate totals.</span>
        <button class="ctl sm primary" id="wealth-sync-fx-btn" type="button">Refresh FX rates</button>
      </div>`
    : "";
  return `
    ${fxBanner}
    <div class="grid-4 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label">Net worth (Assets − Debt)</div><div class="kpi-val disp-num">${fmt(w.net_worth)}</div><div class="kpi-sub">Base: ${esc(w.base_currency)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Gross assets</div><div class="kpi-val disp-num">${fmt(w.gross_assets)}</div><div class="kpi-sub">${w.cash_accounts.length} cash · ${w.positions.length} holdings</div></div>
      <div class="card kpi-card"><div class="kpi-label">Liabilities</div><div class="kpi-val disp-num neg">−${fmt(w.liability_total)}</div><div class="kpi-sub">${w.liabilities.length} tracked item(s)</div></div>
      <div class="card kpi-card"><div class="kpi-label">Unrealized P&amp;L</div><div class="kpi-val disp-num ${w.unrealized_pnl >= 0 ? "pos" : "neg"}">${fmt(w.unrealized_pnl, true)}</div><div class="kpi-sub">${w.unrealized_pnl_pct >= 0 ? "+" : ""}${w.unrealized_pnl_pct.toFixed(1)}% vs cost</div></div>
    </div>
    <div class="card u-mb-18">
      <h3><span>Net worth by asset class &amp; liabilities</span>
        <span class="u-row-wrap">
          <span class="seg-toggle">
            <button type="button" data-wmode="value" class="${state.wealthChartMode === "value" ? "active" : ""}">€ Stacked</button>
            <button type="button" data-wmode="pct" class="${state.wealthChartMode === "pct" ? "active" : ""}">% Share</button>
          </span>
          <button class="ctl sm" id="take-snap-btn" type="button">Record snapshot</button>
        </span>
      </h3>
      ${renderStackedSvg(w.history)}
    </div>
    <div class="grid-2">
      <div class="card">
        <h3>
          <span data-no-i18n>${esc(t("alloc.title"))} <span class="sub" style="color:${Math.abs(w.target_sum - 100) > 0.1 ? "var(--warn)" : "var(--ink-3)"}">${esc(t("alloc.sum", { pct: Math.round(w.target_sum) }))}</span></span>
          <button class="ctl sm" id="btn-add-asset-class" type="button" data-no-i18n>${esc(t("alloc.add_class"))}</button>
        </h3>
        <div class="alloc-bar">${w.allocation_drift.map(a => `<i style="width:${(a.actual_value / g) * 100}%;background:${esc(a.color || colors[a.asset_class] || "#2563eb")}"></i>`).join("")}</div>
        ${w.allocation_drift.map(a => {
          const over = a.drift_pct > 3, under = a.drift_pct < -3;
          const col = a.color || colors[a.asset_class] || "#2563eb";
          return `<div class="list-row">
            <div><strong><i class="sw" style="background:${esc(col)};margin-right:6px"></i>${esc(a.asset_class)}</strong><div class="tx-sub num">${a.actual_pct.toFixed(1)}% · ${fmt(a.actual_value)}</div></div>
            <div style="display:flex;align-items:center;gap:8px">
              <label class="tx-sub" data-no-i18n>${esc(t("alloc.target"))} <input class="input num" style="width:58px;min-width:0;height:28px;padding:0 6px" type="number" min="0" max="100" value="${a.target_pct}" data-tgt="${esc(a.asset_class)}">%</label>
              <span class="tag ${over ? "bad" : under ? "warn" : "ok"}" style="min-width:110px;justify-content:center" data-no-i18n>${Math.abs(a.drift_pct) < 1 ? esc(t("alloc.on_target")) : esc(t(a.rebalance_amount > 0 ? "alloc.buy" : "alloc.trim", { amt: fmt(Math.abs(a.rebalance_amount)) }))}</span>
              ${!a.is_system ? `<button type="button" class="icon-btn" data-del-aclass="${esc(a.asset_class)}" aria-label="Delete ${esc(a.asset_class)}" style="font-size:15px">×</button>` : ""}
            </div>
          </div>`;
        }).join("")}
      </div>
      <div class="card">
        <h3>Top holdings <button class="text-link" data-nav="holdings" type="button">Manage all →</button></h3>
        ${w.positions.slice().sort((a, b) => b.value_base - a.value_base).slice(0, 5).map(p => `<div class="list-row">
          <div><strong>${esc(p.symbol)}</strong> <span class="tag">${esc(p.asset_class)}</span>${p.source === "external" ? ` <span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)" title="${esc(p.source_label || "External AI")}">external</span>` : ""}<div class="tx-sub">${esc(tr(`${fmtQty(p.quantity)} sh`))} · ${esc(p.account_name)}</div></div>
          <div style="text-align:right"><strong class="num">${fmt(p.value_base, false, w.base_currency)}</strong>${p.currency && p.currency !== w.base_currency ? `<div class="tx-sub num">${fmt(p.market_value_orig, false, p.currency)}</div>` : ""}${p.avg_cost > 0 ? `<div class="tx-sub num" style="color:${p.unrealized_pnl_base >= 0 ? "var(--good)" : "var(--danger)"}">${p.unrealized_pnl_pct >= 0 ? "+" : ""}${p.unrealized_pnl_pct.toFixed(1)}%</div>` : ""}</div>
        </div>`).join("") || `<p class="tx-sub">No holdings yet. Add positions under Holdings.</p>`}
      </div>
    </div>
  `;
}

function renderHoldings() {
  const q = state.holdSearch.trim().toLowerCase();
  const list = state.wealth.positions.filter(p => {
    if (state.holdFilter !== "all" && p.asset_class !== state.holdFilter) return false;
    if (q && !(p.symbol + " " + p.name + " " + p.account_name).toLowerCase().includes(q)) return false;
    return true;
  });
  if (state.holdSort === "value") list.sort((a, b) => b.value_base - a.value_base);
  else if (state.holdSort === "pnl") list.sort((a, b) => b.unrealized_pnl_base - a.unrealized_pnl_base);
  else list.sort((a, b) => b.unrealized_pnl_pct - a.unrealized_pnl_pct);

  const baseCur = state.wealth.base_currency || "EUR";
  const fxPairsUsed = [...new Map(
    list
      .filter(p => p.currency && p.currency !== baseCur && p.fx_rate_used)
      .map(p => [p.currency, p])
  ).values()];
  const fxHintHtml = fxPairsUsed.length
    ? `<div class="tx-sub num" style="margin:0 0 10px">${fxPairsUsed.map(p => p.fx_missing
        ? `<span style="color:var(--warn)">⚠ Missing ${esc(p.currency)}→${esc(baseCur)} FX rate (using 1:1)</span>`
        : `FX: 1 ${esc(p.currency)} = ${Number(p.fx_rate_used).toFixed(2)} ${esc(baseCur)}`).join(" · ")}</div>`
    : "";
  const allClasses = [...new Set([
    ...(state.wealth.asset_classes || []).filter(c => c.name.toLowerCase() !== "cash").map(c => c.name),
    ...state.wealth.positions.map(p => p.asset_class).filter(Boolean),
  ])];
  return `
    <div class="search-row">
      <div class="tabs" style="margin:0">
        ${[["all", "All"], ...allClasses.map(c => [c, c])].map(([id, lbl]) => `<button type="button" class="tab ${state.holdFilter === id ? "active" : ""}" data-hf="${esc(id)}" data-no-i18n>${esc(tr(lbl))}</button>`).join("")}
      </div>
      <div class="u-row-wrap">
        <input class="input" id="hold-search" placeholder="Search symbol or name..." value="${esc(state.holdSearch)}">
        <select class="select" id="hold-sort">
          <option value="value" ${state.holdSort === "value" ? "selected" : ""}>Sort: Value</option>
          <option value="pnl" ${state.holdSort === "pnl" ? "selected" : ""}>Sort: P&amp;L (${esc(baseCur)})</option>
          <option value="pct" ${state.holdSort === "pct" ? "selected" : ""}>Sort: Return (%)</option>
        </select>
        <button class="ctl primary" id="add-pos-btn" type="button">+ Add position</button>
      </div>
    </div>
    ${fxHintHtml}
    <div class="card hold-list-card" style="padding:8px 20px">
      ${list.length ? `<div class="table-wrap"><table class="mobile-hold-table">
        <thead><tr><th>Instrument</th><th>Class / Broker</th><th class="r">Qty</th><th class="r">Avg → Price</th><th class="r">Value (${esc(baseCur)})</th><th class="r">P&amp;L</th><th class="r">Weight</th><th class="r"></th></tr></thead>
        <tbody>${list.map(p => `<tr>
          <td class="col-sym"><div class="tx-name">${esc(p.symbol)}</div><div class="tx-sub">${esc(p.name)}</div></td>
          <td class="col-cls">${p.source === "external" ? `<span class="tag">${esc(p.asset_class)}</span> <span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)" title="${esc(p.source_label || "External AI")}">external</span>` : `<button type="button" class="tag" style="border:0;cursor:pointer" data-edit-pos-cls="${p.id}" data-pos-sym="${esc(p.symbol)}" data-pos-cur="${esc(p.asset_class)}" title="${esc(t("alloc.change_class"))}">${esc(tr(p.asset_class))} ▾</button>`}<div class="tx-sub">${esc(p.account_name)}</div></td>
          <td class="r num col-qty">${fmtQty(p.quantity)}</td>
          <td class="r num col-px"><div>${fmt(p.current_price, false, p.currency)}</div>${p.avg_cost > 0 ? `<div class="tx-sub">avg ${fmt(p.avg_cost, false, p.currency)}</div>` : ""}${CSV_BROKERS.includes(p.account_name) ? `<div class="tx-sub" data-no-i18n>${esc(t("hcsv.price_tag"))}</div>` : ""}</td>
          <td class="r num col-val"><strong>${fmt(p.value_base, false, baseCur)}</strong>${p.currency && p.currency !== baseCur ? `<div class="tx-sub num">${fmt(p.market_value_orig, false, p.currency)}${p.fx_missing ? " ⚠" : ""}</div>` : ""}</td>
          ${p.avg_cost > 0 ? `<td class="r num col-pnl" style="color:${p.unrealized_pnl_base >= 0 ? "var(--good)" : "var(--danger)"};font-weight:600">${fmt(p.unrealized_pnl_base, true)}<div class="tx-sub" style="color:inherit">${p.unrealized_pnl_pct >= 0 ? "+" : ""}${p.unrealized_pnl_pct.toFixed(1)}%</div></td>` : `<td class="r col-pnl"><span class="tx-sub" data-no-i18n title="${esc(t("broker.no_cost"))}">–</span></td>`}
          <td class="r num col-wt" style="white-space:nowrap"><span class="weight-bar"><i style="width:${Math.min(100, p.weight_pct * 2.5)}%"></i></span>${p.weight_pct.toFixed(1)}%</td>
          <td class="r col-del">${p.source === "external" ? `<span class="tx-sub" style="font-size:11px" title="Manage via Settings → MCP">MCP</span>` : `<button class="icon-btn" data-del-pos="${p.id}" type="button" aria-label="Remove ${esc(p.symbol)}" style="font-size:16px">×</button>`}</td>
        </tr>`).join("")}</tbody>
      </table></div>` : `<p class="tx-sub" style="padding:20px 0">No holdings yet. Click "+ Add position" to track ETFs, stocks, or crypto.</p>`}
    </div>
  `;
}

function renderWealthAccounts() {
  const w = state.wealth;
  const atBank = w.cash_accounts.filter(c => !c.is_broker);
  const atBroker = w.cash_accounts.filter(c => c.is_broker);
  // One group needs no heading: its rows already say it all.
  const groupHead = (label, total) => atBroker.length ? `<div class="list-row" data-no-i18n><span class="tx-sub">${esc(label)}</span><span class="tx-sub num">${fmt(total)}</span></div>` : "";
  const row = c => `<div class="list-row"><div><strong>${esc(c.account_name)}</strong>${c.source === "external" ? ` <span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)" title="${esc(c.source_label || "External AI")}">external</span>` : ""}<div class="tx-sub">${esc(c.snapshot_date)} · ${esc(c.currency)}${c.source === "external" && c.source_label ? ` · ${esc(c.source_label)}` : ""}</div></div><strong class="num">${fmt(c.balance_base)}</strong></div>`;
  return `
    <div class="grid-2 u-mb-18">
      <div class="card">
        <h3>Cash accounts <button class="ctl sm primary" id="add-cash-btn" type="button">+ Add cash snapshot</button></h3>
        ${atBank.length ? groupHead(t("wealth.cash_bank"), w.cash_total - w.broker_cash_total) + atBank.map(row).join("") : ""}
        ${atBroker.length ? groupHead(t("wealth.cash_broker"), w.broker_cash_total) + atBroker.map(row).join("") : ""}
        ${w.cash_accounts.length ? "" : `<p class="tx-sub">No cash snapshots yet.</p>`}
      </div>
      <div class="card">
        <h3>Liabilities &amp; debt <button class="ctl sm danger" id="add-debt-btn" type="button">+ Add liability</button></h3>
        ${w.liabilities.map(l => `<div class="list-row">
          <div><strong>${esc(l.name)}</strong>${l.source === "external" ? ` <span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)" title="${esc(l.source_label || "External AI")}">external</span>` : ""}<div class="tx-sub">${esc(tr(l.liability_type))}${l.source === "external" && l.source_label ? ` · ${esc(l.source_label)}` : ` · ${tr(`${l.apr}% APR`)} · ${tr(`${fmt(l.monthly_payment)}/mo`)}`}</div></div>
          <div style="display:flex;align-items:center;gap:8px"><strong class="num" style="color:var(--danger)">−${fmt(l.balance_base)}</strong>${l.source === "external" ? `<span class="tx-sub" style="font-size:11px" title="Manage via Settings → MCP">MCP</span>` : `<button class="icon-btn" data-del-debt="${l.id}" type="button" style="font-size:16px">×</button>`}</div>
        </div>`).join("") || `<p class="tx-sub">No liabilities tracked.</p>`}
      </div>
    </div>
    <div class="card">
      <h3>FX rates <button class="ctl sm" id="sync-ecb-btn" type="button">Sync ECB daily rates</button></h3>
      <form class="inline-form" id="fx-form">
        <input name="from" placeholder="Currency (e.g. USD)" maxlength="3" required style="width:150px">
        <input name="rate" type="number" step="0.0001" placeholder="Rate to EUR" required style="width:140px">
        <button class="ctl sm primary" type="submit">Save rate</button>
      </form>
      <div class="grid-3">
        ${w.fx_rates.map(r => `<div class="list-row" style="border-bottom:0"><strong>${esc(r.from_currency)} / ${esc(r.to_currency)}</strong><span class="num">${r.rate.toFixed(2)} <span class="tx-sub">${esc(r.source)}</span></span></div>`).join("") || `<p class="tx-sub">No FX rates stored yet. Click "Sync ECB daily rates" or add manually.</p>`}
      </div>
    </div>
  `;
}

function renderReceivables() {
  const data = state.receivablesData || { receivables: [], by_person: [], summary: { open_total: 0, repaid_total: 0, open_count: 0, repaid_count: 0, people_count: 0 } };
  const s = data.summary || {};
  const list = (data.receivables || []).filter(r => state.recFilter === "all" || r.status === state.recFilter);
  const people = data.by_person || [];
  return `
    <div class="banner" data-no-i18n>${esc(t("rec.banner"))}</div>
    <div class="grid-3 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label" data-no-i18n>${esc(t("rec.open_total"))}</div><div class="kpi-val disp-num">${fmt(s.open_total || 0)}</div><div class="kpi-sub">${s.open_count || 0}</div></div>
      <div class="card kpi-card"><div class="kpi-label" data-no-i18n>${esc(t("rec.repaid_total"))}</div><div class="kpi-val disp-num pos">${fmt(s.repaid_total || 0)}</div><div class="kpi-sub">${s.repaid_count || 0}</div></div>
      <div class="card kpi-card"><div class="kpi-label" data-no-i18n>${esc(t("rec.people"))}</div><div class="kpi-val disp-num">${s.people_count || 0}</div></div>
    </div>

    ${people.length ? `<div class="card u-mb-18">
      <h3 data-no-i18n>${esc(t("rec.by_person"))}</h3>
      <div class="grid-3 u-gap-10">
        ${people.map(p => `<div class="list-row" style="border:1px solid var(--line-soft);border-radius:9px;padding:10px 12px;background:var(--bg)">
          <div><strong>${esc(p.name)}</strong><div class="tx-sub">${p.open_count} open · ${p.repaid_count} repaid</div></div>
          <strong class="num" style="color:${p.open_base > 0 ? "var(--warn)" : "var(--good)"}">${fmt(p.open_base)}</strong>
        </div>`).join("")}
      </div>
    </div>` : ""}

    <div class="search-row">
      <div class="tabs" style="margin:0" data-no-i18n>
        <button type="button" class="tab ${state.recFilter === "open" ? "active" : ""}" data-recf="open">${esc(t("rec.filter_open"))} (${s.open_count || 0})</button>
        <button type="button" class="tab ${state.recFilter === "repaid" ? "active" : ""}" data-recf="repaid">${esc(t("rec.filter_repaid"))} (${s.repaid_count || 0})</button>
        <button type="button" class="tab ${state.recFilter === "all" ? "active" : ""}" data-recf="all">${esc(t("rec.filter_all"))}</button>
      </div>
      <button class="ctl primary" id="add-rec-btn" type="button" data-no-i18n>${esc(t("rec.add_btn"))}</button>
    </div>

    <div class="card" style="padding:8px 20px">
      ${list.length ? list.map(r => `
        <div class="list-row" style="gap:12px;flex-wrap:wrap;align-items:center">
          <div style="flex:1;min-width:220px">
            <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
              <strong>${esc(r.borrower_name)}</strong>
              <span class="tag ${r.status === "repaid" ? "ok" : "warn"}" data-no-i18n>${esc(t(r.status === "repaid" ? "rec.status_repaid" : "rec.status_open"))}</span>
              ${r.source_transaction_id
                ? `<button type="button" class="text-link" data-jump-tx="${r.source_transaction_id}" style="font-size:12px" data-no-i18n>${esc(t("rec.from_split"))} · ${esc(r.source_tx_date || "")} ${esc(r.source_tx_merchant || "")} →</button>`
                : `<span class="tag" data-no-i18n>${esc(t("rec.standalone"))}</span>`}
            </div>
            <div class="tx-sub">${esc(r.lent_date)}${r.note ? ` · ${esc(r.note)}` : ""}</div>
            ${r.status === "repaid" ? `<div class="tx-sub" style="margin-top:3px;color:var(--good)">
              ${r.repaid_transaction_id
                ? `<button type="button" class="text-link" data-jump-tx="${r.repaid_transaction_id}" style="font-size:12px;color:var(--good)" data-no-i18n>✓ ${esc(t("rec.view_repay"))} (${esc(r.repaid_tx_date || "")} · ${fmt(r.repaid_tx_amount || r.amount, true, r.repaid_tx_currency || r.currency)}) →</button>`
                : `<span data-no-i18n>✓ ${esc(t("rec.manual_repaid"))} · ${esc(r.repaid_at || "")}${r.repaid_note ? ` · ${esc(r.repaid_note)}` : ""}</span>`}
            </div>` : ""}
          </div>
          <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
            <strong class="num" style="font-size:15px">${fmt(r.amount, false, r.currency)}</strong>
            ${r.status === "open"
              ? `<button class="ctl sm primary" type="button" data-repay-rec="${r.id}" data-no-i18n>${esc(t("rec.mark_repaid"))}</button>`
              : `<button class="ctl sm ghost" type="button" data-reopen-rec="${r.id}" data-no-i18n>${esc(t("rec.reopen"))}</button>`}
            ${!r.source_split_id ? `<button class="icon-btn" type="button" data-del-rec="${r.id}" style="font-size:16px" aria-label="Delete">×</button>` : ""}
          </div>
        </div>
      `).join("") : `<p class="tx-sub" style="padding:20px 0" data-no-i18n>${esc(t("rec.empty"))}</p>`}
    </div>
  `;
}

function renderTaxStatements() {
  const t = state.tax;
  return `
    <div class="banner">${esc(t.disclaimer)}</div>
    <div class="grid-4 kpi-grid u-mb-18">
      <div class="card kpi-card"><div class="kpi-label">${t.year} Realized Gains</div><div class="kpi-val disp-num ${t.realized_gain_loss >= 0 ? "pos" : "neg"}">${fmt(t.realized_gain_loss, true)}</div><div class="kpi-sub">${esc(t.method)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Gross Dividends</div><div class="kpi-val disp-num">${fmt(t.gross_dividends)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Withholding Tax</div><div class="kpi-val disp-num">${fmt(t.withholding_tax)}</div></div>
      <div class="card kpi-card"><div class="kpi-label">Year-End Net Worth</div><div class="kpi-val disp-num">${fmt(t.year_end_net_worth)}</div><div class="kpi-sub">Gross ${fmt(t.year_end_gross_assets)} − Debt ${fmt(t.year_end_liabilities)}</div></div>
    </div>
    <div class="card">
      <h3>Investment Events &amp; Realized Sales <span style="display:flex;gap:8px"><input id="tax-year-input" class="input num" type="number" value="${t.year}" style="width:92px;min-width:0;height:30px"><button class="ctl sm primary" id="add-inv-ev-btn" type="button">+ Log trade / dividend</button></span></h3>
      ${t.realized_sales.length ? `<div class="table-wrap"><table><thead><tr><th>Date</th><th>Broker</th><th>Symbol</th><th class="r">Qty</th><th class="r">Proceeds</th><th class="r">Gain / Loss</th></tr></thead><tbody>
        ${t.realized_sales.map(s => `<tr><td class="num tx-sub">${esc(s.sale_date)}</td><td>${esc(s.broker)}</td><td><strong>${esc(s.symbol)}</strong></td><td class="r num">${fmtQty(s.quantity)}</td><td class="r num">${fmt(s.proceeds_base)}</td><td class="r num" style="color:${s.gain_loss_base >= 0 ? "var(--good)" : "var(--danger)"};font-weight:600">${fmt(s.gain_loss_base, true)}</td></tr>`).join("")}
      </tbody></table></div>` : `<p class="tx-sub">No realized sales logged for ${t.year}. Log buy/sell/dividend events to compute FIFO gains on trade-date FX.</p>`}
    </div>
  `;
}

/* ================= Settings ================= */
function renderAccounts() {
  const eb = state.integrations?.enable_banking || {};
  const runs = state.integrations?.recent_syncs || [];
  const pendingAccts = state.pendingBankAccounts?.pending || [];
  const localAccts = state.pendingBankAccounts?.local_accounts || [];
  const activeConns = [];
  if (eb.configured) activeConns.push({ id: "eb", title: "Enable Banking", sub: `Bank sync · ${eb.active_sessions || 0} active session(s)`, badge: "Connected" });
  for (const [id, b] of Object.entries(BROKERS)) {
    const c = state.integrations?.[id] || {};
    if (c.configured) activeConns.push({ id, title: b.title, sub: `${tr("Read-only")} · ${tr(c.environment || "real")}`, badge: "Connected" });
  }

  return `
    <div class="settings-col">
      ${pendingAccts.length ? `<div class="settings-sheet" style="background:var(--trip-soft)">
        <div class="settings-head">
          <h2>Confirm bank accounts (${pendingAccts.length})</h2>
          <p class="tx-sub">Match each discovered bank account to an existing account so nothing gets duplicated.</p>
        </div>
        <form id="eb-mapping-form" class="stack u-gap-10">
          ${pendingAccts.map(p => `<div class="list-row" style="gap:10px;align-items:center;flex-wrap:wrap">
            <div style="flex:1;min-width:200px">
              <strong>${esc(p.aspsp_name || "Bank")} · ${esc(p.account_name)}</strong>
              <div class="tx-sub">${esc(p.currency)} ${p.iban_masked ? `· ${esc(p.iban_masked)}` : ""} ${p.match_reason ? `· <span class="tag ok">Suggested: ${esc(p.match_reason)}</span>` : ""}</div>
            </div>
            <select class="select" data-map-uid="${esc(p.external_uid)}" style="min-width:240px">
              ${localAccts.map(la => `<option value="link:${esc(la.id)}" ${p.suggested_account_id === la.id ? "selected" : ""}>Link to existing: ${esc(la.name)} (${esc(la.currency)})</option>`).join("")}
              <option value="create" ${p.suggested_account_id ? "" : "selected"}>Create new account: ${esc(p.account_name)}</option>
              <option value="skip">Skip (do not sync)</option>
            </select>
          </div>`).join("")}
          <div style="display:flex;justify-content:flex-end;margin-top:4px">
            <button class="ctl sm primary" type="submit">Confirm &amp; sync</button>
          </div>
        </form>
      </div>` : ""}

      <div class="settings-sheet">
        <div class="settings-head" style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap">
          <div>
            <h2>Connected services</h2>
            <p class="tx-sub">Add a bank, broker, or import a CSV statement whenever you need one.</p>
          </div>
          <div class="u-row-wrap">
            <button class="ctl primary" type="button" id="btn-link-bank">Link bank account</button>
            <button class="ctl" type="button" id="btn-add-connection">+ Add connection</button>
          </div>
        </div>

        ${activeConns.length ? activeConns.map(c => `<div class="list-row" style="gap:10px;flex-wrap:wrap">
          <div>
            <strong>${esc(c.title)} <span class="tag ok" style="margin-left:6px">${esc(c.badge)}</span></strong>
            <div class="tx-sub">${esc(c.sub)}</div>
          </div>
          <div class="u-row-wrap">
            ${c.id === "eb" ? `<button class="ctl sm" id="eb-paste-code-btn" type="button">Paste code</button><button class="ctl sm" id="eb-sync-btn" type="button">Sync</button><button class="ctl sm ghost" id="btn-edit-eb" type="button">Edit</button>` : ""}
            ${BROKERS[c.id] ? `<button class="ctl sm" data-broker-sync="${c.id}" type="button">Sync</button><button class="ctl sm ghost" data-broker-edit="${c.id}" type="button">Edit</button>` : ""}
          </div>
        </div>`).join("") : `
          <div class="guide-box">
            <strong>No bank or broker linked yet</strong>
            <p class="tx-sub" style="margin:3px 0 0">Start with <strong>Link bank account</strong>. For a broker, cash, or a CSV file, use <strong>+ Add connection</strong>.</p>
          </div>
        `}
      </div>

      ${state.accountsList.length ? `<div class="settings-sheet">
        <div class="settings-head">
          <h2 data-no-i18n>${esc(t("conn.your_accounts", { n: state.accountsList.length }))}</h2>
          <p class="tx-sub" data-no-i18n>${esc(t("conn.your_accounts_sub"))}</p>
        </div>
        ${state.accountsList.map(a => `<div class="list-row" style="gap:8px;flex-wrap:wrap">
          <div style="display:flex;align-items:center;gap:8px;flex:1;min-width:170px">
            <input class="input" data-acct-name="${esc(a.id)}" value="${esc(a.name)}" style="height:32px;padding:0 10px;flex:1;min-width:110px">
            <span class="tag ${!a.is_active || a.sync_paused ? "warn" : ""}" data-no-i18n>${esc(tr(a.provider))}${!a.is_active ? ` · ${tr("archived")}` : (a.sync_paused ? ` · ${t("conn.sync_paused_tag")}` : "")}</span>
          </div>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            <button class="ctl sm" data-acct-save="${esc(a.id)}" type="button">Save</button>
            ${a.provider === "enablebanking" && a.is_active && !a.sync_paused ? `<button class="ctl sm" data-acct-sync="${esc(a.id)}" type="button">Sync</button>` : ""}
            ${a.provider === "enablebanking" && a.is_active ? `<button class="ctl sm ghost" data-acct-pause="${esc(a.id)}" data-pause-next="${a.sync_paused ? "0" : "1"}" type="button" data-no-i18n>${esc(a.sync_paused ? t("conn.resume_sync") : t("conn.pause_sync"))}</button>` : ""}
            <button class="ctl sm ghost" data-acct-archive="${esc(a.id)}" data-acct-next="${a.is_active ? "0" : "1"}" type="button">${a.is_active ? "Archive" : "Restore"}</button>
          </div>
        </div>`).join("")}
      </div>` : ""}

      <details class="settings-adv">
        <summary>Automatic updates &amp; sync history <span class="tx-sub">(${runs.length} recent)</span></summary>
        <div class="settings-adv-body stack" style="gap:14px">
          <div class="stack" style="gap:6px">
            ${[
              ["ecb_fx", "Exchange rates (ECB)", false, true],
              ["enablebanking", "Enable Banking", true, Boolean(eb.configured)],
              ...Object.entries(BROKERS).map(([id, b]) => [id, `${b.name} portfolio`, false, Boolean(state.integrations?.[id]?.configured)]),
            ].filter(([, , , visible]) => visible).map(([prov, label, hasLookback]) => {
              const cfg = state.integrations?.settings?.[prov] || { auto_sync_enabled: false, interval_minutes: 1440, lookback_days: hasLookback ? 90 : 0 };
              const lastRun = runs.find(r => r.provider === prov || (prov === "enablebanking" && r.provider === "enable_banking"));
              const lastText = lastRun ? `Last sync: ${esc(String(lastRun.finished_at).slice(0, 16).replace("T", " "))}` : "Not synced yet";
              return `<form class="sched-form list-row" data-sched-prov="${prov}" style="gap:10px;flex-wrap:wrap;align-items:center;padding:10px 0">
                <div style="flex:1;min-width:170px">
                  <label class="switch" style="color:var(--ink)"><input name="enabled" type="checkbox" ${cfg.auto_sync_enabled ? "checked" : ""}><strong>${label}</strong></label>
                  <div class="tx-sub" style="margin-top:3px;padding-left:22px">${lastText}</div>
                </div>
                <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
                  <label class="tx-sub" style="display:flex;align-items:center;gap:4px">Every <input class="input num" name="interval" type="number" min="5" max="10080" value="${cfg.interval_minutes}" style="width:74px;min-width:0;height:28px;padding:0 6px"> min</label>
                  ${hasLookback ? `<label class="tx-sub" style="display:flex;align-items:center;gap:4px">Lookback <input class="input num" name="lookback" type="number" min="7" max="365" value="${cfg.lookback_days || 90}" style="width:62px;min-width:0;height:28px;padding:0 6px"> d</label>` : ""}
                  <button class="ctl sm" type="submit">Save</button>
                </div>
              </form>`;
            }).join("")}
          </div>
          <div style="border-top:1px solid var(--line-soft);padding-top:10px">
            <strong style="display:block;margin-bottom:6px">Recent sync history</strong>
            ${runs.slice(0, 6).map(r => `<div class="list-row" style="padding:4px 0"><div><strong>${esc({ csv: "CSV", ecb_fx: tr("Exchange rates (ECB)"), enablebanking: "Enable Banking" }[r.provider] || BROKERS[r.provider]?.name || r.provider)}</strong> <span class="tx-sub">· ${esc(tr(r.detail))}</span><div class="tx-sub">${esc(r.finished_at.slice(0, 19))}</div></div><span class="tag ok">${r.imported_count} rows</span></div>`).join("") || `<p class="tx-sub">No sync runs yet.</p>`}
          </div>
        </div>
      </details>
    </div>
  `;
}

function renderCategorySettings() {
  const mRules = state.rules.merchant_rules || [];
  const pRules = state.rules.pattern_rules || [];
  const totalRules = mRules.length + pRules.length;
  return `
    <div class="settings-col">
      <div class="settings-sheet">
        <div class="settings-head">
          <h2>Categories (${state.categories.length})</h2>
          <p class="tx-sub" data-no-i18n>${esc(t("budget.cat_sub"))}</p>
        </div>
        <form class="inline-form" id="cat-create-form">
          <input id="cc-name" placeholder="New category name" required style="flex:1;min-width:160px">
          <input id="cc-color" type="color" value="#1d4ed8">
          <button class="ctl sm primary" type="submit">+ Add category</button>
        </form>
        <div class="table-wrap"><table>
          <thead><tr><th>Category</th><th class="r">Actions</th></tr></thead>
          <tbody>${state.categories.map(c => `<tr>
            <td><i class="cat-dot" style="background:${esc(c.color)};margin-right:8px"></i><strong>${esc(c.name)}</strong> ${c.is_system ? `<span class="tag">System</span>` : ""}</td>
            <td class="r">${c.is_system ? `<span class="tx-sub">Locked</span>` : `<button class="ctl sm danger" data-del-cat="${esc(c.id)}" type="button">Delete</button>`}</td>
          </tr>`).join("")}</tbody>
        </table></div>
      </div>

      <details class="settings-adv" ${totalRules ? "open" : ""}>
        <summary>Auto-categorize rules <span class="tx-sub">(${totalRules})</span></summary>
        <div class="settings-adv-body">
          <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap;margin-bottom:12px">
            <p class="tx-sub" style="margin:0;flex:1;min-width:200px">Automatically sort transactions into categories by word or store name — no coding needed.</p>
            <button class="ctl sm primary" type="button" id="btn-add-rule" style="flex:0 0 auto">+ Add rule</button>
          </div>
          ${totalRules ? `
            ${mRules.map(r => `<div class="list-row u-gap-10">
              <span class="tx-sub" style="color:var(--ink)">When store is <strong>“${esc(r.merchant_name)}”</strong> → <span class="tag">${esc(catById(r.category_id).name)}</span></span>
              <button class="icon-btn" data-del-mrule="${encodeURIComponent(r.merchant_key)}" type="button" aria-label="Delete rule" style="font-size:16px">×</button>
            </div>`).join("")}
            ${pRules.map(r => `<div class="list-row u-gap-10">
              <span class="tx-sub" style="color:var(--ink)">When text contains <strong>“${esc(r.pattern)}”</strong> ${r.is_regex ? `<span class="tag">regex</span>` : ""} → <span class="tag">${esc(catById(r.category_id).name)}</span></span>
              <button class="icon-btn" data-del-prule="${r.id}" type="button" aria-label="Delete rule" style="font-size:16px">×</button>
            </div>`).join("")}
          ` : `<div class="guide-box" style="background:var(--card)">
            <strong>No rules yet</strong>
            <p class="tx-sub" style="margin:3px 0 0">Example: <em>When text contains “Uber” → Transport</em>, or <em>When store is “Albert Heijn” → Groceries</em>.</p>
          </div>`}
        </div>
      </details>

      <details class="settings-adv" ${(state.transferRules || []).length ? "open" : ""}>
        <summary data-no-i18n>${esc(t("xfer.rules_title"))} <span class="tx-sub">(${(state.transferRules || []).length})</span></summary>
        <div class="settings-adv-body" data-no-i18n>
          <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap;margin-bottom:12px">
            <p class="tx-sub" style="margin:0;flex:1;min-width:200px">${esc(t("xfer.rules_desc"))}</p>
            <button class="ctl sm primary" type="button" id="btn-add-trule" style="flex:0 0 auto">${esc(t("xfer.add_rule"))}</button>
          </div>
          ${(state.transferRules || []).length ? (state.transferRules || []).map(r => `<div class="list-row u-gap-10" style="align-items:center;flex-wrap:wrap">
            <label class="switch" style="flex:1;min-width:220px;margin:0">
              <input type="checkbox" data-toggle-trule="${r.id}" ${r.is_enabled ? "checked" : ""}>
              <span class="tx-sub" style="color:var(--ink)">${esc(t("xfer.when_contains"))} <strong>“${esc(r.pattern)}”</strong> ${r.is_regex ? `<span class="tag">regex</span>` : ""} → <span class="tag ok">${esc(r.target_account_name)}</span> <span class="tx-sub">(${esc(t("xfer.hits", { n: r.hit_count || 0 }))})</span></span>
            </label>
            <button class="icon-btn" data-del-trule="${r.id}" type="button" aria-label="Delete rule" style="font-size:16px">×</button>
          </div>`).join("") : `<div class="guide-box" style="background:var(--card)">
            <strong>${esc(t("xfer.rules_empty"))}</strong>
            <p class="tx-sub" style="margin:3px 0 0">${esc(t("xfer.rules_example"))}</p>
          </div>`}
        </div>
      </details>
    </div>
  `;
}

// Tools added by a newer backend fall back to its own English text.
function mcpToolText(tool, suffix) {
  const key = `mcp.tool.${tool.name}${suffix}`;
  const text = t(key);
  return text === key ? (suffix ? tool.description : tool.name) : text;
}

function renderMcpSettings() {
  const m = state.mcpStatus || {};
  if (state.mcpBlockedRemote || m.is_lan_listener) {
    return `
      <div class="settings-col">
        <div class="settings-sheet">
          <div class="settings-head">
            <h2>MCP server (external AI access)</h2>
            <p class="tx-sub">For safety, the local MCP interface can only be turned on or managed directly on the host computer.</p>
          </div>
        </div>
      </div>
    `;
  }
  const activeUrl = m.url || `http://127.0.0.1:${m.port || 17422}/mcp`;
  const clientConfig = JSON.stringify({
    mcpServers: {
      finora: {
        url: activeUrl,
        headers: {
          Authorization: `Bearer ${state.mcpNewToken || "<your-mcp-token>"}`,
        },
      },
    },
  }, null, 2);
  const tools = m.tools || [];
  return `
    <div class="settings-col">
      <div class="settings-sheet">
        <div class="settings-head" style="display:flex;justify-content:space-between;align-items:flex-start;gap:14px;flex-wrap:wrap">
          <div style="flex:1;min-width:220px">
            <h2>MCP server <span class="tag ${m.running ? "ok" : ""}" style="margin-left:6px">${m.running ? "On" : "Off"}</span></h2>
            <p class="tx-sub" data-no-i18n>${t("mcp.intro")}</p>
          </div>
          ${m.enabled
            ? `<button class="ctl sm danger" type="button" id="btn-mcp-toggle" data-next="0" style="flex:0 0 auto;white-space:nowrap">Turn off</button>`
            : `<button class="ctl sm primary" type="button" id="btn-mcp-toggle" data-next="1" style="flex:0 0 auto;white-space:nowrap">Turn on MCP server</button>`}
        </div>

        ${!m.enabled ? `
          <div class="guide-box">
            <strong>Closed by default</strong>
            <p class="tx-sub" style="margin:3px 0 0" data-no-i18n>${t("mcp.closed_desc")}</p>
          </div>
        ` : `
          ${state.mcpNewToken ? `
            <div class="guide-box" style="margin-bottom:14px;border-color:var(--cobalt);background:rgba(29,78,216,0.06)">
              <strong>Save your MCP access token now</strong>
              <p class="tx-sub" style="margin:4px 0 8px">This token is shown only once. Finora stores only its SHA-256 hash.</p>
              <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
                <code style="font-size:12px;word-break:break-all;flex:1;min-width:180px">${esc(state.mcpNewToken)}</code>
                <button class="ctl sm primary" type="button" id="btn-mcp-copy-tok">Copy token</button>
              </div>
            </div>
          ` : ""}

          <div class="list-row" style="gap:10px;flex-wrap:wrap">
            <div>
              <strong>Endpoint URL</strong>
              <div class="tx-sub"><code>${esc(activeUrl)}</code> · Loopback only</div>
            </div>
            <button class="ctl sm" type="button" id="btn-mcp-copy-url">Copy URL</button>
          </div>

          <div class="list-row" style="gap:10px;flex-wrap:wrap">
            <div>
              <strong>Access token</strong>
              <div class="tx-sub">${m.token_configured ? `Active: <code>${esc(m.token_prefix)}</code> (SHA-256 hashed)` : "No token generated yet"}</div>
            </div>
            <button class="ctl sm" type="button" id="btn-mcp-rotate">Rotate token</button>
          </div>

          <div style="margin-top:12px;padding-top:12px;border-top:1px solid var(--line-soft)">
            <div class="list-row" style="padding:0 0 8px;border-bottom:0;gap:10px;flex-wrap:wrap">
              <div style="flex:1;min-width:200px">
                <strong data-no-i18n>${esc(t("mcp.ext_title"))} <span class="tag" style="margin-left:6px;${Number(state.externalAssetsData?.count ?? m.external_asset_count ?? 0) > 0 ? "background:rgba(29,78,216,0.1);color:var(--cobalt)" : ""}">${esc(t("mcp.ext_acct_count", { a: Number((state.externalAssetsData?.accounts || []).length), n: Number(state.externalAssetsData?.count ?? m.external_asset_count ?? 0) }))}</span></strong>
                <div class="tx-sub" data-no-i18n>${t("mcp.ext_desc")}</div>
              </div>
              <div class="u-row-wrap">
                <button class="ctl sm" type="button" id="btn-mcp-refresh-ext" data-no-i18n>${esc(t("topbar.apply") === "应用" ? "刷新" : (t("topbar.apply") === "Toepassen" ? "Vernieuwen" : "Refresh"))}</button>
                <button class="ctl sm danger" type="button" id="btn-mcp-clear-ext" data-no-i18n ${Number(state.externalAssetsData?.count ?? m.external_asset_count ?? 0) === 0 ? "disabled" : ""}>${esc(t("mcp.ext_clear"))}</button>
              </div>
            </div>
            ${(() => {
              const extAccts = state.externalAssetsData?.accounts || [];
              if (!extAccts.length) return `<div class="tx-sub" style="padding:4px 0" data-no-i18n>${esc(t("mcp.ext_items_empty"))}</div>`;
              return `<div class="stack" style="gap:8px;margin-top:6px">
                ${extAccts.map(acc => `<details class="ext-acct-card">
                  <summary>
                    <span class="ext-acct-left">
                      <svg class="ext-acct-chev" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3.5L10.5 8 6 12.5"/></svg>
                      <strong>${esc(acc.account_name)}</strong>
                      <span class="tag" style="background:rgba(29,78,216,0.1);color:var(--cobalt)">external</span>
                      <span class="tx-sub">${esc(acc.source_label)} · ${acc.item_count}</span>
                    </span>
                    <span class="ext-acct-right">
                      <strong class="num">${fmt(acc.total_value_base, false, state.externalAssetsData?.base_currency || "EUR")}</strong>
                      <button type="button" class="ctl sm danger" data-del-ext-acct="${esc(acc.account_name)}" data-del-ext-lbl="${esc(acc.source_label)}" data-del-ext-n="${acc.item_count}" data-no-i18n>${esc(t("mcp.ext_del_acct"))}</button>
                    </span>
                  </summary>
                  <div class="ext-acct-body">
                    ${(acc.items || []).map(it => `<div class="list-row" style="padding:6px 0">
                      <div>
                        <strong>${esc(it.symbol ? `${it.symbol} · ${it.name}` : it.name)}</strong>
                        <span class="tag" style="margin-left:6px">${esc(it.kind)}</span>
                        <div class="tx-sub">${esc(it.as_of_date || "—")} · ${esc(tr(it.asset_class))}${it.quantity && it.quantity !== 1 ? ` · ${tr(`${fmtQty(it.quantity)} sh`)}` : ""}${it.note ? ` · ${esc(it.note)}` : ""}</div>
                      </div>
                      <div style="text-align:right">
                        <strong class="num">${it.kind === "liability" ? "−" : ""}${fmt(it.value_base, false, state.externalAssetsData?.base_currency || "EUR")}</strong>
                        ${it.currency && it.currency !== (state.externalAssetsData?.base_currency || "EUR") ? `<div class="tx-sub num">${fmt(it.value_orig ?? it.value, false, it.currency)}</div>` : ""}
                      </div>
                    </div>`).join("")}
                  </div>
                </details>`).join("")}
              </div>`;
            })()}
          </div>

          <details class="auth-adv" style="margin-top:14px">
            <summary>Client setup JSON (Claude / Cursor / MCP)</summary>
            <div class="u-mt-8">
              <pre class="json-box" style="margin:0 0 8px">${esc(clientConfig)}</pre>
              <div class="u-row-wrap">
                <button class="ctl sm" type="button" id="btn-mcp-copy-json">Copy JSON</button>
                <button class="ctl sm" type="button" id="btn-mcp-copy-prompt" data-no-i18n>${esc(t("mcp.copy_prompt"))}</button>
              </div>
            </div>
          </details>

          <details class="auth-adv" style="margin-top:10px">
            <summary>Advanced: local port</summary>
            <form id="mcp-port-form" style="display:flex;gap:8px;align-items:flex-end;flex-wrap:wrap;margin-top:8px">
              <label class="field" style="max-width:160px">Port (1024–65535)<input name="port" type="number" min="1024" max="65535" value="${esc(m.port || 17422)}" required></label>
              <button class="ctl sm" type="submit">Apply port</button>
            </form>
          </details>
        `}
      </div>

      <div class="settings-sheet">
        <div class="settings-head">
          <h2 id="mcp-tools-heading" data-no-i18n>${esc(t(m.running ? "mcp.tools_on" : "mcp.tools_off", { n: tools.filter(t => t.active).length, total: tools.length }))}</h2>
          <p class="tx-sub" data-no-i18n>${esc(t("mcp.tools_hint"))}</p>
        </div>
        ${tools.map(t_item => `
          <div class="list-row" style="gap:12px;align-items:center;flex-wrap:wrap">
            <div style="flex:1;min-width:220px">
              <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                <strong data-no-i18n>${esc(mcpToolText(t_item, ""))}</strong>
                <code class="tx-sub">${esc(t_item.name)}</code>
                ${t_item.always_on ? `<span class="tag ok" data-no-i18n>${esc(t("mcp.always_on"))}</span>` : ""}
              </div>
              <div class="tx-sub" data-no-i18n>${esc(mcpToolText(t_item, ".desc"))}</div>
            </div>
            <label class="switch" style="flex:0 0 auto;margin:0;${t_item.always_on ? "opacity:0.55;cursor:not-allowed" : "cursor:pointer"}" data-no-i18n>
              <input type="checkbox" ${isToolOn(state.mcpDraft, t_item) ? "checked" : ""} ${t_item.always_on ? "disabled" : `data-mcp-tool-toggle="${esc(t_item.name)}"`}>
              <span class="tx-sub">${isToolOn(state.mcpDraft, t_item) ? esc(t("mcp.tool_on")) : esc(t("mcp.tool_off"))}</span>
            </label>
          </div>
        `).join("")}
        <div class="save-bar" id="mcp-save-bar" data-no-i18n ${changedTools(state.mcpDraft, tools).length ? "" : "hidden"}>
          <span id="mcp-save-count" role="status">${esc(t("mcp.unsaved", { n: changedTools(state.mcpDraft, tools).length }))}</span>
          <button class="ctl ghost" type="button" id="btn-mcp-discard-tools">${esc(t("mcp.discard"))}</button>
          <button class="ctl primary" type="button" id="btn-mcp-save-tools">${esc(t("mcp.save"))}</button>
        </div>
      </div>
    </div>
  `;
}

function renderGeneralSettings() {
  return `
    <div class="settings-col">
      <div class="settings-sheet">
        <div class="settings-head">
          <h2>Everyday preferences</h2>
          <p class="tx-sub">These defaults apply across your Overview, Budgets, and Charts.</p>
        </div>
        <form id="ws-settings-form" class="stack" style="gap:16px">
          <label class="field">${esc(t("settings.lang_label"))}
            <select id="lang-select" name="lang" style="max-width:220px" data-no-i18n>
              ${LANG_OPTIONS.map(o => `<option value="${o.id}" ${getLang() === o.id ? "selected" : ""}>${esc(o.label)}</option>`).join("")}
            </select>
            <small class="tx-sub">${esc(t("settings.lang_help"))}</small>
          </label>
          <label class="field">${esc(t("settings.theme_label"))}
            <select id="theme-select" name="theme" style="max-width:220px" data-no-i18n>
              <option value="system" ${getThemePref() === "system" ? "selected" : ""}>${esc(t("settings.theme_system"))}</option>
              <option value="light" ${getThemePref() === "light" ? "selected" : ""}>${esc(t("settings.theme_light"))}</option>
              <option value="dark" ${getThemePref() === "dark" ? "selected" : ""}>${esc(t("settings.theme_dark"))}</option>
            </select>
            <small class="tx-sub">${esc(t("settings.theme_help"))}</small>
          </label>
          <label class="field">Main currency
            <input name="base" maxlength="3" value="${esc(state.settings.base_currency)}" style="max-width:160px;text-transform:uppercase">
            <small class="tx-sub">Used for totals and multi-currency conversion (for example EUR, USD, or GBP).</small>
          </label>
          <label class="field">Monthly cycle start day
            <input name="start" type="number" min="1" max="28" value="${state.settings.month_start_day}" style="max-width:160px">
            <small class="tx-sub">Pick 1 for calendar months, or set your payday (for example 25) so budgets reset when salary arrives.</small>
          </label>
          <label class="field">Recurring bill matching tolerance (%)
            <input name="tol" type="number" min="1" max="50" step="0.5" value="${state.settings.recurring_tolerance_pct}" style="max-width:160px">
            <small class="tx-sub">Allows slightly variable bills (like electricity) to still count as recurring. 10% works well for most people.</small>
          </label>
          <div>
            <button class="ctl primary" type="submit">Save preferences</button>
          </div>
        </form>
      </div>
      <div class="settings-tip" data-no-i18n>
        <strong>${esc(t("settings.new_here"))}</strong> ${t("settings.new_here_tip", {
          conn: `<button class="text-link" type="button" data-nav="accounts">${esc(t("tab.accounts"))} →</button>`,
          sec: `<button class="text-link" type="button" data-nav="settings">${esc(t("tab.settings"))} →</button>`,
        })}
      </div>
    </div>
  `;
}

function renderDevicesSettings() {
  const ns = state.networkStatus;
  const ss = state.syncStatus || { device_id: "", pending_conflicts: 0, tombstone_count: 0, peers: [] };
  const active = Boolean(ns?.lan_running);
  const peers = ss.peers || [];
  const conflicts = Number(ss.pending_conflicts || 0);
  return `
    <div class="settings-col">
      <div class="settings-sheet">
        <div class="settings-head" style="display:flex;justify-content:space-between;align-items:flex-start;gap:12px;flex-wrap:wrap">
          <div>
            <h2>Devices
              ${ns ? `<span class="tag ${active ? (ns.tls_enabled ? "ok" : "warn") : ""}">${active ? (ns.tls_enabled ? "Sharing on (HTTPS)" : "Sharing on (HTTP)") : "This computer only"}</span>` : ""}
            </h2>
            <p class="tx-sub">By default everything stays on this computer. Pair a phone or tablet only when you want to sync on the go.</p>
          </div>
          <div class="u-row-wrap">
            ${conflicts > 0 ? `<button class="ctl sm danger" type="button" id="btn-open-conflicts" data-no-i18n>${esc(t("sync.resolve_btn"))} (${conflicts})</button>` : ""}
            <button class="ctl sm primary" type="button" id="btn-pair-device-modal">${active ? "Show pairing QR" : "+ Pair device"}</button>
          </div>
        </div>

        <div class="sync-kpi-strip">
          <div class="sync-kpi"><div class="k" data-no-i18n>${esc(t("sync.peers"))}</div><div class="v num">${peers.length}</div></div>
          <div class="sync-kpi"><div class="k" data-no-i18n>${esc(t("sync.pending_conflicts"))}</div><div class="v num" style="color:${conflicts > 0 ? "var(--warn)" : "var(--good)"}">${conflicts}</div></div>
          <div class="sync-kpi"><div class="k" data-no-i18n>${esc(t("sync.tombstones"))}</div><div class="v num">${Number(ss.tombstone_count || 0)}</div></div>
        </div>

        <div class="sync-peer-row">
          <div class="sync-ico"><svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="4" width="14" height="9.5" rx="1.6"/><path d="M1.5 16h17" stroke-linecap="round"/></svg></div>
          <div>
            <strong>${esc(t("sync.this_mac"))}</strong> <span class="tag ok">Host</span>
            <div class="tx-sub">${ss.device_id ? `<span class="sync-fp">${esc(ss.device_id.slice(0, 14))}</span>` : "Local vault"}${ns?.tls_cert_fingerprint ? ` · <span class="sync-fp">pin ${esc(ns.tls_cert_fingerprint.slice(0, 8))}…${esc(ns.tls_cert_fingerprint.slice(-4))}</span>` : ""}</div>
          </div>
          <span class="tag ok">Online</span>
        </div>

        ${peers.map(p => `
          <div class="sync-peer-row">
            <div class="sync-ico blue"><svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="5.5" y="2.2" width="9" height="15.6" rx="2"/><path d="M9.2 15.2h1.6" stroke-linecap="round"/></svg></div>
            <div>
              <strong>${esc(p.device_name || p.device_id)}</strong> <span class="tag">Offline-capable</span>
              <div class="tx-sub">Last push: ${esc((p.last_pushed_at || p.updated_at || "").slice(0, 16).replace("T", " "))} · <span class="sync-fp">${esc(p.device_id.slice(0, 12))}</span></div>
            </div>
            <span class="tag ok">Synced</span>
          </div>
        `).join("")}

        ${active ? `
          <div class="list-row" style="gap:10px;flex-wrap:wrap;margin-top:8px">
            <div>
              <strong>Wi-Fi pairing active</strong>
              <div class="tx-sub">Address: <code>${esc(ns.url)}</code> · ${ns.tls_enabled ? "Encrypted HTTPS" : "Plain HTTP (Tailscale only)"}</div>
            </div>
            <div class="u-row-wrap">
              <button class="ctl sm" id="ws-pair-qr-btn" type="button">Show QR</button>
              <button class="ctl sm ghost" id="btn-stop-lan" type="button">Turn off</button>
            </div>
          </div>
        ` : (!peers.length ? `
          <div class="guide-box" style="margin-top:10px">
            <strong>No extra devices paired yet</strong>
            <p class="tx-sub" style="margin:3px 0 0">Click <strong>+ Pair device</strong> when you want to connect the Finora mobile app over your home Wi-Fi or Tailscale.</p>
          </div>
        ` : "")}
      </div>

      <details class="settings-adv">
        <summary>Advanced: port, encryption &amp; connecting to another host</summary>
        <div class="settings-adv-body stack" style="gap:16px">
          ${ns ? `<form id="lan-settings-form" class="stack u-gap-10">
            <strong style="display:block">Phone access settings</strong>
            <label class="switch"><input type="checkbox" name="lan_enabled" ${ns.lan_enabled ? "checked" : ""}> Allow phones &amp; tablets on my Wi-Fi to connect</label>
            <div style="display:flex;gap:14px;flex-wrap:wrap;align-items:center">
              <label class="switch"><input type="checkbox" name="tls_enabled" ${ns.tls_enabled ? "checked" : ""}> Encrypt connection (HTTPS · recommended)</label>
              <label class="tx-sub" style="display:flex;align-items:center;gap:6px">Port
                <input class="input" name="port" type="number" min="1024" max="65535" value="${ns.port}" style="width:94px">
              </label>
            </div>
            ${ns.lan_enabled && !ns.tls_enabled ? `<div class="banner warn">Unencrypted HTTP should only be used inside Tailscale, WireGuard, or a trusted home proxy.</div>` : ""}
            ${!ns.auth_configured ? `<div class="banner warn">Create an account in <button class="text-link" type="button" data-nav="settings">Security</button> first before opening phone access.</div>` : ""}
            <div><button class="ctl sm" type="submit">Save &amp; apply</button></div>
            ${ns.tls_cert_fingerprint ? `<div class="tx-sub">TLS certificate fingerprint: <code style="font-size:11.5px;word-break:break-all">${esc(ns.tls_cert_fingerprint)}</code></div>` : ""}
          </form>` : ""}
          <div style="${ns ? "border-top:1px solid var(--line-soft);padding-top:12px" : ""}">
            <strong style="display:block;margin-bottom:6px">Connect this app to a different host</strong>
            <p class="tx-sub" style="margin:0 0 8px">Only needed on the mobile app or when syncing with Finora on a NAS or another computer.</p>
            <form id="ws-conn-form" class="inline-form" style="margin-bottom:8px">
              <input name="base" type="url" placeholder="Same origin (this device)" value="${esc(getApiBase())}" style="flex:1;min-width:200px">
              <input name="token" type="password" placeholder="Optional API token" value="${esc(getApiToken())}" style="flex:1;min-width:160px">
              <button class="ctl sm" type="submit">Connect</button>
              <button class="ctl sm ghost" id="ws-conn-clear" type="button">Use local</button>
            </form>
            <div class="tx-sub">Active endpoint: <code>${esc(getApiBase() || location.origin)}</code> · Mac shortcuts: <code>⌘1–⌘5</code> workspaces, <code>⌘N</code> add tx, <code>⌘R</code> sync.</div>
          </div>
        </div>
      </details>
    </div>
  `;
}

function renderWorkspaceSettings() {
  const sec = state.security || {};
  const auth = state.authStatus || {};
  const kekMode = state.vaultStatus?.kek_mode || auth.kek_mode || "managed";
  const canLock = kekMode === "password";
  const hasPubKey = Boolean(state.backupStatus?.backup_public_key);
  const bakFp = state.backupStatus?.backup_key_fingerprint || "";
  return `
    <div class="settings-col">
      <div class="settings-sheet">
        <div class="settings-head">
          <h2>Sign-in &amp; 2-step verification
            <span class="tag ${auth.mfa_enabled ? "ok" : (auth.auth_configured ? "warn" : "")}">
              ${auth.mfa_enabled ? "2FA on" : (auth.auth_configured ? "2FA off" : "Not set up")}
            </span>
          </h2>
          <p class="tx-sub">Protect your account with a password and an optional 6-digit phone authenticator app.</p>
        </div>
        ${!auth.auth_configured ? `
          <form id="auth-setup-form" class="inline-form" style="margin-bottom:0">
            <input name="username" placeholder="Choose username" minlength="2" required style="flex:1;min-width:140px">
            <input name="password" type="password" placeholder="Password (min 8 chars)" minlength="8" required style="flex:1;min-width:170px">
            <input name="confirm" type="password" placeholder="Confirm password" minlength="8" required style="flex:1;min-width:170px">
            <button class="ctl sm primary" type="submit">Create account</button>
          </form>
        ` : `
          <div class="list-row" style="gap:10px;flex-wrap:wrap">
            <div>
              <strong>${esc(auth.username || "user")}</strong>
              <div class="tx-sub">${auth.mfa_enabled ? `Protected by 2-step verification · ${auth.recovery_codes_remaining || 0} recovery code(s) left` : "Recommended: add an authenticator app (Google Authenticator, 1Password, or Authy)."}</div>
            </div>
            <div class="u-row-wrap">
              ${auth.mfa_enabled
                ? `<button class="ctl sm danger" id="btn-mfa-disable" type="button">Turn off 2FA</button>`
                : `<button class="ctl sm primary" id="btn-mfa-enroll" type="button">Set up 2FA</button>`}
              <button class="ctl sm" id="btn-change-pw" type="button">Change password</button>
              <button class="ctl sm ghost" id="btn-lock-screen" type="button">Lock now</button>
              <button class="ctl sm danger" id="btn-logout" type="button">${t("nav.sign_out")}</button>
            </div>
          </div>
          <div class="list-row" style="margin-top:10px;border-top:1px solid var(--line-soft);padding-top:10px;gap:10px;flex-wrap:wrap">
            <div>
              <strong>Auto-lock when idle</strong>
              <div class="tx-sub">Locks the screen automatically and asks for your password after inactivity.</div>
            </div>
            <select class="mini-select" id="screen-autolock-sel">
              ${[[0, "Off"], [1, "1 min"], [5, "5 min"], [15, "15 min"], [30, "30 min"], [60, "60 min"]].map(([v, lbl]) => `<option value="${v}" ${(state.vaultStatus?.auto_lock_minutes ?? state.authStatus?.auto_lock_minutes ?? 0) === v ? "selected" : ""}>${lbl}</option>`).join("")}
            </select>
          </div>
          ${state.touchidAvailable ? `<div class="list-row" style="margin-top:6px;border-top:1px solid var(--line-soft);padding-top:10px;gap:10px;flex-wrap:wrap">
            <div>
              <strong>Touch ID unlock ${state.biometricStatus?.enabled ? `<span class="tag ok" style="margin-left:6px">On</span>` : ""}</strong>
              <div class="tx-sub">${state.biometricStatus?.supported_for_mode !== false ? "Unlock the lock screen with Touch ID (token stored in macOS Keychain)." : "Switch back to Standard (managed) key mode to use Touch ID."}</div>
            </div>
            ${state.biometricStatus?.enabled
              ? `<button class="ctl sm ghost" id="btn-touchid-disable" type="button">Turn off</button>`
              : `<button class="ctl sm" id="btn-touchid-enable" type="button" ${state.biometricStatus?.supported_for_mode === false ? "disabled" : ""}>Enable Touch ID</button>`}
          </div>` : ((window.__TAURI__?.core?.invoke || /mac/i.test(navigator.platform || navigator.userAgent) || location.search.includes("mac=1")) ? `<div class="list-row" style="margin-top:6px;border-top:1px solid var(--line-soft);padding-top:10px;gap:10px;flex-wrap:wrap">
            <div>
              <strong>Touch ID unlock</strong>
              <div class="tx-sub">${state.touchidError
                ? `Unavailable: ${esc(state.touchidError)}`
                : (window.__TAURI__?.core?.invoke
                  ? "Touch ID is not available on this Mac yet. Set it up in System Settings → Touch ID & Password."
                  : "Open the Finora macOS app to turn on Touch ID unlock.")}</div>
            </div>
            <span class="tag">Desktop app</span>
          </div>` : "")}
          ${state.authSessions.length ? `<div style="margin-top:12px;border-top:1px solid var(--line-soft);padding-top:10px">
            <div class="tx-sub" style="margin-bottom:4px"><strong>Signed-in devices (${state.authSessions.length})</strong></div>
            ${state.authSessions.slice(0, 5).map(s => `<div class="list-row" style="padding:6px 0;gap:10px;align-items:center">
              <span class="tx-sub" style="min-width:0">${esc(s.label)} · ${esc(String(s.last_seen_at).slice(0, 16))}</span>
              <button class="ctl sm ghost" data-revoke-sess="${esc(s.id)}" type="button" style="flex:0 0 auto;white-space:nowrap">Remove</button>
            </div>`).join("")}
          </div>` : ""}
        `}
      </div>

      <div class="settings-sheet">
        <div class="settings-head">
          <h2>Backups &amp; recovery</h2>
          <p class="tx-sub">Save an encrypted copy of your ledger so you never lose data if you lose or replace this device.</p>
        </div>
        <div style="margin-bottom:14px">
          <span class="seg-toggle" role="group" aria-label="Backup method">
            <button type="button" class="${state.backupExportMode === "public_key" ? "active" : ""}" data-bakmode="public_key">Recovery key (recommended)</button>
            <button type="button" class="${state.backupExportMode === "passphrase" ? "active" : ""}" data-bakmode="passphrase">Password backup</button>
          </span>
        </div>
        ${state.backupExportMode === "public_key" ? `
          ${!hasPubKey ? `
            <div class="guide-box">
              <strong>Step 1 — Create your personal recovery key</strong>
              <p class="tx-sub" style="margin:4px 0 10px">You will receive a secret key to save in 1Password, iCloud Keychain, or print out. Finora only keeps the lock side to seal backups — nobody else can open them.</p>
              <button class="ctl sm primary" id="bak-gen-kp-btn" type="button">Create recovery key</button>
            </div>
          ` : `
            <div class="list-row" style="gap:10px;flex-wrap:wrap;margin-bottom:8px">
              <div>
                <strong>Recovery key ready <span class="tag ok" style="margin-left:6px">${esc(bakFp)}</span></strong>
                <div class="tx-sub">Only your saved secret key can decrypt and restore downloaded backups.</div>
              </div>
              <div class="u-row-wrap">
                <button class="ctl sm primary" id="bak-export-btn" type="button">Download backup</button>
                <button class="ctl sm ghost" id="bak-gen-kp-btn" type="button">Replace key</button>
              </div>
            </div>
          `}
        ` : `
          <p class="tx-sub" style="margin:0 0 10px">Protect your backup file with a memorable passphrase (at least 8 characters). Remember it — it cannot be reset.</p>
          <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center">
            <input class="input" id="bak-pass" type="password" placeholder="Choose backup passphrase" style="flex:1;min-width:200px">
            <button class="ctl sm primary" id="bak-export-btn" type="button">Download backup</button>
          </div>
        `}
        <div style="border-top:1px solid var(--line-soft);margin-top:14px;padding-top:12px;display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap">
          <span class="tx-sub">Already have a <code>.fosbak</code> backup file?</span>
          <label class="ctl sm" for="bak-file" style="cursor:pointer">Restore from file…
            <input type="file" id="bak-file" accept=".fosbak,.json" hidden>
          </label>
        </div>
      </div>

      <div class="card" data-no-i18n>
        <div class="card-head">
          <div>
            <h2>${esc(t("enc.card_title"))}</h2>
            <p class="tx-sub" style="margin:4px 0 0">${esc(state.vaultStatus?.db_encrypted ? t("enc.card_desc_on") : t("enc.card_desc_off"))}</p>
          </div>
          <span class="tag ${state.vaultStatus?.db_encrypted ? "ok" : "warn"}">${esc(state.vaultStatus?.db_encrypted ? t("enc.badge_on") : t("enc.badge_off"))}</span>
        </div>
        <div class="tx-sub" style="margin-bottom:12px">
          ${state.vaultStatus?.vault_file ? `<span>${tr("Vault:")} <code>${esc(state.vaultStatus.vault_file)}</code></span> · ` : ""}
          <span>${esc(t("enc.rk_fp"))}: <code>${esc(state.vaultStatus?.recovery_fingerprint || t("enc.rk_missing"))}</code></span>
        </div>
        <div style="display:flex;gap:10px;flex-wrap:wrap;align-items:center">
          ${!state.vaultStatus?.db_encrypted && auth.auth_configured
            ? `<button class="ctl primary sm" id="btn-encrypt-db" type="button">${esc(t("enc.btn_encrypt"))}</button>`
            : ""}
          ${auth.auth_configured
            ? `<button class="ctl sm" id="btn-rotate-rk" type="button">${esc(t("enc.btn_rotate_rk"))}</button>`
            : ""}
          ${state.vaultStatus?.has_recovery_key
            ? `<button class="ctl sm" id="btn-verify-rk" type="button">${esc(t("enc.btn_verify_rk"))}</button>`
            : ""}
        </div>
      </div>

      <details class="settings-adv">
        <summary>Advanced security &amp; encryption <span class="tx-sub">(vault lock, technical details)</span></summary>
        <div class="settings-adv-body stack" style="gap:16px">
          <div>
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px">
              <strong>Encryption unlock mode &amp; vault locking</strong>
              <span class="tag ${canLock ? "ok" : ""}">${esc(kekMode.toUpperCase())}</span>
            </div>
            <p class="tx-sub" style="margin:0 0 10px">
              ${canLock
                ? `Your vault key stays unlocked in memory only. <strong>Lock vault</strong> clears it right away while keeping your sign-in session open.`
                : `<strong>Managed mode:</strong> this computer stores the unlock key so Touch ID works conveniently. Switch to <strong>Password</strong> mode for zero keys on disk and manual vault locking.`
              }
            </p>
            <div style="display:flex;gap:12px;flex-wrap:wrap;align-items:center">
              <label class="tx-sub" style="display:flex;align-items:center;gap:8px">Auto-lock after idle
                <select class="mini-select" id="vault-autolock-sel" ${canLock ? "" : "disabled"}>
                  ${[[0, "Off"], [5, "5 min"], [15, "15 min"], [30, "30 min"], [60, "60 min"]].map(([v, lbl]) => `<option value="${v}" ${(state.vaultStatus?.auto_lock_minutes || 0) === v ? "selected" : ""}>${lbl}</option>`).join("")}
                </select>
              </label>
              ${auth.auth_configured ? `<button class="ctl sm" id="btn-rotate-kek" type="button">Change key mode</button>` : ""}
              ${auth.auth_configured && canLock ? `<button class="ctl sm danger" id="btn-lock-vault" type="button">Lock vault now</button>` : ""}
            </div>
          </div>

          <div style="border-top:1px solid var(--line-soft);padding-top:12px">
            <strong style="display:block;margin-bottom:6px">Paste an existing backup public key</strong>
            <div class="u-row-wrap">
              <input class="input" id="bak-pubkey" placeholder="finora-pub:<64 hex chars>" value="${esc(state.backupStatus?.backup_public_key || "")}" style="flex:1;min-width:200px">
              <button class="ctl sm" id="bak-save-pub-btn" type="button">Save key</button>
            </div>
          </div>

          <div style="border-top:1px solid var(--line-soft);padding-top:12px">
            <strong style="display:block;margin-bottom:6px">Encryption details</strong>
            <div class="list-row"><span>Vault file</span><strong class="num"><code>${esc(state.vaultStatus?.vault_file || "finance-os.sqlite")}</code> · ${((state.vaultStatus?.vault_bytes || 0) / 1024).toFixed(0)} KB</strong></div>
            <div class="list-row"><span>Field cipher</span><strong class="num">${esc(sec.cipher)}</strong></div>
            <div class="list-row"><span>Backup format</span><strong class="num">${esc(sec.backup_kdf)}</strong></div>
            <div class="list-row"><span>DEK fingerprint</span><code>${esc(state.vaultStatus?.dek_fingerprint || sec.key_fingerprint || "—")}</code></div>
            <div class="list-row"><span>Encrypted bank/broker secrets</span><strong class="num">${sec.encrypted_credential_rows || 0}</strong></div>
          </div>

          <div style="border-top:1px solid var(--line-soft);padding-top:12px">
            <strong style="display:block;margin-bottom:6px">Recent access log</strong>
            ${state.accessLog.slice(0, 6).map(a => `<div class="list-row" style="padding:4px 0"><span class="tx-sub">${esc(a.visited_at.slice(0, 19).replace("T", " "))}</span><span class="tx-sub">${esc(a.path)}</span></div>`).join("") || `<p class="tx-sub">No entries yet.</p>`}
          </div>
        </div>
      </details>
    </div>
  `;
}

/* ================= Render & Events ================= */
function render() {
  if (!state.dashboard || !state.wealth) return;
  renderChrome();
  const map = {
    dashboard: renderDashboard,
    transactions: renderTransactions,
    analytics: renderAnalytics,
    review: renderReview,
    budget: renderBudget,
    subscriptions: renderSubscriptions,
    travel: renderTravel,
    goals: renderGoals,
    cash: () => state.cash ? cashHtml(state.cash, {
      fmt, esc, today: localIsoToday(), categories: (state.categories || []).filter(c => !["income", "transfer"].includes(c.id)),
    }) : "",
    salary: () => state.salaryPlan ? `<div style="display:flex;gap:18px;flex-wrap:wrap;align-items:flex-start"><div style="flex:3 1 520px;min-width:0">${salaryPlanHtml(state.salaryPlan, { fmt, esc, accounts: (state.accountsList || []).filter(a => a.id !== "manual-cash-wallet") })}</div><aside style="flex:1 1 280px;min-width:0">${fixedCostsPanel()}</aside></div>` : "",
    wealth: renderWealth,
    investments: renderInvestments,
    holdings: renderHoldings,
    wealthAccounts: renderWealthAccounts,
    receivables: renderReceivables,
    taxStatements: renderTaxStatements,
    general: renderGeneralSettings,
    accounts: renderAccounts,
    categorySettings: renderCategorySettings,
    mcpSettings: renderMcpSettings,
    devices: renderDevicesSettings,
    settings: renderWorkspaceSettings,
  };
  const viewEl = document.getElementById("view");
  const prevPage = viewEl.dataset.page;
  const savedScrollY = window.scrollY;
  viewEl.dataset.page = state.page;
  viewEl.innerHTML = map[state.page]();
  applyStaticI18n();
  translateUiText(document.getElementById("app-shell"));
  bindEvents();
  if (prevPage === state.page && savedScrollY > 0) {
    window.scrollTo({ top: savedScrollY, behavior: "instant" });
  }
  document.querySelectorAll("#lang-select, [data-lang-switch]").forEach(sel => {
    sel.onchange = () => {
      setLang(sel.value);
      render();
    };
  });
  const themeSel = document.getElementById("theme-select");
  if (themeSel) themeSel.onchange = () => {
    applyTheme(themeSel.value);
    render();
  };
  const btnPrivacy = document.getElementById("btn-privacy-toggle");
  if (btnPrivacy) btnPrivacy.onclick = () => {
    setAmountsHidden(!isAmountsHidden());
    render();
  };
  const btnTheme = document.getElementById("btn-theme-toggle");
  if (btnTheme) btnTheme.onclick = () => {
    const next = resolveEffectiveTheme() === "dark" ? "light" : "dark";
    applyTheme(next);
    render();
  };
}

function openCashAccountModal() {
  const baseCur = state.settings?.base_currency || "EUR";
  openActionDialog(t("conn.cash_title"), t("conn.cash_sub"), `
    <form id="f-new-cash-acct" class="stack u-gap-10" data-no-i18n>
      <label class="field">${esc(t("tx.new_acct_name"))}<input name="name" required placeholder="${esc(t("tx.new_acct_ph"))}"></label>
      <div class="grid-2">
        <label class="field">${esc(t("tx.acct_type"))}
          <select name="account_type">
            <option value="cash" selected>${esc(t("tx.acct_cash"))}</option>
            <option value="current">${esc(t("tx.acct_current"))}</option>
            <option value="savings">${esc(t("tx.acct_savings"))}</option>
          </select>
        </label>
        <label class="field">${esc(t("tx.currency"))}
          <select name="currency">
            ${["EUR", "USD", "GBP", "CNY", "CHF", "JPY"].map(c => `<option value="${c}" ${c === baseCur ? "selected" : ""}>${c}</option>`).join("")}
          </select>
        </label>
      </div>
      <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:4px">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
        <button class="ctl primary" type="submit">${esc(t("drawer.save_changes"))}</button>
      </div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-new-cash-acct").onsubmit = async e => {
      e.preventDefault();
      const f = e.target;
      try {
        await api("/api/accounts", {
          method: "POST",
          body: JSON.stringify({
            name: f.name.value.trim(),
            account_type: f.account_type.value,
            currency: f.currency.value,
          }),
        });
        closeActionDialog();
        toast(t("conn.cash_created"));
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
}

function goToConnectionsAdd() {
  closeActionDialog();
  state.page = "accounts";
  render();
  setTimeout(() => document.getElementById("btn-add-connection")?.click(), 0);
}

async function openAnalyticsDrilldown({ title, subtitleExtra = "", dateFrom, dateTo, categoryId = null, weekdayIdx = null, merchantName = null, onJump }) {
  const periodLabel = dateFrom && dateTo ? `${dateFrom} → ${dateTo}` : state.month;
  openActionDialog(
    title,
    subtitleExtra ? `${subtitleExtra} · ${periodLabel}` : periodLabel,
    `<div id="an-dd-body" class="tx-sub" style="padding:12px 0">${esc(t("analytics.loading_tx"))}</div>
     <div class="u-row-end" style="margin-top:14px;padding-top:12px;border-top:1px solid var(--line-soft);justify-content:space-between;align-items:center">
       <button type="button" class="text-link" id="an-dd-jump" data-no-i18n>${esc(t("analytics.open_in_activity"))}</button>
       <button type="button" class="ctl" id="an-dd-close" data-no-i18n>${esc(t("drawer.cancel") === "取消" ? "关闭" : (t("drawer.cancel") === "Annuleren" ? "Sluiten" : "Close"))}</button>
     </div>`,
    dlg => {
      dlg.querySelector("#an-dd-close").onclick = closeActionDialog;
      dlg.querySelector("#an-dd-jump").onclick = async () => {
        closeActionDialog();
        if (onJump) await onJump();
      };
    },
  );
  try {
    const q = new URLSearchParams();
    if (dateFrom && dateTo) {
      q.set("date_from", dateFrom);
      q.set("date_to", dateTo);
    } else {
      q.set("month", state.month);
    }
    if (state.account !== "all") q.set("account_id", state.account);
    const resp = await api(`/api/transactions?${q}`);
    const allRows = resp?.transactions || [];
    const matched = [];
    for (const tx of allRows) {
      if (tx.is_transfer) continue;
      if (tx.amount > 0 && tx.repaid_receivables?.length) continue;
      if (weekdayIdx !== null) {
        const dp = String(tx.booked_at || "").slice(0, 10).split("-").map(Number);
        if (dp.length !== 3) continue;
        const wd = (new Date(dp[0], dp[1] - 1, dp[2]).getDay() + 6) % 7;
        if (wd !== weekdayIdx) continue;
        if (tx.amount >= 0) continue;
      }
      if (merchantName !== null) {
        const mName = String(tx.merchant_name || "").trim() || "Unknown";
        const mNote = String(tx.note || "").trim();
        if (!mName.toLowerCase().includes(merchantName.toLowerCase()) && !mNote.toLowerCase().includes(merchantName.toLowerCase())) continue;
        if (tx.amount >= 0) continue;
      }
      if (!categoryId) {
        const spendOnly = weekdayIdx !== null || merchantName !== null || (dateFrom && dateTo && dateFrom === dateTo);
        if (tx.splits?.length) {
          const excludedLoans = tx.splits.filter(s => s.is_loan && s.amount < 0);
          const loanSum = excludedLoans.reduce((acc, s) => acc + Math.abs(Number(s.amount || 0)), 0);
          const kept = tx.splits.filter(s => {
            if (s.is_loan && s.amount < 0) return false;
            if (!state.analyticsIncludeTrips && (s.event_id || tx.event_id)) return false;
            if (spendOnly && s.amount >= 0) return false;
            return true;
          });
          if (!kept.length) continue;
          const splitSum = kept.reduce((acc, s) => acc + Number(s.amount || 0), 0);
          matched.push({ tx, dispAmt: splitSum, isSplit: true, excludedLoanAmt: loanSum });
          continue;
        }
        if (spendOnly && tx.amount >= 0) continue;
        if (!state.analyticsIncludeTrips && tx.event_id) continue;
        matched.push({ tx, dispAmt: tx.amount, isSplit: false, excludedLoanAmt: 0 });
        continue;
      }
      if (tx.splits?.length) {
        const hitSplits = tx.splits.filter(s => {
          if (s.is_loan && s.amount < 0) return false;
          if (!state.analyticsIncludeTrips && (s.event_id || tx.event_id)) return false;
          return (s.category_id || "other") === categoryId && s.amount < 0;
        });
        if (hitSplits.length) {
          const splitSum = hitSplits.reduce((acc, s) => acc + Number(s.amount || 0), 0);
          const excludedLoans = tx.splits.filter(s => s.is_loan && s.amount < 0);
          const loanSum = excludedLoans.reduce((acc, s) => acc + Math.abs(Number(s.amount || 0)), 0);
          matched.push({ tx, dispAmt: splitSum, isSplit: true, excludedLoanAmt: loanSum });
        }
      } else if (tx.amount < 0) {
        if (!state.analyticsIncludeTrips && tx.event_id) continue;
        if ((tx.category_id || "other") === categoryId) {
          matched.push({ tx, dispAmt: tx.amount, isSplit: false, excludedLoanAmt: 0 });
        }
      }
    }
    const body = document.getElementById("an-dd-body");
    if (!body) return;
    if (!matched.length) {
      body.innerHTML = `<div class="tx-sub" style="padding:18px 0;text-align:center">${esc(t("analytics.no_matching_tx"))}</div>`;
      return;
    }
    const subEl = document.getElementById("ad-sub");
    if (subEl) subEl.textContent = `${subtitleExtra ? `${subtitleExtra} · ` : ""}${t("analytics.tx_summary", { n: matched.length, period: periodLabel })}`;

    // Multi-month category trend chart inside drilldown popup when window > 1 month
    let catTrendHtml = "";
    const trendMonths = (state.analytics?.monthly_trend || []).map(x => x.month);
    if (categoryId && trendMonths.length > 1) {
      const mTotals = new Map(trendMonths.map(m => [m, 0]));
      for (const { tx, dispAmt } of matched) {
        const ym = String(tx.booked_at || "").slice(0, 7);
        if (mTotals.has(ym)) mTotals.set(ym, mTotals.get(ym) + Math.abs(Number(dispAmt || 0)));
      }
      const series = trendMonths.map(m => ({ label: m, monthShort: fmtMonthShort(m), spend: Math.round(mTotals.get(m) * 100) / 100 }));
      const catColor = (state.analytics?.category_breakdown || []).find(c => c.id === categoryId)?.color || catById(categoryId)?.color || "var(--accent-fill)";
      catTrendHtml = `<div style="margin:0 0 12px;padding:10px 12px;border:1px solid var(--line-soft);border-radius:10px;background:var(--bg)">
        <div class="chart-wrap">
          <div class="chart-tooltip" id="an-dd-tip"></div>
          ${renderMiniBarSvg(series, s => s.monthShort, s => s.spend, true, (s, _i, v) => `data-dd-month="${esc(s.label)}" data-dd-amt="${v}"`, { width: 460, height: 140, maxBarW: 32, color: catColor, mutedColor: "color-mix(in srgb, " + catColor + " 40%, var(--surface-2))" })}
        </div>
      </div>`;
    }

    body.innerHTML = `${catTrendHtml}<div style="max-height:${catTrendHtml ? "40vh" : "52vh"};overflow-y:auto;margin:0 -4px;padding:0 4px">
      ${matched.map(({ tx, dispAmt, isSplit, excludedLoanAmt }) => {
        const tm = extractTxTime(tx);
        const loanNote = excludedLoanAmt > 0
          ? ` · ${tr("excl. loan")} ${fmt(excludedLoanAmt, false, tx.currency)}`
          : "";
        return `<div class="list-row" style="cursor:pointer;padding:9px 4px;border-radius:6px" data-dd-open-tx="${tx.id}">
          <div style="min-width:0;flex:1">
            <div style="font-weight:600;color:var(--ink);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(tx.note || tx.merchant_name)}${isSplit ? ` <span class="tag" style="margin-left:4px;font-size:11px">split</span>` : ""}</div>
            <div class="tx-sub num">${esc(String(tx.booked_at || "").slice(0, 10))}${tm ? ` ${esc(tm)}` : ""} · ${esc(tx.account_name)}${loanNote}</div>
          </div>
          <strong class="num" style="color:${dispAmt >= 0 ? "var(--good)" : "var(--ink)"};margin-left:10px;white-space:nowrap">${fmt(dispAmt, true, tx.currency)}</strong>
        </div>`;
      }).join("")}
    </div>`;
    const ddTip = document.getElementById("an-dd-tip");
    body.querySelectorAll("[data-dd-month]").forEach(g => {
      g.onmouseenter = () => {
        if (!ddTip) return;
        const amt = Number(g.dataset.ddAmt || 0);
        ddTip.innerHTML = `<div class="tt-title">${esc(g.dataset.ddMonth)}</div>
          <div class="tt-row"><span>${esc(t("analytics.current_period") === "当前周期" ? "支出" : "Spend")}</span><strong class="num">${fmt(amt)}</strong></div>`;
        ddTip.classList.add("show");
      };
      g.onmouseleave = () => ddTip?.classList.remove("show");
    });
    body.querySelectorAll("[data-dd-open-tx]").forEach(row => {
      row.onclick = async () => {
        const txId = Number(row.dataset.ddOpenTx);
        closeActionDialog();
        await jumpToTransaction(txId);
      };
    });
  } catch (err) {
    const body = document.getElementById("an-dd-body");
    if (body) body.innerHTML = `<div class="tx-sub" style="color:var(--danger);padding:12px 0">${esc(err.message)}</div>`;
  }
}

function openAddTxModal() {
  const allActive = (state.accountsList?.length ? state.accountsList : (state.dashboard?.accounts || []))
    .filter(a => a.is_active !== false);
  const manualAccts = allActive.filter(a => !a.provider || a.provider === "manual");
  const hidSynced = allActive.length > manualAccts.length;
  const baseCur = state.settings?.base_currency || "EUR";

  if (!manualAccts.length) {
    openActionDialog(t("tx.add_title"), t("tx.add_sub"), `
      <div class="stack u-gap-12" data-no-i18n>
        <div class="guide-box">
          <strong>${esc(t("tx.no_manual_title"))}</strong>
          <p class="tx-sub" style="margin:4px 0 0">${esc(t("tx.no_manual_desc"))}</p>
        </div>
        <div class="u-row-end">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
          <button class="ctl primary" type="button" id="tx-go-conn">${esc(t("tx.go_connections"))}</button>
        </div>
      </div>`, () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("tx-go-conn").onclick = goToConnectionsAdd;
    });
    return;
  }

  const defaultAcctId = (state.account && state.account !== "all" && manualAccts.some(a => a.id === state.account))
    ? state.account
    : manualAccts[0].id;

  openActionDialog(t("tx.add_title"), t("tx.add_sub"), `
    <form id="f-add-tx" class="stack u-gap-10" data-no-i18n>
      ${hidSynced ? `<div class="tx-sub" style="padding:7px 10px;border-radius:8px;background:var(--surface);color:var(--ink-2)">${esc(t("tx.manual_only_hint"))}</div>` : ""}
      <label class="field">${esc(t("tx.merchant"))}<input name="merchant" required placeholder="${esc(t("tx.merchant_ph"))}"></label>
      <div class="grid-2">
        <label class="field">${esc(t("tx.amount_hint"))}<input name="amount" type="number" step="0.01" required value="-25.00"></label>
        <label class="field">${esc(t("tx.date"))}<input name="date" type="date" required value="${new Date().toISOString().slice(0, 10)}"></label>
      </div>
      <div class="grid-2">
        <label class="field">${esc(t("tx.account"))}
          <select name="acct_id" id="tx-acct-select">
            ${manualAccts.map(a => `<option value="${esc(a.id)}" ${a.id === defaultAcctId ? "selected" : ""}>${esc(a.name)} (${esc(a.currency || baseCur)})</option>`).join("")}
            <option value="__connections__">${esc(t("tx.new_acct_conn_opt"))}</option>
          </select>
        </label>
        <label class="field">${esc(t("tx.category_auto"))}<select name="cat"><option value="">${esc(getLang() === "zh" ? "自动匹配规则" : (getLang() === "nl" ? "Automatische regels" : "Auto-match rules"))}</option>${state.categories.map(c => `<option value="${esc(c.id)}">${esc(tr(c.name))}</option>`).join("")}</select></label>
      </div>
      <div style="display:flex;justify-content:flex-end;gap:8px;margin-top:4px"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("drawer.save_changes"))}</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    const sel = document.getElementById("tx-acct-select");
    sel.onchange = () => {
      if (sel.value === "__connections__") goToConnectionsAdd();
    };
    document.getElementById("f-add-tx").onsubmit = async e => {
      e.preventDefault();
      const f = e.target;
      if (sel.value === "__connections__") {
        goToConnectionsAdd();
        return;
      }
      try {
        await api("/api/transactions", {
          method: "POST",
          body: JSON.stringify({
            account_id: sel.value,
            booked_at: f.date.value,
            merchant_name: f.merchant.value,
            amount: Number(f.amount.value),
            category_id: f.cat.value || null,
          }),
        });
        closeActionDialog();
        state.month = cycleMonthForDate(f.date.value, state.settings?.month_start_day || 1);
        toast(t("tx.saved"));
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
}

async function jumpToTransaction(txId) {
  let tx = (state.txData.transactions || []).find(x => x.id === txId);
  if (tx) {
    openTxDrawer(txId);
    return;
  }
  // Widen query temporarily if transaction is outside current month filter
  try {
    const resp = await api("/api/transactions?mode=custom&date_from=2000-01-01&date_to=2099-12-31");
    const hit = (resp.transactions || []).find(x => x.id === txId);
    if (hit) {
      state.dateMode = "cycle";
      state.month = cycleMonthForDate(hit.booked_at || localIsoToday(), state.settings?.month_start_day || 1);
      state.account = "all";
      state.page = "transactions";
      await loadAll();
      openTxDrawer(txId);
      return;
    }
  } catch (_) {}
  toast("Transaction not found");
}

function openRepayModal(rec) {
  if (!rec) return;
  openActionDialog(t("rec.repay_title"), `${rec.borrower_name} · ${fmt(rec.amount, false, rec.currency)}`, `
    <form id="f-repay-rec" class="stack u-gap-12" data-no-i18n>
      <div class="stack" style="gap:6px">
        <label class="switch"><input type="radio" name="repay_mode" value="tx" checked> <strong>${esc(t("rec.repay_mode_tx"))}</strong></label>
        <div id="repay-tx-box">
          <select class="mini-select" name="repaid_tx_id" id="repay-tx-sel" style="width:100%"><option value="">Loading…</option></select>
        </div>
      </div>
      <div class="stack" style="gap:6px;padding-top:8px;border-top:1px solid var(--line-soft)">
        <label class="switch"><input type="radio" name="repay_mode" value="manual"> <strong>${esc(t("rec.repay_mode_manual"))}</strong></label>
        <div id="repay-manual-box" class="grid-2" style="display:none;gap:8px">
          <label class="field">${esc(t("rec.repay_date"))}<input name="repaid_at" type="date" value="${new Date().toISOString().slice(0, 10)}"></label>
          <label class="field">${esc(t("rec.repay_note"))}<input name="repaid_note" placeholder="Cash / bank"></label>
        </div>
      </div>
      <div class="u-row-end">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
        <button class="ctl primary" type="submit">${esc(t("rec.mark_repaid"))}</button>
      </div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    const txBox = document.getElementById("repay-tx-box");
    const manBox = document.getElementById("repay-manual-box");
    document.querySelectorAll('input[name="repay_mode"]').forEach(r => {
      r.onchange = () => {
        const isTx = document.querySelector('input[name="repay_mode"]:checked').value === "tx";
        txBox.style.display = isTx ? "" : "none";
        manBox.style.display = isTx ? "none" : "";
      };
    });
    api("/api/receivables/candidates").then(cands => {
      const sel = document.getElementById("repay-tx-sel");
      if (!sel) return;
      const sorted = (cands || []).slice().sort((a, b) => Math.abs(a.amount - rec.amount) - Math.abs(b.amount - rec.amount));
      sel.innerHTML = sorted.length
        ? sorted.map(tx => `<option value="${tx.id}">${esc(tx.booked_at)} · ${esc(tx.note || tx.merchant_name)} (${fmt(tx.amount, true, tx.currency)})${Math.abs(tx.amount - rec.amount) < 0.01 ? " ★" : ""}</option>`).join("")
        : `<option value="">No incoming transactions found</option>`;
    }).catch(() => {});
    document.getElementById("f-repay-rec").onsubmit = async e => {
      e.preventDefault();
      const f = e.target;
      const isTx = document.querySelector('input[name="repay_mode"]:checked').value === "tx";
      try {
        const body = isTx
          ? { repaid_transaction_id: f.repaid_tx_id.value ? Number(f.repaid_tx_id.value) : null }
          : { repaid_at: f.repaid_at.value, repaid_note: f.repaid_note.value };
        if (isTx && !body.repaid_transaction_id) {
          toast("Select an incoming transaction or switch to manual");
          return;
        }
        await api(`/api/receivables/${rec.id}/repay`, { method: "POST", body: JSON.stringify(body) });
        closeActionDialog();
        toast(t("rec.status_repaid"));
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
}

function openAddReceivableModal() {
  const baseCur = state.settings?.base_currency || "EUR";
  openActionDialog(t("rec.add_title"), t("rec.add_sub"), `
    <form id="f-add-rec" class="stack u-gap-10" data-no-i18n>
      <label class="field">${esc(t("rec.borrower"))}<input name="borrower_name" required placeholder="${esc(t("rec.borrower_ph"))}"></label>
      <div class="grid-3" style="gap:8px">
        <label class="field">${esc(t("tx.amount_hint"))}<input name="amount" type="number" step="0.01" min="0.01" required></label>
        <label class="field">${esc(t("tx.currency"))}<select name="currency">${["EUR", "USD", "GBP", "CNY", "CHF", "JPY"].map(c => `<option value="${c}" ${c === baseCur ? "selected" : ""}>${c}</option>`).join("")}</select></label>
        <label class="field">${esc(t("rec.lent_date"))}<input name="lent_date" type="date" required value="${new Date().toISOString().slice(0, 10)}"></label>
      </div>
      <label class="field">${esc(t("rec.repay_note"))}<input name="note" placeholder="Dinner / tickets / deposit"></label>
      <div class="u-row-end">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
        <button class="ctl primary" type="submit">${esc(t("drawer.save_changes"))}</button>
      </div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-add-rec").onsubmit = async e => {
      e.preventDefault();
      const f = e.target;
      try {
        await api("/api/receivables", {
          method: "POST",
          body: JSON.stringify({
            borrower_name: f.borrower_name.value.trim(),
            amount: Number(f.amount.value),
            currency: f.currency.value,
            lent_date: f.lent_date.value,
            note: f.note.value.trim(),
          }),
        });
        closeActionDialog();
        toast("Saved");
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
}

function openTxDrawer(id) {
  const tx = state.txData.transactions.find(t => t.id === id);
  if (!tx) return;
  state.activeTxId = id;
  document.getElementById("tx-drawer-title").textContent = tx.merchant_name;
  const txTime = extractTxTime(tx);
  document.getElementById("tx-drawer-sub").textContent = `${String(tx.booked_at || "").slice(0, 10)}${txTime ? ` ${txTime}` : ""} · ${tx.account_name} · ${fmt(tx.amount, true, tx.currency)}`;
  document.getElementById("tx-note").value = tx.note || "";
  document.getElementById("tx-cat").innerHTML = state.categories.map(c => `<option value="${esc(c.id)}" ${tx.category_id === c.id ? "selected" : ""}>${esc(tr(c.name))}</option>`).join("");
  document.getElementById("tx-trip").innerHTML = `<option value="">${esc(t("drawer.no_trip"))}</option>` + state.events.map(e => `<option value="${e.id}" ${tx.event_id === e.id ? "selected" : ""}>${esc(e.name)}</option>`).join("");
  document.getElementById("tx-rec").checked = !!tx.is_recurring;

  const xferBox = document.getElementById("tx-transfer-container");
  if (xferBox) {
    const otherAccts = (state.accountsList || []).filter(a => a.is_active && a.id !== tx.account_id);
    if (tx.linked_transfer_tx_id) {
      xferBox.style.display = "";
      xferBox.innerHTML = `
        <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap" data-no-i18n>
          <strong style="font-size:12.5px;color:var(--good)">⇄ ${esc(t("xfer.linked_to", { acct: tx.linked_transfer_account_name || "Account" }))}</strong>
          <button type="button" class="ctl sm ghost" id="tx-xfer-unlink">${esc(t("xfer.unlink"))}</button>
        </div>`;
      document.getElementById("tx-xfer-unlink").onclick = async () => {
        try {
          await api(`/api/transactions/${tx.id}/link-transfer`, { method: "DELETE" });
          toast(t("xfer.unlinked_toast"));
          await loadAll();
          openTxDrawer(tx.id);
        } catch (err) { toast(err.message); }
      };
    } else if (otherAccts.length) {
      xferBox.style.display = "";
      xferBox.innerHTML = `
        <div class="stack" style="gap:8px" data-no-i18n>
          <div>
            <strong style="font-size:12.5px">${esc(t("xfer.drawer_title"))}</strong>
            <div class="tx-sub" style="margin-top:2px">${esc(t("xfer.drawer_sub"))}</div>
          </div>
          <label class="field" style="gap:4px">${esc(t("xfer.target_label"))}
            <select class="mini-select" id="tx-xfer-target" style="width:100%">
              ${otherAccts.map(a => `<option value="${esc(a.id)}">${esc(a.name)} (${esc(tr(a.provider))} · ${esc(a.currency)})</option>`).join("")}
            </select>
          </label>
          <label class="switch" style="font-size:12px">
            <input type="checkbox" id="tx-xfer-save-rule">
            <span>${esc(t("xfer.save_rule"))}</span>
          </label>
          <input class="input" id="tx-xfer-pattern" value="${esc(tx.merchant_name)}" style="height:30px;padding:0 8px;display:none">
          <div style="display:flex;justify-content:flex-end">
            <button type="button" class="ctl sm primary" id="tx-xfer-link-btn">${esc(t("xfer.link_btn"))}</button>
          </div>
        </div>`;
      const srCb = document.getElementById("tx-xfer-save-rule");
      const patInp = document.getElementById("tx-xfer-pattern");
      srCb.onchange = () => { patInp.style.display = srCb.checked ? "" : "none"; };
      document.getElementById("tx-xfer-link-btn").onclick = async () => {
        const target_account_id = document.getElementById("tx-xfer-target").value;
        const save_rule = srCb.checked;
        const pattern = save_rule ? patInp.value.trim() : "";
        try {
          await api(`/api/transactions/${tx.id}/link-transfer`, {
            method: "POST",
            body: JSON.stringify({ target_account_id, save_rule, pattern, is_regex: false }),
          });
          toast(save_rule ? t("xfer.rule_saved_toast") : t("xfer.linked_toast"));
          await loadAll();
          openTxDrawer(tx.id);
        } catch (err) { toast(err.message); }
      };
    } else {
      xferBox.style.display = "none";
      xferBox.innerHTML = "";
    }
  }

  const refundBox = document.getElementById("tx-refund-container");
  if (tx.amount > 0) {
    refundBox.style.display = "";
    refundBox.innerHTML = `<div class="tx-sub">${esc(t("drawer.refund_loading"))}</div>`;
    api("/api/reimbursements/purchases").then(purchases => {
      state.reimbursementPurchases = purchases || [];
      if (state.activeTxId !== id) return;
      const linkedLoans = tx.repaid_receivables || [];
      const openLoans = (state.receivablesData?.receivables || []).filter(r => r.status === "open");
      const loanHtml = linkedLoans.length ? `
        <div style="margin-top:10px;padding-top:10px;border-top:1px solid var(--line-soft)" data-no-i18n>
          <strong style="font-size:12.5px;color:var(--good)">✓ ${esc(t("rec.repay_panel_title"))}</strong>
          ${linkedLoans.map(l => `<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-top:6px;flex-wrap:wrap">
            <span class="tx-sub">${esc(l.borrower_name)} · ${fmt(l.amount, false, l.currency)}${l.source_transaction_id ? ` · <button type="button" class="text-link" data-drawer-jump="${l.source_transaction_id}" style="font-size:12px">← ${esc(t("rec.view_source"))} (${esc(l.source_tx_date || "")})</button>` : ""}</span>
            <button type="button" class="ctl sm ghost" data-drawer-reopen="${l.id}">${esc(t("rec.reopen"))}</button>
          </div>`).join("")}
        </div>
      ` : (openLoans.length ? `
        <div style="margin-top:10px;padding-top:10px;border-top:1px solid var(--line-soft)" data-no-i18n>
          <strong style="font-size:12.5px">${esc(t("rec.repay_panel_title"))}</strong>
          <div class="tx-sub" style="margin:3px 0 6px">${esc(t("rec.repay_panel_link"))}</div>
          <div style="display:flex;gap:6px">
            <select class="mini-select" id="tx-repay-loan-sel" style="flex:1">
              <option value="">—</option>
              ${openLoans.slice().sort((a, b) => Math.abs(a.amount - tx.amount) - Math.abs(b.amount - tx.amount)).map(r => `<option value="${r.id}">${esc(r.borrower_name)} · ${fmt(r.amount, false, r.currency)} (${esc(r.lent_date)})${Math.abs(r.amount - tx.amount) < 0.01 ? " ★" : ""}</option>`).join("")}
            </select>
            <button type="button" class="ctl sm primary" id="tx-repay-loan-btn">${esc(t("rec.repay_panel_btn"))}</button>
          </div>
        </div>
      ` : "");
      refundBox.innerHTML = `
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px">
          <strong style="font-size:12.5px">${esc(t("drawer.refund_title"))}</strong>
          ${tx.refund_of_transaction_id ? `<button type="button" class="ctl sm ghost" id="tx-refund-unlink">${esc(t("drawer.refund_unlink"))}</button>` : ""}
        </div>
        <select class="mini-select" id="tx-refund-select" style="width:100%">
          <option value="">${esc(t("drawer.refund_none"))}</option>
          ${state.reimbursementPurchases.map(p => `<option value="${p.id}" ${tx.refund_of_transaction_id === p.id ? "selected" : ""}>${esc(p.booked_at)} · ${esc(p.note || p.merchant_name)} (${fmt(p.amount, true, p.currency)})</option>`).join("")}
        </select>
        ${loanHtml}
      `;
      refundBox.querySelectorAll("[data-drawer-jump]").forEach(b => {
        b.onclick = () => { closeDrawers(); jumpToTransaction(Number(b.dataset.drawerJump)); };
      });
      refundBox.querySelectorAll("[data-drawer-reopen]").forEach(b => {
        b.onclick = async () => {
          try {
            await api(`/api/receivables/${b.dataset.drawerReopen}/reopen`, { method: "POST" });
            toast(t("rec.status_open"));
            await loadAll();
            openTxDrawer(tx.id);
          } catch (err) { toast(err.message); }
        };
      });
      const rbtn = document.getElementById("tx-repay-loan-btn");
      if (rbtn) rbtn.onclick = async () => {
        const rid = document.getElementById("tx-repay-loan-sel").value;
        if (!rid) return;
        try {
          await api(`/api/receivables/${rid}/repay`, { method: "POST", body: JSON.stringify({ repaid_transaction_id: tx.id }) });
          toast(t("rec.status_repaid"));
          await loadAll();
          openTxDrawer(tx.id);
        } catch (err) { toast(err.message); }
      };
      const unlinkBtn = document.getElementById("tx-refund-unlink");
      if (unlinkBtn) {
        unlinkBtn.onclick = async () => {
          try {
            await api("/api/refunds/unlink", { method: "POST", body: JSON.stringify({ refund_id: tx.id }) });
            toast("Refund link removed");
            tx.refund_of_transaction_id = null;
            openTxDrawer(tx.id);
            await loadAll();
          } catch (err) { toast(err.message); }
        };
      }
    }).catch(() => {
      if (state.activeTxId === id) refundBox.innerHTML = `<div class="tx-sub">${esc(t("drawer.refund_error"))}</div>`;
    });
  } else {
    refundBox.style.display = "none";
    refundBox.innerHTML = "";
  }

  state.splitMode = !!(tx.splits && tx.splits.length);
  state.splitDraft = state.splitMode
    ? tx.splits.map(s => ({
        category_id: s.category_id,
        amount: s.amount,
        note: s.note || "",
        is_loan: Boolean(s.is_loan),
        borrower_name: s.borrower_name || "",
        receivable_id: s.loan?.id || null,
        loan: s.loan || null,
      }))
    : [
        { category_id: tx.category_id, amount: Number((tx.amount * 0.5).toFixed(2)), is_loan: false, borrower_name: "", receivable_id: null, loan: null },
        { category_id: "other", amount: Number((tx.amount - Number((tx.amount * 0.5).toFixed(2))).toFixed(2)), is_loan: false, borrower_name: "", receivable_id: null, loan: null },
      ];

  const round2 = v => {
    const n = Number(v);
    return Number.isFinite(n) ? Number(n.toFixed(2)) : 0;
  };
  const renderSplits = () => {
    const sum = state.splitDraft.reduce((s, r) => s + Number(r.amount || 0), 0);
    const rem = round2(tx.amount - sum);
    const ok = Math.abs(rem) < 0.01;
    document.getElementById("tx-split-container").innerHTML = `
      <label class="switch" style="color:var(--ink)"><input type="checkbox" id="sp-toggle" ${state.splitMode ? "checked" : ""}> <strong>${esc(t("drawer.split_toggle"))}</strong></label>
      ${state.splitMode ? `
        <div id="sp-rem" style="margin-top:8px;font-size:12px;font-weight:600;color:${ok ? "var(--good)" : "var(--danger)"}">${esc(t("drawer.remaining"))}: ${fmtRaw(rem, true)} ${ok ? "✓" : ""}</div>
        <div style="margin-top:6px;display:grid;gap:8px">
          ${state.splitDraft.map((r, i) => `<div style="padding:8px;border-radius:8px;border:1px solid var(--line-soft);background:var(--bg)">
            <div style="display:grid;grid-template-columns:1fr 88px 24px;gap:6px;align-items:center">
              ${r.is_loan
                ? `<input class="mini-select" type="text" data-sp-borrower="${i}" placeholder="${esc(t("rec.borrower_ph"))}" value="${esc(r.borrower_name || "")}">`
                : `<select class="mini-select" data-sp-cat="${i}">${state.categories.map(c => `<option value="${esc(c.id)}" ${r.category_id === c.id ? "selected" : ""}>${esc(tr(c.name))}</option>`).join("")}</select>`}
              <input class="mini-select num" type="number" step="0.01" data-sp-amt="${i}" value="${r.amount}">
              <button type="button" class="icon-btn" data-sp-del="${i}" aria-label="${esc(t("drawer.remove_line"))}" style="font-size:16px">×</button>
            </div>
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-top:6px;flex-wrap:wrap" data-no-i18n>
              ${tx.amount < 0 ? `<label class="switch" style="font-size:12px;color:var(--ink-2)"><input type="checkbox" data-sp-loan="${i}" ${r.is_loan ? "checked" : ""}> ${esc(t("rec.split_loan"))}</label>` : `<span></span>`}
              ${r.loan ? (r.loan.status === "repaid"
                ? (r.loan.repaid_transaction_id
                  ? `<button type="button" class="text-link" data-sp-jump="${r.loan.repaid_transaction_id}" style="font-size:11.5px;color:var(--good)">✓ ${esc(t("rec.status_repaid"))} · ${esc(t("rec.view_repay"))} (${esc(r.loan.repaid_tx_date || "")}) →</button>`
                  : `<span class="tag ok" style="font-size:11px">✓ ${esc(t("rec.manual_repaid"))} · ${esc(r.loan.repaid_at || "")}</span>`)
                : `<button type="button" class="text-link" data-sp-repay="${r.loan.id}" style="font-size:11.5px;color:var(--warn)">${esc(t("rec.status_open"))} · ${esc(t("rec.mark_repaid"))} →</button>`) : ""}
            </div>
          </div>`).join("")}
        </div>
        <button class="ctl sm" type="button" id="sp-add" style="margin-top:8px">${esc(t("drawer.add_line"))}</button>
      ` : ""}`;
    document.getElementById("sp-toggle").onchange = e => { state.splitMode = e.target.checked; renderSplits(); };
    if (state.splitMode) {
      const rebalanceFrom = idx => {
        const len = state.splitDraft.length;
        if (len < 2) return;
        const targetIdx = idx === len - 1 ? len - 2 : len - 1;
        const othersSum = state.splitDraft.reduce((s, r, j) => (j === targetIdx ? s : s + Number(r.amount || 0)), 0);
        const balanced = round2(tx.amount - othersSum);
        state.splitDraft[targetIdx].amount = balanced;
        const targetInp = document.querySelector(`[data-sp-amt="${targetIdx}"]`);
        if (targetInp) targetInp.value = String(balanced);
        const newSum = state.splitDraft.reduce((s, r) => s + Number(r.amount || 0), 0);
        const newRem = round2(tx.amount - newSum);
        const newOk = Math.abs(newRem) < 0.01;
        const remEl = document.getElementById("sp-rem");
        if (remEl) {
          remEl.style.color = newOk ? "var(--good)" : "var(--danger)";
          remEl.textContent = `${t("drawer.remaining")}: ${fmtRaw(newRem, true)} ${newOk ? "✓" : ""}`;
        }
      };
      document.querySelectorAll("[data-sp-cat]").forEach(s => { s.onchange = () => { state.splitDraft[Number(s.dataset.spCat)].category_id = s.value; }; });
      document.querySelectorAll("[data-sp-borrower]").forEach(inp => { inp.oninput = () => { state.splitDraft[Number(inp.dataset.spBorrower)].borrower_name = inp.value; }; });
      document.querySelectorAll("[data-sp-loan]").forEach(cb => {
        cb.onchange = () => {
          const item = state.splitDraft[Number(cb.dataset.spLoan)];
          item.is_loan = cb.checked;
          if (cb.checked) item.category_id = "other";
          renderSplits();
        };
      });
      document.querySelectorAll("[data-sp-amt]").forEach(inp => {
        const idx = Number(inp.dataset.spAmt);
        inp.oninput = () => {
          if (inp.value === "" || inp.value === "-" || inp.value === ".") return;
          const val = Number(inp.value);
          if (!Number.isFinite(val)) return;
          state.splitDraft[idx].amount = val;
          rebalanceFrom(idx);
        };
        inp.onchange = () => {
          state.splitDraft[idx].amount = round2(inp.value);
          rebalanceFrom(idx);
          renderSplits();
        };
      });
      document.querySelectorAll("[data-sp-del]").forEach(b => {
        b.onclick = () => {
          if (state.splitDraft.length > 2) {
            state.splitDraft.splice(Number(b.dataset.spDel), 1);
            rebalanceFrom(0);
            renderSplits();
          }
        };
      });
      document.querySelectorAll("[data-sp-jump]").forEach(b => { b.onclick = () => { closeDrawers(); jumpToTransaction(Number(b.dataset.spJump)); }; });
      document.querySelectorAll("[data-sp-repay]").forEach(b => {
        b.onclick = () => {
          const rec = (state.receivablesData?.receivables || []).find(x => x.id === Number(b.dataset.spRepay));
          closeDrawers();
          if (rec) openRepayModal(rec);
        };
      });
      const add = document.getElementById("sp-add");
      if (add) add.onclick = () => {
        const curSum = state.splitDraft.reduce((s, r) => s + Number(r.amount || 0), 0);
        const defaultAmt = round2(tx.amount - curSum);
        state.splitDraft.push({ category_id: "other", amount: defaultAmt, is_loan: false, borrower_name: "", receivable_id: null, loan: null });
        renderSplits();
      };
    }
  };
  renderSplits();
  lastFocusedBeforeDrawer = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  document.getElementById("scrim").classList.add("open");
  const drawerEl = document.getElementById("tx-drawer");
  drawerEl.classList.add("open");
  drawerEl.setAttribute("aria-hidden", "false");
  const drawerClose = document.getElementById("tx-drawer-close");
  if (drawerClose) drawerClose.focus();
}

function bindEvents() {
  document.querySelectorAll("[data-nav]").forEach(b => {
    b.onclick = () => {
      state.page = b.dataset.nav;
      render();
      if (state.page === "mcpSettings" && !state.mcpBlockedRemote) {
        Promise.all([
          api("/api/mcp/status").catch(() => null),
          api("/api/mcp/external-assets").catch(() => null),
        ]).then(([ms, ext]) => {
          if (ms) state.mcpStatus = ms;
          if (ext) state.externalAssetsData = ext;
          if (state.page === "mcpSettings") render();
        });
      }
    };
  });
  document.querySelectorAll("[data-recf]").forEach(b => { b.onclick = () => { state.recFilter = b.dataset.recf; render(); }; });
  const addRecBtn = document.getElementById("add-rec-btn");
  if (addRecBtn) addRecBtn.onclick = openAddReceivableModal;
  document.querySelectorAll("[data-repay-rec]").forEach(b => {
    b.onclick = () => {
      const rec = (state.receivablesData?.receivables || []).find(x => x.id === Number(b.dataset.repayRec));
      if (rec) openRepayModal(rec);
    };
  });
  document.querySelectorAll("[data-reopen-rec]").forEach(b => {
    b.onclick = async () => {
      try {
        await api(`/api/receivables/${b.dataset.reopenRec}/reopen`, { method: "POST" });
        toast(t("rec.status_open"));
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-del-rec]").forEach(b => {
    b.onclick = async () => {
      try {
        await api(`/api/receivables/${b.dataset.delRec}`, { method: "DELETE" });
        toast("Deleted");
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-jump-tx]").forEach(b => {
    b.onclick = () => jumpToTransaction(Number(b.dataset.jumpTx));
  });

  const of = document.getElementById("open-features"); if (of) of.onclick = openFeatures;
  const ot = document.getElementById("open-todo"); if (ot) ot.onclick = openTodoModal;
  const otm = document.getElementById("open-todo-mobile"); if (otm) otm.onclick = openTodoModal;
  const btnSbToggle = document.getElementById("btn-sidebar-toggle");
  if (btnSbToggle) btnSbToggle.onclick = () => {
    const next = localStorage.getItem("finora_sidebar_collapsed") !== "1";
    localStorage.setItem("finora_sidebar_collapsed", next ? "1" : "0");
    render();
  };
  const sLock = document.getElementById("sidebar-lock");
  if (sLock) sLock.onclick = () => triggerScreenLock("Locked");
  const btnLockScreen = document.getElementById("btn-lock-screen");
  if (btnLockScreen) btnLockScreen.onclick = () => triggerScreenLock("Locked");
  const salSel = document.getElementById("screen-autolock-sel");
  if (salSel) salSel.onchange = async () => {
    try {
      const mins = Number(salSel.value);
      await api("/api/vault/settings", { method: "PUT", body: JSON.stringify({ auto_lock_minutes: mins }) });
      state.authStatus.auto_lock_minutes = mins;
      if (state.vaultStatus) state.vaultStatus.auto_lock_minutes = mins;
      lastActivityMs = Date.now();
      toast(mins ? `Auto-lock set to ${mins} min` : "Auto-lock turned off");
    } catch (err) { toast(err.message); }
  };
  const btnTidOn = document.getElementById("btn-touchid-enable");
  if (btnTidOn) btnTidOn.onclick = async () => {
    try {
      const invoke = window.__TAURI__?.core?.invoke;
      if (!invoke) return toast("Touch ID is only available inside the macOS app");
      const user = state.authStatus?.username;
      if (!user) return toast("Sign in first");
      const enrolled = await api("/api/auth/biometric/enroll", {
        method: "POST",
        body: JSON.stringify({ device_label: "macOS Touch ID" }),
      });
      try {
        await invoke("touchid_save", { account: user, token: enrolled.unlock_token });
      } catch (kcErr) {
        await api("/api/auth/biometric", { method: "DELETE" }).catch(() => {});
        throw new Error(String(kcErr));
      }
      state.biometricStatus = { enabled: true, device_count: 1, supported_for_mode: true };
      toast("Touch ID unlock enabled");
      render();
    } catch (err) { toast(err.message || String(err)); }
  };
  const btnTidOff = document.getElementById("btn-touchid-disable");
  if (btnTidOff) btnTidOff.onclick = async () => {
    try {
      const invoke = window.__TAURI__?.core?.invoke;
      const user = state.authStatus?.username;
      if (invoke && user) await invoke("touchid_delete", { account: user }).catch(() => {});
      await api("/api/auth/biometric", { method: "DELETE" });
      state.biometricStatus = { enabled: false, device_count: 0, supported_for_mode: true };
      toast("Touch ID unlock turned off");
      render();
    } catch (err) { toast(err.message || String(err)); }
  };
  const af = document.getElementById("acct-filter"); if (af) af.onchange = () => { state.account = af.value; loadAll(); };
  const shiftMonth = delta => {
    const maxMonth = cycleMonthForDate(localIsoToday(), state.settings?.month_start_day || 1);
    const [y, m] = (state.month || localIsoToday().slice(0, 7)).split("-").map(Number);
    const d = new Date(y, (m || 1) - 1 + delta, 1);
    const nextYm = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
    if (nextYm > maxMonth) return;
    state.month = nextYm;
    state.monthPickerYear = d.getFullYear();
    state.monthPickerOpen = false;
    state.dateMode = "cycle";
    if (state.page === "analytics") state.analyticsRange = "period";
    loadAll();
  };
  const mpPrev = document.getElementById("btn-month-prev");
  if (mpPrev) mpPrev.onclick = () => shiftMonth(-1);
  const mpNext = document.getElementById("btn-month-next");
  if (mpNext) mpNext.onclick = () => shiftMonth(1);
  const mpToggle = document.getElementById("btn-month-picker");
  if (mpToggle) mpToggle.onclick = e => {
    e.stopPropagation();
    const [y] = (state.month || localIsoToday().slice(0, 7)).split("-").map(Number);
    state.monthPickerOpen = !state.monthPickerOpen;
    if (state.monthPickerOpen) state.monthPickerYear = y;
    render();
  };
  const mpYearPrev = document.getElementById("mp-year-prev");
  if (mpYearPrev) mpYearPrev.onclick = e => { e.stopPropagation(); state.monthPickerYear = (Number(state.monthPickerYear) || Number(state.month.slice(0, 4))) - 1; render(); };
  const mpYearNext = document.getElementById("mp-year-next");
  if (mpYearNext) mpYearNext.onclick = e => {
    e.stopPropagation();
    const maxYear = Number(cycleMonthForDate(localIsoToday(), state.settings?.month_start_day || 1).slice(0, 4));
    const nextY = (Number(state.monthPickerYear) || Number(state.month.slice(0, 4))) + 1;
    if (nextY > maxYear) return;
    state.monthPickerYear = nextY;
    render();
  };
  const mpJumpCur = document.getElementById("mp-jump-current");
  if (mpJumpCur) mpJumpCur.onclick = () => {
    const cur = cycleMonthForDate(localIsoToday(), state.settings?.month_start_day || 1);
    state.month = cur;
    state.monthPickerYear = Number(cur.slice(0, 4));
    state.monthPickerOpen = false;
    state.dateMode = "cycle";
    if (state.page === "analytics") state.analyticsRange = "period";
    loadAll();
  };
  document.querySelectorAll("[data-mp-select]").forEach(btn => {
    btn.onclick = () => {
      const maxMonth = cycleMonthForDate(localIsoToday(), state.settings?.month_start_day || 1);
      if (btn.dataset.mpSelect > maxMonth) return;
      state.month = btn.dataset.mpSelect;
      state.monthPickerYear = Number(state.month.slice(0, 4));
      state.monthPickerOpen = false;
      state.dateMode = "cycle";
      if (state.page === "analytics") state.analyticsRange = "period";
      loadAll();
    };
  });
  const mpPop = document.getElementById("month-popover");
  if (mpPop) mpPop.onclick = e => e.stopPropagation();
  document.querySelectorAll("[data-dmode]").forEach(btn => {
    btn.onclick = () => {
      const next = btn.dataset.dmode;
      if (next === state.dateMode) return;
      state.dateMode = next;
      if (state.page === "analytics") state.analyticsRange = "period";
      if (next === "custom" && !state.dateFrom && !state.dateTo) {
        const p = state.dashboard?.period || {};
        state.dateFrom = p.date_from || `${state.month}-01`;
        state.dateTo = p.date_to || new Date().toISOString().slice(0, 10);
      }
      loadAll();
    };
  });
  const rf = document.getElementById("range-from");
  if (rf) rf.onchange = () => { state.dateFrom = rf.value; if (state.page === "analytics") state.analyticsRange = "period"; if (state.dateFrom && state.dateTo && state.dateFrom <= state.dateTo) loadAll(); };
  const rt = document.getElementById("range-to");
  if (rt) rt.onchange = () => { state.dateTo = rt.value; if (state.page === "analytics") state.analyticsRange = "period"; if (state.dateFrom && state.dateTo && state.dateFrom <= state.dateTo) loadAll(); };
  document.querySelectorAll("[data-preset]").forEach(btn => {
    btn.onclick = () => {
      const now = new Date();
      const iso = d => d.toISOString().slice(0, 10);
      const kind = btn.dataset.preset;
      if (kind === "30d") {
        const from = new Date(now); from.setDate(from.getDate() - 29);
        state.dateFrom = iso(from); state.dateTo = iso(now);
      } else if (kind === "90d") {
        const from = new Date(now); from.setDate(from.getDate() - 89);
        state.dateFrom = iso(from); state.dateTo = iso(now);
      } else if (kind === "ytd") {
        state.dateFrom = `${now.getFullYear()}-01-01`; state.dateTo = iso(now);
      } else if (kind === "last_month") {
        const from = new Date(now.getFullYear(), now.getMonth() - 1, 1);
        const to = new Date(now.getFullYear(), now.getMonth(), 0);
        state.dateFrom = iso(from); state.dateTo = iso(to);
      } else if (kind === "apply") {
        state.dateFrom = document.getElementById("range-from")?.value || state.dateFrom;
        state.dateTo = document.getElementById("range-to")?.value || state.dateTo;
      }
      if (state.dateFrom && state.dateTo && state.dateFrom > state.dateTo) {
        toast("Start date must be on or before end date");
        return;
      }
      if (state.page === "analytics") state.analyticsRange = "period";
      loadAll();
    };
  });
  const qa = document.getElementById("btn-quick-add"); if (qa) qa.onclick = openAddTxModal;
  const sa = document.getElementById("btn-sync-all");
  if (sa) sa.onclick = async () => {
    state.syncingAll = true;
    renderChrome();
    try {
      const r = await api("/api/integrations/sync-all", { method: "POST" });
      const parts = [];
      if (r.ecb_fx?.status === "ok") parts.push(`FX ${r.ecb_fx.synced}`);
      if (r.enablebanking?.status === "ok" || r.enablebanking?.status === "partial") parts.push(`Bank +${r.enablebanking.inserted}`);
      for (const [id, b] of Object.entries(BROKERS)) if (r[id]?.status === "ok") parts.push(`${b.name} ${r[id].position_count}`);
      toast(parts.length ? `Synced: ${parts.join(" · ")}` : "Sync complete (no active bank/broker connections)");
      await loadAll();
    } catch (err) {
      toast(err.message);
    } finally {
      state.syncingAll = false;
      renderChrome();
      bindEvents();
    }
  };
  const ob = document.getElementById("onb-add-tx"); if (ob) ob.onclick = openAddTxModal;
  const ti = document.getElementById("tx-add-inline"); if (ti) ti.onclick = openAddTxModal;

  const ttr = document.getElementById("toggle-trip-ruler"); if (ttr) ttr.onchange = () => { state.includeTripInRuler = ttr.checked; render(); };
  document.querySelectorAll("[data-open-tx]").forEach(el => { el.onclick = () => openTxDrawer(Number(el.dataset.openTx)); });
  document.querySelectorAll("[data-txf]").forEach(b => {
    b.onclick = () => {
      state.txFilter = b.dataset.txf;
      if (b.dataset.txf === "all") state.txCategoryFilter = "";
      render();
    };
  });
  const tcc = document.getElementById("tx-cat-clear");
  if (tcc) tcc.onclick = () => { state.txCategoryFilter = ""; render(); };
  const txs = document.getElementById("tx-search");
  if (txs) txs.onkeydown = e => { if (e.key === "Enter") { state.txSearch = txs.value; loadAll(); } };

  document.querySelectorAll("[data-quick-cat]").forEach(sel => {
    sel.onchange = async () => {
      await api(`/api/transactions/${sel.dataset.quickCat}`, { method: "PUT", body: JSON.stringify({ category_id: sel.value }) });
      toast("Category updated"); await loadAll();
    };
  });
  document.querySelectorAll("[data-ok-rf]").forEach(b => {
    b.onclick = async () => {
      const [refund_id, purchase_id] = b.dataset.okRf.split(":").map(Number);
      await api("/api/refunds/confirm", { method: "POST", body: JSON.stringify({ refund_id, purchase_id }) });
      toast("Refund linked"); await loadAll();
    };
  });
  document.querySelectorAll("[data-rj-rf]").forEach(b => {
    b.onclick = async () => {
      const [refund_id, purchase_id] = b.dataset.rjRf.split(":").map(Number);
      await api("/api/refunds/reject", { method: "POST", body: JSON.stringify({ refund_id, purchase_id }) });
      toast("Refund rejected"); await loadAll();
    };
  });
  document.querySelectorAll("[data-ok-tr]").forEach(b => {
    b.onclick = async () => {
      const [debit_id, credit_id] = b.dataset.okTr.split(":").map(Number);
      await api("/api/transfers/confirm", { method: "POST", body: JSON.stringify({ debit_id, credit_id }) });
      toast("Transfer confirmed"); await loadAll();
    };
  });

  document.querySelectorAll("[data-budget-id]").forEach(inp => {
    const saveCap = async () => {
      const val = Math.max(0, Number(inp.value || 0));
      await api(`/api/categories/${encodeURIComponent(inp.dataset.budgetId)}`, {
        method: "PUT",
        body: JSON.stringify({ name: inp.dataset.budgetName, color: inp.dataset.budgetColor, monthly_budget: val }),
      });
      toast("Budget saved");
      await loadAll();
    };
    inp.onchange = saveCap;
    inp.onkeydown = e => { if (e.key === "Enter") { e.preventDefault(); inp.blur(); } };
  });
  document.querySelectorAll("[data-use-last]").forEach(btn => {
    btn.onclick = async () => {
      const id = btn.dataset.useLast;
      const cat = (state.dashboard?.categories || []).find(c => c.id === id);
      if (!cat) return;
      await api(`/api/categories/${encodeURIComponent(id)}`, {
        method: "PUT",
        body: JSON.stringify({ name: cat.name, color: cat.color, monthly_budget: Number(btn.dataset.lastVal || 0) }),
      });
      toast("Budget saved");
      await loadAll();
    };
  });
  const fillLastBtn = document.getElementById("btn-fill-last-mo");
  if (fillLastBtn) fillLastBtn.onclick = async () => {
    const targets = (state.dashboard?.categories || []).filter(c => !c.is_system && Number(c.monthly_budget || 0) === 0 && Number(c.last_month_spent || 0) > 0);
    if (!targets.length) return;
    fillLastBtn.disabled = true;
    try {
      for (const c of targets) {
        await api(`/api/categories/${encodeURIComponent(c.id)}`, {
          method: "PUT",
          body: JSON.stringify({ name: c.name, color: c.color, monthly_budget: Math.round(Number(c.last_month_spent || 0)) }),
        });
      }
      toast(t("budget.saved_count", { n: targets.length }));
      await loadAll();
    } catch (err) { toast(err.message); }
  };
  document.querySelectorAll("[data-unrec]").forEach(b => {
    b.onclick = async () => {
      await api(`/api/transactions/${b.dataset.unrec}`, { method: "PUT", body: JSON.stringify({ is_recurring: false }) });
      toast("Removed from recurring floor"); await loadAll();
    };
  });

  /* Trips */
  document.querySelectorAll("[data-ev-pick]").forEach(b => {
    b.onclick = async () => {
      state.selectedEventId = Number(b.dataset.evPick);
      state.eventDetail = await api(`/api/events/${state.selectedEventId}`);
      render();
    };
  });
  const ne = document.getElementById("new-ev-btn");
  if (ne) ne.onclick = () => openActionDialog("Create trip / event", "Pre-trip bookings outside date window are supported", `
    <form id="f-ev" class="stack u-gap-10">
      <label class="field">Name<input name="name" required placeholder="e.g. Lisbon 2027"></label>
      <div class="grid-2"><label class="field">From<input name="from" type="date" required value="${state.month}-10"></label><label class="field">To<input name="to" type="date" required value="${state.month}-17"></label></div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Create</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-ev").onsubmit = async e => {
      e.preventDefault(); const f = e.target;
      const res = await api("/api/events", { method: "POST", body: JSON.stringify({ name: f.name.value, date_from: f.from.value, date_to: f.to.value }) });
      state.selectedEventId = res.id; closeActionDialog(); toast("Event created"); await loadAll();
    };
  });
  const ec = document.getElementById("ev-complete"); if (ec) ec.onclick = async () => { await api(`/api/events/${state.selectedEventId}/complete`, { method: "POST" }); toast("Marked completed"); await loadAll(); };
  document.querySelectorAll("[data-pdf-ev]").forEach(b => { b.onclick = () => downloadAuthenticatedPdf(Number(b.dataset.pdfEv)); });
  const ed = document.getElementById("ev-delete"); if (ed) ed.onclick = async () => { await api(`/api/events/${state.selectedEventId}`, { method: "DELETE" }); state.selectedEventId = null; toast("Event deleted"); await loadAll(); };
  document.querySelectorAll("[data-ev-cb]").forEach(cb => {
    cb.onchange = async () => {
      const checked = Array.from(document.querySelectorAll("[data-ev-cb]:checked")).map(el => Number(el.dataset.evCb));
      await api(`/api/events/${state.selectedEventId}/transactions`, { method: "PUT", body: JSON.stringify({ transaction_ids: checked }) });
      toast("Trip assignments saved"); await loadAll();
    };
  });

  /* Multi-chart analytics */
  document.querySelectorAll("[data-an-range]").forEach(b => {
    b.onclick = async () => {
      state.analyticsRange = b.dataset.anRange;
      await loadAll();
    };
  });
  const anTrips = document.getElementById("an-inc-trips");
  if (anTrips) anTrips.onchange = async () => {
    state.analyticsIncludeTrips = anTrips.checked;
    await loadAll();
  };
  const anEmptyAdd = document.getElementById("an-empty-add");
  if (anEmptyAdd) anEmptyAdd.onclick = openAddTxModal;
  const tip = document.getElementById("an-trend-tip");
  document.querySelectorAll("[data-an-month]").forEach(g => {
    g.onmouseenter = () => {
      if (!tip) return;
      const inc = Number(g.dataset.anInc || 0);
      const sp = Number(g.dataset.anSp || 0);
      const net = Number(g.dataset.anNet || 0);
      tip.innerHTML = `<div class="tt-title">${esc(g.dataset.anMonth)}</div>
        <div class="tt-row"><span>Income</span><strong class="num">${fmt(inc)}</strong></div>
        <div class="tt-row"><span>Spend</span><strong class="num">${fmt(sp)}</strong></div>
        <div class="tt-row"><span>Net</span><strong class="num">${fmt(net, true)}</strong></div>`;
      tip.classList.add("show");
    };
    g.onmouseleave = () => tip?.classList.remove("show");
    g.onclick = () => {
      const m = g.dataset.anMonth;
      const useCurCycle = state.analyticsRange === "period" && state.dateMode === "cycle" && state.analytics?.period_from && state.analytics?.period_to;
      const df = useCurCycle ? state.analytics.period_from : `${m}-01`;
      const dt = useCurCycle ? state.analytics.period_to : (() => {
        const [y, mm] = m.split("-").map(Number);
        const last = new Date(y, mm, 0);
        return `${last.getFullYear()}-${String(last.getMonth() + 1).padStart(2, "0")}-${String(last.getDate()).padStart(2, "0")}`;
      })();
      openAnalyticsDrilldown({
        title: m,
        dateFrom: df,
        dateTo: dt,
        categoryId: null,
        onJump: async () => {
          state.month = m;
          state.dateMode = "cycle";
          state.page = "transactions";
          await loadAll();
        },
      });
    };
  });
  const donutCenterStrong = document.querySelector(".donut-center strong");
  const donutCenterSpan = document.querySelector(".donut-center span");
  const donutCats = state.analytics?.category_breakdown || [];
  const donutTotal = state.analytics?.summary?.effective_spend || 0;
  const applyDonutHover = cid => {
    document.querySelectorAll(".donut-wrap circle[data-an-cat]").forEach(c => {
      const match = c.dataset.anCat === cid;
      c.style.opacity = !cid || match ? "1" : "0.28";
      c.setAttribute("stroke-width", match ? "26" : "22");
    });
    document.querySelectorAll(".cat-legend-btn[data-an-cat]").forEach(b => {
      b.classList.toggle("active", b.dataset.anCat === cid);
    });
    if (donutCenterStrong && donutCenterSpan) {
      const focus = cid ? donutCats.find(x => x.id === cid) : null;
      donutCenterStrong.textContent = fmt(focus ? focus.amount : donutTotal);
      donutCenterSpan.textContent = focus ? `${focus.name} · ${focus.pct.toFixed(1)}%` : `${donutCats.length} categories`;
    }
  };
  document.querySelectorAll("[data-an-cat]").forEach(el => {
    el.onmouseenter = () => applyDonutHover(el.dataset.anCat);
    el.onmouseleave = () => applyDonutHover(null);
    el.onclick = () => {
      const cid = el.dataset.anCat;
      const catMeta = donutCats.find(x => x.id === cid) || catById(cid);
      const df = state.analytics?.period_from || "";
      const dt = state.analytics?.period_to || "";
      openAnalyticsDrilldown({
        title: catMeta?.name || cid,
        subtitleExtra: catMeta?.amount ? fmt(catMeta.amount) : "",
        dateFrom: df,
        dateTo: dt,
        categoryId: cid,
        onJump: async () => {
          state.txFilter = "all";
          state.txCategoryFilter = cid === "other" ? "other" : cid;
          state.txSearch = "";
          if (df && dt) {
            state.dateMode = "custom";
            state.dateFrom = df;
            state.dateTo = dt;
          }
          state.page = "transactions";
          await loadAll();
        },
      });
    };
  });
  const dailyTip = document.getElementById("an-daily-tip");
  document.querySelectorAll("[data-an-day]").forEach(g => {
    g.onmouseenter = () => {
      if (!dailyTip) return;
      const amt = Number(g.dataset.anAmt || 0);
      dailyTip.innerHTML = `<div class="tt-title">${esc(g.dataset.anDay)}</div>
        <div class="tt-row"><span>${esc(t("analytics.current_period") === "当前周期" ? "支出" : "Spend")}</span><strong class="num">${fmt(amt)}</strong></div>`;
      dailyTip.classList.add("show");
    };
    g.onmouseleave = () => dailyTip?.classList.remove("show");
    g.onclick = () => {
      const d = g.dataset.anDay;
      const amt = Number(g.dataset.anAmt || 0);
      openAnalyticsDrilldown({
        title: d,
        subtitleExtra: amt > 0 ? fmt(amt) : "",
        dateFrom: d,
        dateTo: d,
        onJump: async () => {
          state.dateMode = "custom";
          state.dateFrom = d;
          state.dateTo = d;
          state.txFilter = "all";
          state.txCategoryFilter = "";
          state.txSearch = "";
          state.page = "transactions";
          await loadAll();
        },
      });
    };
  });
  const weekdayTip = document.getElementById("an-weekday-tip");
  document.querySelectorAll("[data-an-weekday]").forEach(g => {
    g.onmouseenter = () => {
      if (!weekdayTip) return;
      const amt = Number(g.dataset.anAmt || 0);
      weekdayTip.innerHTML = `<div class="tt-title">${esc(g.dataset.anDaylabel)}</div>
        <div class="tt-row"><span>${esc(t("analytics.current_period") === "当前周期" ? "支出" : "Spend")}</span><strong class="num">${fmt(amt)}</strong></div>`;
      weekdayTip.classList.add("show");
    };
    g.onmouseleave = () => weekdayTip?.classList.remove("show");
    g.onclick = () => {
      const idx = Number(g.dataset.anWeekday);
      const lbl = g.dataset.anDaylabel;
      const amt = Number(g.dataset.anAmt || 0);
      const df = state.analytics?.period_from || "";
      const dt = state.analytics?.period_to || "";
      openAnalyticsDrilldown({
        title: lbl,
        subtitleExtra: amt > 0 ? fmt(amt) : "",
        dateFrom: df,
        dateTo: dt,
        weekdayIdx: idx,
        onJump: async () => {
          if (df && dt) {
            state.dateMode = "custom";
            state.dateFrom = df;
            state.dateTo = dt;
          }
          state.txFilter = "all";
          state.txCategoryFilter = "";
          state.txSearch = "";
          state.page = "transactions";
          await loadAll();
        },
      });
    };
  });
  document.querySelectorAll("[data-an-merchant]").forEach(el => {
    el.onclick = () => {
      const m = el.dataset.anMerchant;
      const df = state.analytics?.period_from || "";
      const dt = state.analytics?.period_to || "";
      openAnalyticsDrilldown({
        title: m,
        dateFrom: df,
        dateTo: dt,
        merchantName: m,
        onJump: async () => {
          state.txSearch = m;
          state.txFilter = "all";
          state.txCategoryFilter = "";
          if (df && dt) {
            state.dateMode = "custom";
            state.dateFrom = df;
            state.dateTo = dt;
          }
          state.page = "transactions";
          await loadAll();
        },
      });
    };
  });

  const dismissGuide = document.getElementById("btn-dismiss-guide");
  if (dismissGuide) dismissGuide.onclick = () => {
    localStorage.setItem("finora_setup_dismissed", "1");
    render();
  };

  /* Salary split */
  bindSalaryPlan(async body => {
    try {
      state.salaryPlan = await api("/api/salary-plan", { method: "PUT", body: JSON.stringify(body) });
      toast(t("salary.saved"));
      render();
    } catch (err) { toast(err.message); }
  });

  /* Fixed costs */
  const fixedAction = async (path, method, body) => {
    try {
      state.fixedCosts = await api(path, { method, body: body && JSON.stringify(body) });
      toast(t("salary.saved"));
      render();
    } catch (err) { toast(err.message); }
  };
  bindFixedCosts(state.fixedCosts, {
    onSave: (id, body) => fixedAction(id ? `/api/fixed-costs/${id}` : "/api/fixed-costs", id ? "PUT" : "POST", body),
    onRemove: id => fixedAction(`/api/fixed-costs/${id}`, "DELETE"),
  });

  /* Cash wallet */
  const cashAction = async (path, method, body) => {
    try {
      await api(path, { method, body: body && JSON.stringify(body) });
      toast(t("salary.saved"));
      await loadAll();
    } catch (err) { toast(err.message); }
  };
  bindCash({
    today: localIsoToday(),
    onEntry: body => cashAction("/api/cash/entries", "POST", body),
    onMatch: (id, tx) => cashAction(`/api/cash/entries/${id}/match`, "POST", { transaction_id: tx }),
    onRemove: id => cashAction(`/api/transactions/${id}`, "DELETE"),
  });

  /* Savings goals */
  const openGoalModal = (existing = null) => openActionDialog(
    existing ? "Edit savings goal" : "New savings goal",
    "Track future purchases, emergency funds, or sinking funds",
    `<form id="f-goal" class="stack u-gap-10">
      <label class="field">Goal name<input name="name" required placeholder="e.g. Emergency Fund, Japan Trip" value="${esc(existing?.name || "")}"></label>
      <div class="grid-2">
        <label class="field">Target amount (€)<input name="target" type="number" step="0.01" min="1" required value="${existing ? existing.target_amount : ""}"></label>
        ${existing ? `<label class="field">Target date<input name="due" type="date" value="${esc(existing.target_date || "")}"></label>` : `<label class="field">Starting deposit (€)<input name="initial" type="number" step="0.01" min="0" value="0"></label>`}
      </div>
      <div class="grid-2">
        ${existing ? `<label class="field">Accent color<input name="color" type="color" value="${esc(existing.color || "#1d4ed8")}" style="height:38px;padding:2px"></label>` : `<label class="field">Target date (optional)<input name="due" type="date" value=""></label>`}
        ${existing ? `<label class="field">Note<input name="note" value="${esc(existing.note || "")}"></label>` : `<label class="field">Accent color<input name="color" type="color" value="#1d4ed8" style="height:38px;padding:2px"></label>`}
      </div>
      ${existing ? "" : `<label class="field">Note (optional)<input name="note" placeholder="e.g. 6 months living expenses"></label>`}
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">${existing ? "Save changes" : "Create goal"}</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-goal").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        try {
          if (existing) {
            await api(`/api/goals/${existing.id}`, {
              method: "PUT",
              body: JSON.stringify({ name: f.name.value, target_amount: Number(f.target.value), target_date: f.due.value || "", color: f.color.value, note: f.note.value }),
            });
            toast("Goal updated");
          } else {
            await api("/api/goals", {
              method: "POST",
              body: JSON.stringify({ name: f.name.value, target_amount: Number(f.target.value), initial_amount: Number(f.initial.value || 0), target_date: f.due.value || "", color: f.color.value, note: f.note.value }),
            });
            toast("Savings goal created");
          }
          closeActionDialog();
          await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  const ng = document.getElementById("new-goal-btn"); if (ng) ng.onclick = () => openGoalModal();
  const eg = document.getElementById("empty-goal-btn"); if (eg) eg.onclick = () => openGoalModal();
  document.querySelectorAll("[data-goal-edit]").forEach(b => {
    b.onclick = () => {
      const g = (state.goalsData?.goals || []).find(x => x.id === Number(b.dataset.goalEdit));
      if (g) openGoalModal(g);
    };
  });
  document.querySelectorAll("[data-goal-del]").forEach(b => {
    b.onclick = async () => {
      await api(`/api/goals/${b.dataset.goalDel}`, { method: "DELETE" });
      toast("Goal deleted"); await loadAll();
    };
  });
  const openEntryModal = (id, name, isWithdraw) => openActionDialog(
    isWithdraw ? `Withdraw from ${name}` : `Deposit into ${name}`,
    isWithdraw ? "Recorded as a negative entry in your goal ledger" : "Adds funds toward your target amount",
    `<form id="f-goal-entry" class="stack u-gap-10">
      <div class="grid-2">
        <label class="field">Amount (€)<input name="amount" type="number" step="0.01" min="0.01" required autofocus></label>
        <label class="field">Date<input name="date" type="date" value="${new Date().toISOString().slice(0, 10)}" required></label>
      </div>
      <label class="field">Note (optional)<input name="note" placeholder="${isWithdraw ? "e.g. Bought flight ticket" : "e.g. Monthly transfer"}"></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl ${isWithdraw ? "danger" : "primary"}" type="submit">${isWithdraw ? "Withdraw" : "Deposit"}</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-goal-entry").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        const amt = isWithdraw ? -Math.abs(Number(f.amount.value)) : Math.abs(Number(f.amount.value));
        try {
          await api(`/api/goals/${id}/entries`, {
            method: "POST",
            body: JSON.stringify({ amount: amt, entry_date: f.date.value, note: f.note.value }),
          });
          closeActionDialog();
          toast(isWithdraw ? "Withdrawal recorded" : "Deposit added");
          await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  document.querySelectorAll("[data-goal-dep]").forEach(b => { b.onclick = () => openEntryModal(Number(b.dataset.goalDep), b.dataset.goalName, false); });
  document.querySelectorAll("[data-goal-wd]").forEach(b => { b.onclick = () => openEntryModal(Number(b.dataset.goalWd), b.dataset.goalName, true); });

  /* Wealth */
  document.querySelectorAll("[data-wmode]").forEach(b => { b.onclick = () => { state.wealthChartMode = b.dataset.wmode; render(); }; });
  document.querySelectorAll("[data-wlayer]").forEach(b => { b.onclick = () => { const k = b.dataset.wlayer; state.wealthLayers[k] = !state.wealthLayers[k]; render(); }; });
  const ts = document.getElementById("take-snap-btn"); if (ts) ts.onclick = async () => { await api("/api/wealth/snapshots", { method: "POST" }); toast("Snapshot recorded"); await loadAll(); };
  const wfx = document.getElementById("wealth-sync-fx-btn");
  if (wfx) wfx.onclick = async () => {
    try {
      const r = await api("/api/wealth/fx-rates/sync-ecb", { method: "POST" });
      toast(`Synced ${r.synced} ECB rates`);
      await loadAll();
    } catch (e) { toast(e.message); }
  };
  document.querySelectorAll("[data-tgt]").forEach(inp => {
    inp.onchange = async () => {
      const payload = {};
      document.querySelectorAll("[data-tgt]").forEach(el => { payload[el.dataset.tgt] = Number(el.value || 0); });
      await api("/api/wealth/targets", { method: "PUT", body: JSON.stringify(payload) });
      toast("Targets saved"); await loadAll();
    };
  });
  const addAcBtn = document.getElementById("btn-add-asset-class");
  if (addAcBtn) addAcBtn.onclick = () => openActionDialog(
    t("alloc.add_title"),
    t("alloc.add_sub"),
    `<form id="f-aclass" class="stack u-gap-12">
      <label class="field">${esc(t("alloc.name"))}<input name="name" required maxlength="32" placeholder="${esc(t("alloc.name_ph"))}"></label>
      <label class="field">${esc(t("alloc.color"))}<input name="color" type="color" value="#0f766e" style="height:36px;padding:2px;width:72px"></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("alloc.add_class").replace(/^\+\s*/, ""))}</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-aclass").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        try {
          await api("/api/wealth/asset-classes", { method: "POST", body: JSON.stringify({ name: f.name.value, color: f.color.value }) });
          closeActionDialog();
          toast("Asset class added");
          await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  document.querySelectorAll("[data-del-aclass]").forEach(btn => {
    btn.onclick = () => {
      const name = btn.dataset.delAclass;
      openConfirmDialog({
        title: t("alloc.del_title"),
        message: t("alloc.del_msg", { name }),
        confirmLabel: t("alloc.del_cta"),
        danger: true,
        onConfirm: async () => {
          try {
            await api(`/api/wealth/asset-classes/${encodeURIComponent(name)}`, { method: "DELETE" });
            toast("Asset class removed");
            await loadAll();
          } catch (err) { toast(err.message); }
        },
      });
    };
  });
  document.querySelectorAll("[data-edit-pos-cls]").forEach(btn => {
    btn.onclick = () => {
      const id = btn.dataset.editPosCls;
      const sym = btn.dataset.posSym;
      const cur = btn.dataset.posCur;
      const opts = [...new Set([
        ...(state.wealth?.asset_classes || []).filter(c => c.name.toLowerCase() !== "cash").map(c => c.name),
        cur,
      ])];
      openActionDialog(
        t("alloc.change_class"),
        t("alloc.change_class_sub", { sym }),
        `<form id="f-pos-cls" class="stack u-gap-12">
          <label class="field">${esc(t("alloc.name"))}
            <select name="cls">${opts.map(o => `<option value="${esc(o)}" ${o === cur ? "selected" : ""}>${esc(o)}</option>`).join("")}</select>
          </label>
          <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("drawer.save_changes"))}</button></div>
        </form>`,
        () => {
          document.getElementById("ad-cancel").onclick = closeActionDialog;
          document.getElementById("f-pos-cls").onsubmit = async e => {
            e.preventDefault();
            try {
              await api(`/api/wealth/positions/${id}/class`, { method: "PUT", body: JSON.stringify({ asset_class: e.target.cls.value }) });
              closeActionDialog();
              toast("Updated");
              await loadAll();
            } catch (err) { toast(err.message); }
          };
        },
      );
    };
  });

  document.querySelectorAll("[data-hf]").forEach(b => { b.onclick = () => { state.holdFilter = b.dataset.hf; render(); }; });
  const hs = document.getElementById("hold-search"); if (hs) hs.oninput = () => { state.holdSearch = hs.value; const p = hs.selectionStart; render(); const n = document.getElementById("hold-search"); if (n) { n.focus(); n.setSelectionRange(p, p); } };
  const hso = document.getElementById("hold-sort"); if (hso) hso.onchange = () => { state.holdSort = hso.value; render(); };
  document.querySelectorAll("[data-del-pos]").forEach(b => { b.onclick = async () => { await api(`/api/wealth/positions/${b.dataset.delPos}`, { method: "DELETE" }); toast("Position removed"); await loadAll(); }; });
  const ap = document.getElementById("add-pos-btn");
  if (ap) ap.onclick = () => {
    const invClasses = (state.wealth?.asset_classes || [{ name: "Stock" }]).filter(c => c.name.toLowerCase() !== "cash").map(c => c.name);
    openActionDialog("Add position", t("alloc.add_sub"), `
    <form id="f-pos" class="stack u-gap-10">
      <div class="grid-2"><label class="field">Symbol<input name="symbol" required placeholder="VWCE.DE"></label><label class="field">Class<select name="cls">${invClasses.map(c => `<option value="${esc(c)}">${esc(c)}</option>`).join("")}</select></label></div>
      <label class="field">Name<input name="name" required placeholder="Vanguard All-World"></label>
      <div class="grid-3"><label class="field">Qty<input name="qty" type="number" step="0.0001" required></label><label class="field">Avg cost<input name="avg" type="number" step="0.01" required></label><label class="field">Price<input name="price" type="number" step="0.01" required></label></div>
      <div class="grid-2"><label class="field">Currency<select name="cur"><option>EUR</option><option>USD</option><option>GBP</option><option>CHF</option></select></label><label class="field">Broker<input name="acct" value="eToro" required></label></div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Add</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-pos").onsubmit = async e => {
      e.preventDefault(); const f = e.target;
      await api("/api/wealth/positions", { method: "POST", body: JSON.stringify({ symbol: f.symbol.value, name: f.name.value, asset_class: f.cls.value, account_name: f.acct.value, quantity: Number(f.qty.value), avg_cost: Number(f.avg.value), current_price: Number(f.price.value), currency: f.cur.value }) });
      closeActionDialog(); toast("Position added"); await loadAll();
    };
  });
  };

  const ac = document.getElementById("add-cash-btn");
  if (ac) ac.onclick = () => openActionDialog("Add cash snapshot", "Updates net worth history", `
    <form id="f-cash" class="stack u-gap-10">
      <label class="field">Account name<input name="name" required placeholder="Checking"></label>
      <div class="grid-2"><label class="field">Balance<input name="bal" type="number" step="0.01" required></label><label class="field">Currency<select name="cur"><option>EUR</option><option>USD</option><option>GBP</option></select></label></div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Save</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-cash").onsubmit = async e => {
      e.preventDefault(); const f = e.target;
      await api("/api/wealth/cash-snapshots", { method: "POST", body: JSON.stringify({ account_name: f.name.value, snapshot_date: new Date().toISOString().slice(0, 10), balance: Number(f.bal.value), currency: f.cur.value }) });
      closeActionDialog(); toast("Cash snapshot saved"); await loadAll();
    };
  });

  const ad = document.getElementById("add-debt-btn");
  if (ad) ad.onclick = () => openActionDialog("Add liability / debt", "Plotted below €0 in net worth chart", `
    <form id="f-debt" class="stack u-gap-10">
      <label class="field">Name<input name="name" required placeholder="Auto Loan / Mortgage"></label>
      <div class="grid-2"><label class="field">Type<select name="type"><option>Loan</option><option>Mortgage</option><option>Card</option></select></label><label class="field">Balance<input name="bal" type="number" step="0.01" required></label></div>
      <div class="grid-2"><label class="field">APR %<input name="apr" type="number" step="0.1" value="0"></label><label class="field">Monthly payment<input name="mo" type="number" step="1" value="0"></label></div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Save</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-debt").onsubmit = async e => {
      e.preventDefault(); const f = e.target;
      await api("/api/wealth/liabilities", { method: "POST", body: JSON.stringify({ name: f.name.value, liability_type: f.type.value, balance: Number(f.bal.value), apr: Number(f.apr.value), monthly_payment: Number(f.mo.value) }) });
      closeActionDialog(); toast("Liability added"); await loadAll();
    };
  });
  document.querySelectorAll("[data-del-debt]").forEach(b => { b.onclick = async () => { await api(`/api/wealth/liabilities/${b.dataset.delDebt}`, { method: "DELETE" }); toast("Liability removed"); await loadAll(); }; });

  const ecb = document.getElementById("sync-ecb-btn");
  if (ecb) ecb.onclick = async () => { try { const r = await api("/api/wealth/fx-rates/sync-ecb", { method: "POST" }); toast(`Synced ${r.synced} ECB rates`); await loadAll(); } catch (e) { toast(e.message); } };
  const fxf = document.getElementById("fx-form");
  if (fxf) fxf.onsubmit = async e => {
    e.preventDefault();
    await api("/api/wealth/fx-rates", { method: "PUT", body: JSON.stringify({ from_currency: fxf.from.value, to_currency: "EUR", rate: Number(fxf.rate.value) }) });
    toast("FX rate saved"); await loadAll();
  };

  /* Tax */
  const ty = document.getElementById("tax-year-input"); if (ty) ty.onchange = () => { state.taxYear = Number(ty.value); loadAll(); };
  const aie = document.getElementById("add-inv-ev-btn");
  if (aie) aie.onclick = () => openActionDialog("Log investment event", "Used for FIFO yearly tax summary", `
    <form id="f-iev" class="stack u-gap-10">
      <div class="grid-2"><label class="field">Date<input name="date" type="date" required value="${state.taxYear}-06-15"></label><label class="field">Type<select name="type"><option value="buy">Buy</option><option value="sell">Sell</option><option value="dividend">Dividend</option><option value="fee">Fee</option></select></label></div>
      <div class="grid-2"><label class="field">Broker<input name="broker" value="eToro" required></label><label class="field">Symbol<input name="symbol" required placeholder="AAPL"></label></div>
      <div class="grid-3"><label class="field">Qty<input name="qty" type="number" step="0.0001" required value="1"></label><label class="field">Unit price<input name="price" type="number" step="0.01" required value="100"></label><label class="field">Withholding tax<input name="wht" type="number" step="0.01" value="0"></label></div>
      <div class="grid-2"><label class="field">Fee<input name="fee" type="number" step="0.01" value="0"></label><label class="field">Currency<select name="cur"><option>EUR</option><option>USD</option><option>GBP</option></select></label></div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Save event</button></div>
    </form>`, () => {
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("f-iev").onsubmit = async e => {
      e.preventDefault(); const f = e.target;
      await api("/api/wealth/investment-events", { method: "POST", body: JSON.stringify({ event_date: f.date.value, broker: f.broker.value, event_type: f.type.value, symbol: f.symbol.value, quantity: Number(f.qty.value), unit_price: Number(f.price.value), fee: Number(f.fee.value), withholding_tax: Number(f.wht.value), currency: f.cur.value }) });
      closeActionDialog(); toast("Investment event saved"); await loadAll();
    };
  });

  /* Add-on-demand Connections modals (CSV / Enable Banking / eToro) */
  const SAMPLE_CSV = [
    "date,merchant,description,amount,currency,transaction_id",
    "2026-12-28,Albert Heijn,Groceries weekly shop,-42.50,EUR,demo-001",
    "2026-12-27,Employer BV,Monthly salary,3200.00,EUR,demo-002",
    "2026-12-26,NS Groep,Train ticket Utrecht-Amsterdam,-12.80,EUR,",
  ].join("\n");
  const openCsvModal = () => openActionDialog(
    t("csv.title"),
    t("csv.sub"),
    `<form id="m-csv-form" class="stack u-gap-12" data-no-i18n>
      <label class="field">${esc(t("csv.acct_label"))}<input id="m-csv-acct" value="Main Checking" required></label>
      <label class="field">${esc(t("csv.file_label"))}<input id="m-csv-file" type="file" accept=".csv,text/csv" required></label>
      <details class="auth-adv" open>
        <summary>${esc(t("csv.guide_toggle"))}</summary>
        <div class="stack" style="gap:8px;margin-top:8px;font-size:12px;color:var(--ink-2)">
          <div>
            <strong style="color:var(--ink)">${esc(t("csv.req_title"))}</strong>
            <div><code>date</code> (<code>booked_at</code> / <code>booking_date</code> / <code>completed_date</code> / <code>started_date</code> / <code>transaction_date</code>) — ${esc(t("csv.req_date"))}</div>
            <div><code>amount</code> (<code>signed_amount</code> / <code>value</code>) — ${esc(t("csv.req_amount"))}</div>
          </div>
          <div>
            <strong style="color:var(--ink)">${esc(t("csv.opt_title"))}</strong>
            <div><code>merchant</code> (<code>merchant_name</code> / <code>payee</code> / <code>counterparty</code> / <code>name</code>) — ${esc(t("csv.opt_merchant"))}</div>
            <div><code>description</code> (<code>details</code> / <code>memo</code> / <code>reference</code> / <code>note</code>) — ${esc(t("csv.opt_desc"))}</div>
            <div><code>currency</code> (<code>ccy</code>) — ${esc(t("csv.opt_cur"))}</div>
            <div><code>external_id</code> (<code>transaction_id</code> / <code>id</code>) — ${esc(t("csv.opt_id"))}</div>
          </div>
          <div>
            <strong style="color:var(--ink)">${esc(t("csv.rules_title"))}</strong>
            <div>${esc(t("csv.rules_body"))}</div>
          </div>
          <pre class="json-box" style="margin:0;font-size:11px;overflow-x:auto">${esc(SAMPLE_CSV)}</pre>
          <div>
            <button class="ctl sm" type="button" id="m-csv-sample-dl">${esc(t("csv.dl_sample"))}</button>
          </div>
        </div>
      </details>
      <div id="m-csv-preview"></div>
      <div class="u-row-end">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
        <button class="ctl" type="button" id="m-csv-prev-btn">${esc(t("csv.preview_btn"))}</button>
        <button class="ctl primary" type="submit" id="m-csv-commit-btn" disabled>${esc(t("csv.import_btn"))}</button>
      </div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("m-csv-sample-dl").onclick = () => {
        const blob = new Blob([SAMPLE_CSV + "\n"], { type: "text/csv;charset=utf-8" });
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = "finora-sample.csv";
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 1000);
      };
      let csvText = "", csvName = "";
      const fileEl = document.getElementById("m-csv-file");
      const prevBtn = document.getElementById("m-csv-prev-btn");
      const commitBtn = document.getElementById("m-csv-commit-btn");
      const prevBox = document.getElementById("m-csv-preview");
      fileEl.onchange = async () => {
        const f = fileEl.files[0]; if (!f) return;
        csvName = f.name; csvText = await f.text();
        commitBtn.disabled = true; prevBox.innerHTML = "";
      };
      prevBtn.onclick = async () => {
        try {
          if (!csvText) { const f = fileEl.files[0]; if (!f) return toast("Choose a CSV file first"); csvName = f.name; csvText = await f.text(); }
          const r = await api("/api/imports/csv/preview", { method: "POST", body: JSON.stringify({ content: csvText, filename: csvName }) });
          prevBox.innerHTML = `<div class="banner" style="margin:0"><strong>${r.transaction_count} rows</strong> (${esc(r.date_from)} → ${esc(r.date_to)}) · In ${fmt(r.total_inflow)} / Out ${fmt(r.total_outflow)}</div>`;
          commitBtn.disabled = false;
        } catch (err) { toast(err.message); }
      };
      document.getElementById("m-csv-form").onsubmit = async e => {
        e.preventDefault();
        try {
          const r = await api("/api/imports/csv/commit", { method: "POST", body: JSON.stringify({ content: csvText, account_name: document.getElementById("m-csv-acct").value }) });
          closeActionDialog(); toast(`Imported ${r.imported} rows (${r.skipped_duplicates} skipped)`); await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  // DEGIRO and BUX: choosing a file shows what is in it, importing replaces that broker's holdings.
  const openHoldingsCsvModal = () => openActionDialog("DEGIRO / BUX", "Import holdings from a CSV file", `
    <div class="stack u-gap-10" data-no-i18n>
      <div class="guide-box">
        <strong>DEGIRO</strong><div class="tx-sub">${esc(t("hcsv.degiro_steps"))}</div>
        <strong style="display:block;margin-top:8px">BUX</strong><div class="tx-sub">${esc(t("hcsv.bux_steps"))}</div>
      </div>
      <label class="field">${esc(t("csv.file_label"))}<input id="m-hc-file" type="file" accept=".csv,text/csv"></label>
      <div id="m-hc-preview" aria-live="polite"></div>
      <div class="u-row-end">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
        <button class="ctl primary" type="button" id="m-hc-commit" disabled>${esc(t("hcsv.import"))}</button>
      </div>
    </div>`, () => {
    const box = document.getElementById("m-hc-preview");
    const commitBtn = document.getElementById("m-hc-commit");
    const send = body => api("/api/imports/holdings", { method: "POST", body: JSON.stringify(body) });
    const showError = err => { box.innerHTML = `<div class="banner warn" style="margin:0" role="alert">${esc(err.message)}</div>`; };
    let content = "";
    document.getElementById("ad-cancel").onclick = closeActionDialog;
    document.getElementById("m-hc-file").onchange = async e => {
      commitBtn.disabled = true;
      box.innerHTML = "";
      const file = e.target.files[0];
      if (!file) return;
      try {
        content = await file.text();
        const r = await send({ content });
        const old = (state.wealth?.positions || []).filter(p => p.account_name === r.broker && p.source !== "external").length;
        box.innerHTML = `<strong>${esc(r.broker)} · ${esc(t("hcsv.found", { n: r.positions.length }))}</strong>
          <div style="max-height:220px;overflow:auto">${r.positions.map(p => `<div class="list-row" style="justify-content:space-between;gap:12px"><span>${esc(p.name)}<br><small class="tx-sub">${esc(p.symbol)}</small></span><span class="num" style="text-align:right">${fmtQty(p.quantity)} × ${fmt(p.current_price, false, p.currency)}</span></div>`).join("")}</div>
          <p><strong>${esc(cashLine(r))}</strong></p>
          <p class="tx-sub">${esc(t(r.broker === "BUX" ? "hcsv.no_live_price" : "hcsv.no_cost"))}</p>
          ${old ? `<p class="tx-sub" style="color:var(--warn)">${esc(t("hcsv.replaces", { n: old, name: r.broker }))}</p>` : ""}`;
        commitBtn.disabled = false;
      } catch (err) { showError(err); }
    };
    commitBtn.onclick = async () => {
      commitBtn.disabled = true;
      try {
        const r = await send({ content, commit: true });
        closeActionDialog();
        toast(`${t("et.imported", { n: r.positions.length })} · ${cashLine(r)}` + (r.fx_missing ? ` · ${t("et.fx_missing")}` : ""));
        state.page = "holdings";
        await loadAll();
      } catch (err) { showError(err); commitBtn.disabled = false; }
    };
  });
  const openExternally = async url => {
    const inv = window.__TAURI__?.core?.invoke;
    if (inv) {
      try {
        await inv("open_external_url", { url });
        return true;
      } catch (e) {
        toast(e?.message || String(e));
        return false;
      }
    }
    const w = window.open(url, "_blank", "noopener,noreferrer");
    return Boolean(w);
  };
  // Direct link, QR code and steps for the page where a provider's API keys are created.
  const keyPageHtml = provider => {
    const webOnly = provider === "etoro"; // the eToro phone app has no key settings
    const isBroker = Boolean(BROKERS[provider]); // a plain link instead of a QR code
    return `<div class="guide-box key-page" data-no-i18n>
      <div>
        <strong>${esc(t(`keypage.${provider}.title`))}</strong>
        ${webOnly ? `<p style="margin:6px 0"><strong style="color:var(--warn)">${esc(t("keypage.etoro.web_only"))}</strong></p>` : ""}
        ${isBroker ? `<p style="margin:6px 0"><a href="#" class="text-link" id="key-page-link"></a></p>` : ""}
        <ol class="tx-sub">${t(`keypage.${provider}.steps`).split("|").map(x => `<li>${esc(x)}</li>`).join("")}</ol>
        <div class="u-row-wrap">
          <button class="ctl sm primary" type="button" id="key-page-open" disabled>${esc(t("keypage.open"))}</button>
          <button class="ctl sm" type="button" id="key-page-copy" disabled>${esc(t("keypage.copy"))}</button>
        </div>
      </div>
      ${isBroker ? "" : `<figure><div class="qr-box" id="key-page-qr"></div><figcaption class="tx-sub">${esc(t("keypage.scan"))}</figcaption></figure>`}
    </div>`;
  };
  const bindKeyPage = async provider => {
    const openBtn = document.getElementById("key-page-open");
    const copyBtn = document.getElementById("key-page-copy");
    const qr = document.getElementById("key-page-qr");
    const link = document.getElementById("key-page-link");
    try {
      const page = await api(`/api/integrations/key-page/${provider}`);
      if (qr) qr.innerHTML = page.qr_svg;
      if (link) {
        link.href = link.textContent = page.url;
        link.onclick = e => { e.preventDefault(); openExternally(page.url); };
      }
      openBtn.onclick = () => openExternally(page.url);
      copyBtn.onclick = async () => {
        try { await navigator.clipboard.writeText(page.url); toast(t("keypage.copied")); }
        catch { toast("Copy failed"); }
      };
      openBtn.disabled = copyBtn.disabled = false;
    } catch (err) { toast(err.message); }
  };
  const openEbModal = () => {
    const eb = state.integrations?.enable_banking || {};
    const curRedirect = getEbRedirectUrl();
    openActionDialog("Enable Banking", "Direct EU bank sync (credentials stored encrypted on this device)", `
      <form id="m-eb-form" class="stack u-gap-10">
        ${keyPageHtml("enablebanking")}
        <label class="field">Application ID ${eb.application_id_masked ? `(${esc(eb.application_id_masked)})` : ""}<input name="app_id" placeholder="Leave blank to keep saved ID"></label>
        <label class="field">RSA Private Key (PEM) ${eb.has_private_key ? "(Saved encrypted)" : ""}<textarea name="pem" rows="4" placeholder="-----BEGIN PRIVATE KEY-----"></textarea></label>
        <label class="field">Allowed Redirect URL (HTTPS)
          <input name="redirect_url" value="${esc(curRedirect)}" placeholder="${esc(DEFAULT_EB_REDIRECT_URL)}" required>
          <small class="tx-sub">Production Enable Banking requires an HTTPS URL. Leave the default GitHub Pages relay or enter your own.</small>
        </label>
        <details class="auth-adv">
          <summary>Setup guide &amp; public URLs for Enable Banking</summary>
          <div class="stack" style="gap:8px;margin-top:8px">
            <div class="tx-sub">1. Create a <strong>Production</strong> app in Enable Banking and keep <em>Generate in the browser</em> selected.<br>2. Copy these 3 URLs into the form (plus your own email).<br>3. Click <strong>Register</strong>, save the downloaded <code>&lt;UUID&gt;.pem</code> file (shown once), and click <strong>Activate by linking accounts</strong>.</div>
            <a href="/enable-banking-guide.png" target="_blank" rel="noopener" title="Open full-size guide">
              <img src="/enable-banking-guide.png" alt="Enable Banking setup guide" style="width:100%;height:auto;border-radius:8px;border:1px solid var(--line);display:block">
            </a>
            <div class="list-row" style="padding:4px 0;gap:8px;flex-wrap:wrap">
              <div style="min-width:0;flex:1"><div class="tx-sub">Allowed Redirect URL</div><code style="font-size:11.5px;word-break:break-all">${esc(DEFAULT_EB_REDIRECT_URL)}</code></div>
              <button class="ctl sm" type="button" data-eb-copy="${esc(DEFAULT_EB_REDIRECT_URL)}">Copy</button>
            </div>
            <div class="list-row" style="padding:4px 0;gap:8px;flex-wrap:wrap">
              <div style="min-width:0;flex:1"><div class="tx-sub">Privacy Policy URL</div><code style="font-size:11.5px;word-break:break-all">${esc(DEFAULT_EB_PRIVACY_URL)}</code></div>
              <button class="ctl sm" type="button" data-eb-copy="${esc(DEFAULT_EB_PRIVACY_URL)}">Copy</button>
            </div>
            <div class="list-row" style="padding:4px 0;gap:8px;flex-wrap:wrap">
              <div style="min-width:0;flex:1"><div class="tx-sub">Terms of Service URL</div><code style="font-size:11.5px;word-break:break-all">${esc(DEFAULT_EB_TERMS_URL)}</code></div>
              <button class="ctl sm" type="button" data-eb-copy="${esc(DEFAULT_EB_TERMS_URL)}">Copy</button>
            </div>
          </div>
        </details>
        <div id="m-eb-err" class="tx-sub" style="color:var(--bad);min-height:16px" role="alert"></div>
        <div class="u-row-end">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
          <button class="ctl primary" type="submit" id="m-eb-submit">Verify &amp; save</button>
        </div>
      </form>`, () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.querySelectorAll("[data-eb-copy]").forEach(btn => {
        btn.onclick = async () => {
          const ok = await copyTextSafe(btn.dataset.ebCopy);
          toast(ok ? "URL copied" : "Copy failed");
        };
      });
      bindKeyPage("enablebanking");
      document.getElementById("m-eb-form").onsubmit = async e => {
        e.preventDefault();
        const errEl = document.getElementById("m-eb-err");
        const submitBtn = document.getElementById("m-eb-submit");
        errEl.textContent = "";
        submitBtn.disabled = true;
        submitBtn.textContent = "Verifying…";
        try {
          setEbRedirectUrl(e.target.redirect_url.value);
          const res = await api("/api/credentials/enablebanking", {
            method: "PUT",
            body: JSON.stringify({
              application_id: e.target.app_id.value || null,
              private_key_pem: e.target.pem.value || null,
              verify: true,
            }),
          });
          closeActionDialog();
          toast(res.detail || "Enable Banking verified & saved");
          const firstSetup = !state.integrations?.enable_banking?.configured;
          await loadAll();
          if (firstSetup) startBankLink();
        } catch (err) {
          errEl.textContent = err.message || "Connection verification failed";
        } finally {
          submitBtn.disabled = false;
          submitBtn.textContent = "Verify & save";
        }
      };
    });
  };
  const openEbPasteModal = () => openActionDialog(
    t("ebcode.title"),
    t("ebcode.sub"),
    `<form id="m-eb-code-form" class="stack u-gap-10" data-no-i18n>
      <label class="field">${esc(t("ebcode.label"))}
        <textarea name="code" rows="3" placeholder="Paste either the code or https://...?code=..." required autofocus></textarea>
      </label>
      <div id="m-eb-code-status" role="alert"></div>
      <div class="u-row-end">
        <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
        <button class="ctl primary" type="submit" id="m-eb-code-submit">${esc(t("ebcode.submit"))}</button>
      </div>
    </form>`,
    () => {
      const cancelBtn = document.getElementById("ad-cancel");
      const submitBtn = document.getElementById("m-eb-code-submit");
      const statusEl = document.getElementById("m-eb-code-status");
      const formEl = document.getElementById("m-eb-code-form");
      let linkedOk = false;
      cancelBtn.onclick = closeActionDialog;
      formEl.onsubmit = async e => {
        e.preventDefault();
        if (linkedOk) {
          closeActionDialog();
          return;
        }
        statusEl.innerHTML = "";
        submitBtn.disabled = true;
        submitBtn.textContent = t("ebcode.verifying");
        try {
          const raw = formEl.elements.code.value.trim();
          const res = await api("/api/integrations/enable-banking/exchange", {
            method: "POST",
            body: JSON.stringify({ code: raw }),
          });
          linkedOk = true;
          const isZero = Boolean(res.zero_accounts);
          const okText = res.review_required
            ? t("ebcode.ok_pending", { n: res.pending ?? 1 })
            : (isZero ? t("ebcode.ok_zero") : t("ebcode.ok_done"));
          statusEl.innerHTML = `<div class="banner ${isZero ? "warn" : ""}" style="margin:0;${isZero ? "" : "border-color:var(--good);color:var(--good);background:rgba(14,124,90,0.08)"}">${esc(okText)}</div>`;
          formEl.elements.code.disabled = true;
          cancelBtn.hidden = true;
          submitBtn.disabled = false;
          submitBtn.textContent = t("ebcode.done");
          if (res.review_required) state.page = "accounts";
          await loadAll();
        } catch (err) {
          const msg = err?.message || "Authorization not completed";
          statusEl.innerHTML = `<div class="banner warn" style="margin:0">${esc(t("ebcode.err_prefix"))}${esc(msg)}</div>`;
          submitBtn.disabled = false;
          submitBtn.textContent = t("ebcode.submit");
        }
      };
    },
  );
  // Result of connecting a broker: the keys are saved either way, so a failed import only offers a retry.
  const showBrokerResult = (provider, res) => {
    const line = (ok, text) => `<div class="list-row" style="justify-content:flex-start;gap:8px"><span style="color:var(--${ok ? "good" : "warn"})">${ok ? "✓" : "!"}</span><span>${esc(text)}</span></div>`;
    openActionDialog(BROKERS[provider].title, "Read-only holdings sync (credentials stored encrypted on this device)", `
      <div data-no-i18n>
        ${line(true, t("et.keys_saved"))}
        ${res.sync ? line(true, t("et.imported", { n: res.sync.position_count })) : line(false, `${t("et.import_failed")} ${res.translated ? res.sync_error : translateError(res.sync_error)}`)}
        ${res.sync ? line(Boolean(res.sync.cash), cashLine(res.sync, provider)) : ""}
        ${res.sync?.fx_missing ? line(false, t("et.fx_missing")) : ""}
        <div class="u-row-end" style="margin-top:14px">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("et.close"))}</button>
          ${res.sync ? `<button class="ctl primary" type="button" id="m-et-view">${esc(t("et.view"))}</button>` : `<button class="ctl primary" type="button" id="m-et-retry">${esc(t("et.retry"))}</button>`}
        </div>
      </div>`, () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      const view = document.getElementById("m-et-view");
      if (view) view.onclick = () => { closeActionDialog(); state.page = "holdings"; render(); };
      const retry = document.getElementById("m-et-retry");
      if (retry) retry.onclick = async () => {
        retry.disabled = true;
        let next;
        try {
          next = { sync: await api(`/api/integrations/${provider}/sync`, { method: "POST" }) };
          await loadAll();
        } catch (err) { next = { sync_error: err.message, translated: true }; }
        closeActionDialog();
        showBrokerResult(provider, next);
      };
    });
  };
  const openBrokerModal = provider => {
    const broker = BROKERS[provider];
    const et = state.integrations?.[provider] || {};
    const daily = et.configured ? Boolean(state.integrations?.settings?.[provider]?.auto_sync_enabled) : true;
    const replaced = et.configured ? 0 : (state.wealth?.positions || []).filter(p => p.account_name === broker.name).length;
    openActionDialog(broker.title, "Read-only holdings sync (credentials stored encrypted on this device)", `
      <form id="m-et-form" class="stack u-gap-10">
        ${keyPageHtml(provider)}
        ${broker.noDemo ? "" : `<label class="field">Environment<select name="env"><option value="real" ${et.environment === "real" ? "selected" : ""}>Real</option><option value="demo" ${et.environment === "demo" ? "selected" : ""}>Demo</option></select></label>`}
        <label class="field">${esc(broker.keyLabel)} ${et.public_key_masked ? `(${esc(et.public_key_masked)})` : ""}<input name="pub" type="password" placeholder="Leave blank to keep saved key"></label>
        <label class="field">${esc(broker.secretLabel)} ${et.has_user_key ? "(Saved encrypted)" : ""}<input name="sec" type="password" placeholder="Leave blank to keep saved key"></label>
        ${broker.passphrase ? `<label class="field">Passphrase ${et.has_user_key ? "(Saved encrypted)" : ""}<input name="passphrase" type="password" placeholder="Leave blank to keep saved key"></label>` : ""}
        <label class="switch" data-no-i18n><input type="checkbox" name="auto_sync" ${daily ? "checked" : ""}> <span>${esc(t("et.daily"))}<br><small class="tx-sub">${esc(t("et.daily_hint"))}</small></span></label>
        ${replaced ? `<p class="tx-sub" style="color:var(--warn)" data-no-i18n>${esc(t("broker.replaces", { n: replaced, name: broker.name }))}</p>` : ""}
        <div id="m-et-err" class="tx-sub" style="color:var(--bad);min-height:16px" role="alert"></div>
        <div class="u-row-end">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
          <button class="ctl primary" type="submit" id="m-et-submit">Verify &amp; save</button>
        </div>
      </form>`, () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      bindKeyPage(provider);
      document.getElementById("m-et-form").onsubmit = async e => {
        e.preventDefault();
        const errEl = document.getElementById("m-et-err");
        const submitBtn = document.getElementById("m-et-submit");
        errEl.textContent = "";
        submitBtn.disabled = true;
        submitBtn.textContent = "Verifying…";
        try {
          const res = await api(`/api/credentials/${provider}`, {
            method: "PUT",
            body: JSON.stringify({
              environment: e.target.env?.value || "real",
              passphrase: e.target.passphrase?.value || null,
              public_key: e.target.pub.value || null,
              secret_key: e.target.sec.value || null,
              auto_sync: e.target.auto_sync.checked,
              verify: true,
            }),
          });
          await loadAll();
          closeActionDialog();
          showBrokerResult(provider, res);
        } catch (err) {
          errEl.textContent = err.message || "Connection verification failed";
        } finally {
          submitBtn.disabled = false;
          submitBtn.textContent = "Verify & save";
        }
      };
    });
  };
  // Bank keys come first; once they are saved the same button goes straight to choosing a bank.
  const startBankLink = () => (state.integrations?.enable_banking?.configured ? openEbLinkWizard : openEbModal)();
  const btnLinkBank = document.getElementById("btn-link-bank");
  if (btnLinkBank) btnLinkBank.onclick = startBankLink;
  const btnAddConn = document.getElementById("btn-add-connection");
  if (btnAddConn) btnAddConn.onclick = () => {
    const ebDone = Boolean(state.integrations?.enable_banking?.configured);
    const disabledStyle = "text-align:left;padding:12px 14px;opacity:0.55;cursor:not-allowed";
    const activeStyle = "text-align:left;padding:12px 14px";
    openActionDialog(
      "Add a connection",
      "Choose how you want to bring transactions or holdings into Finora",
      `<div class="stack u-gap-10">
        <button type="button" class="event-card" id="pick-conn-eb" style="${activeStyle}">
          <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
            <strong>Bank sync (Enable Banking)</strong>
            ${ebDone ? `<span class="tag ok" data-no-i18n>${esc(t("conn.already_badge"))}</span>` : ""}
          </div>
          <div class="tx-sub" ${ebDone ? "data-no-i18n" : ""}>${ebDone ? esc(t("conn.eb_already_sub")) : "Recommended — automatic European bank sync"}</div>
        </button>
        ${Object.entries(BROKERS).map(([id, b]) => {
          const done = Boolean(state.integrations?.[id]?.configured);
          return `<button type="button" class="event-card" data-broker-add="${id}" ${done ? "disabled" : ""} style="${done ? disabledStyle : activeStyle}">
          <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
            <strong>${b.card}</strong>
            ${done ? `<span class="tag ok" data-no-i18n>${esc(t("conn.already_badge"))}</span>` : ""}
          </div>
          <div class="tx-sub" ${done ? "data-no-i18n" : ""}>${done ? esc(t("conn.et_already_sub")) : b.sub}</div>
        </button>`;
        }).join("")}
        <button type="button" class="event-card" id="pick-conn-holdings" style="${activeStyle}" data-no-i18n>
          <strong>${esc(t("hcsv.title"))}</strong>
          <div class="tx-sub">${esc(t("hcsv.sub"))}</div>
        </button>
        <button type="button" class="event-card" id="pick-conn-cash" style="${activeStyle}" data-no-i18n>
          <strong>${esc(t("conn.cash_title"))}</strong>
          <div class="tx-sub">${esc(t("conn.cash_sub"))}</div>
        </button>
        <button type="button" class="event-card" id="pick-conn-csv" style="${activeStyle}">
          <strong>Upload CSV file (manual)</strong>
          <div class="tx-sub">Optional fallback if your bank isn't supported</div>
        </button>
      </div>`,
      () => {
        document.getElementById("pick-conn-cash").onclick = openCashAccountModal;
        document.getElementById("pick-conn-holdings").onclick = openHoldingsCsvModal;
        document.getElementById("pick-conn-csv").onclick = openCsvModal;
        document.getElementById("pick-conn-eb").onclick = startBankLink;
        document.querySelectorAll("[data-broker-add]:not([disabled])").forEach(b => { b.onclick = () => openBrokerModal(b.dataset.brokerAdd); });
      },
    );
  };
  const btnQuickCsv = document.getElementById("btn-quick-csv");
  if (btnQuickCsv) btnQuickCsv.onclick = openCsvModal;
  const btnEditEb = document.getElementById("btn-edit-eb");
  if (btnEditEb) btnEditEb.onclick = openEbModal;
  document.querySelectorAll("[data-broker-edit]").forEach(b => { b.onclick = () => openBrokerModal(b.dataset.brokerEdit); });

  /* MCP server (external AI access) controls */
  const btnMcpToggle = document.getElementById("btn-mcp-toggle");
  if (btnMcpToggle) btnMcpToggle.onclick = async () => {
    const enable = btnMcpToggle.dataset.next === "1";
    try {
      const res = await api("/api/mcp/settings", {
        method: "PUT",
        body: JSON.stringify({
          enabled: enable,
          port: Number(state.mcpStatus?.port || 17422),
          allow_raw_transactions: Boolean(state.mcpStatus?.allow_raw_transactions),
          allow_write: Boolean(state.mcpStatus?.allow_write),
          allow_external_assets: Boolean(state.mcpStatus?.allow_external_assets),
        }),
      });
      if (res.new_token) state.mcpNewToken = res.new_token;
      else if (!enable) state.mcpNewToken = "";
      state.mcpStatus = res;
      toast(enable ? "MCP server turned on" : "MCP server turned off");
      render();
    } catch (err) { toast(err.message); }
  };
  document.querySelectorAll("[data-mcp-tool-toggle]").forEach(cb => {
    cb.onchange = () => {
      const tools = state.mcpStatus?.tools || [];
      state.mcpDraft = stageTool(state.mcpDraft, tools, cb.dataset.mcpToolToggle, cb.checked);
      cb.nextElementSibling.textContent = t(cb.checked ? "mcp.tool_on" : "mcp.tool_off");
      const n = changedTools(state.mcpDraft, tools).length;
      document.getElementById("mcp-save-bar").hidden = !n;
      document.getElementById("mcp-save-count").textContent = t("mcp.unsaved", { n });
    };
  });
  const btnMcpSave = document.getElementById("btn-mcp-save-tools");
  if (btnMcpSave) btnMcpSave.onclick = async () => {
    btnMcpSave.disabled = true;
    try {
      state.mcpStatus = await api("/api/mcp/settings", {
        method: "PUT",
        body: JSON.stringify({
          enabled: Boolean(state.mcpStatus?.enabled),
          port: Number(state.mcpStatus?.port || 17422),
          enabled_tools: enabledToolsForSave(state.mcpDraft, state.mcpStatus?.tools || []),
        }),
      });
      state.mcpDraft = {};
      toast(t("mcp.saved"));
      render();
    } catch (err) {
      btnMcpSave.disabled = false;
      toast(err.message);
    }
  };
  const btnMcpDiscard = document.getElementById("btn-mcp-discard-tools");
  if (btnMcpDiscard) btnMcpDiscard.onclick = () => {
    state.mcpDraft = {};
    render();
  };

  const btnMcpRefreshExt = document.getElementById("btn-mcp-refresh-ext");
  if (btnMcpRefreshExt) btnMcpRefreshExt.onclick = async () => {
    try {
      const [ms, ext] = await Promise.all([
        api("/api/mcp/status"),
        api("/api/mcp/external-assets"),
      ]);
      state.mcpStatus = ms;
      state.externalAssetsData = ext || { count: 0, account_count: 0, accounts: [], items: [] };
      render();
    } catch (err) { toast(err.message); }
  };
  const btnMcpClearExt = document.getElementById("btn-mcp-clear-ext");
  if (btnMcpClearExt) btnMcpClearExt.onclick = () => {
    const n = Number(state.mcpStatus?.external_asset_count || 0);
    if (!n) return;
    openConfirmDialog({
      title: t("mcp.ext_clear_title"),
      message: t("mcp.ext_clear_confirm", { n }),
      confirmLabel: t("mcp.ext_clear"),
      danger: true,
      onConfirm: async () => {
        try {
          const res = await api("/api/mcp/external-assets", { method: "DELETE" });
          toast(t("mcp.ext_cleared", { n: res.cleared ?? n }));
          await loadAll();
        } catch (err) { toast(err.message); }
      },
    });
  };
  document.querySelectorAll("[data-del-ext-acct]").forEach(btn => {
    btn.onclick = e => {
      e.preventDefault();
      e.stopPropagation();
      const acct = btn.dataset.delExtAcct;
      const lbl = btn.dataset.delExtLbl;
      const n = Number(btn.dataset.delExtN || 0);
      openConfirmDialog({
        title: t("mcp.ext_del_acct_title"),
        message: t("mcp.ext_del_acct_confirm", { acct, lbl, n }),
        confirmLabel: t("mcp.ext_del_acct"),
        danger: true,
        onConfirm: async () => {
          try {
            const q = new URLSearchParams({ source_label: lbl, account_name: acct });
            const res = await api(`/api/mcp/external-assets?${q}`, { method: "DELETE" });
            toast(t("mcp.ext_cleared", { n: res.cleared ?? n }));
            await loadAll();
          } catch (err) { toast(err.message); }
        },
      });
    };
  });

  const btnMcpRotate = document.getElementById("btn-mcp-rotate");
  if (btnMcpRotate) btnMcpRotate.onclick = () => {
    openConfirmDialog({
      title: t("mcp.rotate_title"),
      message: t("mcp.rotate_confirm"),
      confirmLabel: t("mcp.rotate_cta"),
      danger: true,
      onConfirm: async () => {
        try {
          const res = await api("/api/mcp/rotate-token", { method: "POST" });
          state.mcpStatus = res;
          state.mcpNewToken = res.new_token || "";
          toast("New MCP token generated — copy it now");
          render();
        } catch (err) { toast(err.message); }
      },
    });
  };
  const btnMcpCopyUrl = document.getElementById("btn-mcp-copy-url");
  if (btnMcpCopyUrl) btnMcpCopyUrl.onclick = async () => {
    const ok = await copyTextSafe(state.mcpStatus?.url || `http://127.0.0.1:${state.mcpStatus?.port || 17422}/mcp`);
    toast(ok ? "MCP URL copied" : "Copy failed");
  };
  const btnMcpCopyTok = document.getElementById("btn-mcp-copy-tok");
  if (btnMcpCopyTok) btnMcpCopyTok.onclick = async () => {
    const ok = await copyTextSafe(state.mcpNewToken || "");
    toast(ok ? "Token copied" : "Copy failed");
  };
  const btnMcpCopyJson = document.getElementById("btn-mcp-copy-json");
  if (btnMcpCopyJson) btnMcpCopyJson.onclick = async () => {
    const cfg = JSON.stringify({
      mcpServers: {
        finora: {
          url: state.mcpStatus?.url || `http://127.0.0.1:${state.mcpStatus?.port || 17422}/mcp`,
          headers: { Authorization: `Bearer ${state.mcpNewToken || "<your-mcp-token>"}` },
        },
      },
    }, null, 2);
    const ok = await copyTextSafe(cfg);
    toast(ok ? "Client JSON copied" : "Copy failed");
  };
  const btnMcpCopyPrompt = document.getElementById("btn-mcp-copy-prompt");
  if (btnMcpCopyPrompt) btnMcpCopyPrompt.onclick = async () => {
    const url = state.mcpStatus?.url || `http://127.0.0.1:${state.mcpStatus?.port || 17422}/mcp`;
    const ok = await copyTextSafe(t("mcp.prompt_text", { url }));
    toast(ok ? t("mcp.prompt_copied") : "Copy failed");
  };
  const mcpPortForm = document.getElementById("mcp-port-form");
  if (mcpPortForm) mcpPortForm.onsubmit = async e => {
    e.preventDefault();
    try {
      const res = await api("/api/mcp/settings", {
        method: "PUT",
        body: JSON.stringify({
          enabled: Boolean(state.mcpStatus?.enabled),
          port: Number(e.target.port.value),
          allow_raw_transactions: Boolean(state.mcpStatus?.allow_raw_transactions),
          allow_write: Boolean(state.mcpStatus?.allow_write),
          allow_external_assets: Boolean(state.mcpStatus?.allow_external_assets),
        }),
      });
      state.mcpStatus = res;
      toast(`MCP listening on 127.0.0.1:${res.port}`);
      render();
    } catch (err) { toast(err.message); }
  };

  /* Add-on-demand Device Pairing modal */
  const btnTopConflicts = document.getElementById("btn-topbar-conflicts");
  if (btnTopConflicts) btnTopConflicts.onclick = () => openConflictModal(0);
  const btnOpenConflicts = document.getElementById("btn-open-conflicts");
  if (btnOpenConflicts) btnOpenConflicts.onclick = () => openConflictModal(0);
  const btnPairModal = document.getElementById("btn-pair-device-modal");
  if (btnPairModal) btnPairModal.onclick = async () => {
    const ns = state.networkStatus;
    if (!ns || ns.lan_running) {
      document.getElementById("ws-pair-qr-btn")?.click();
      return;
    }
    if (!ns.auth_configured) {
      toast("Create an account in Security first");
      return;
    }
    openActionDialog(
      "Pair a phone or tablet",
      "3 quick steps — encrypted over your home Wi-Fi or Tailscale",
      `<div class="stack u-gap-12">
        <div class="guide-steps" style="grid-template-columns:1fr;gap:10px">
          <div class="guide-step"><span>1</span><div><strong>Turn on encrypted sharing (HTTPS)</strong><div class="tx-sub">Opens port ${ns.port} on your Wi-Fi only (your Mac app stays on loopback).</div></div></div>
          <div class="guide-step"><span>2</span><div><strong>Join the same Wi-Fi</strong><div class="tx-sub">Or use Tailscale when away from home.</div></div></div>
          <div class="guide-step"><span>3</span><div><strong>Scan the QR code</strong><div class="tx-sub">Pairs automatically with the Finora mobile app.</div></div></div>
        </div>
        <div class="u-row-end">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
          <button class="ctl primary" type="button" id="m-enable-lan">Turn on &amp; show QR</button>
        </div>
      </div>`,
      () => {
        document.getElementById("ad-cancel").onclick = closeActionDialog;
        document.getElementById("m-enable-lan").onclick = async () => {
          try {
            const res = await api("/api/network/settings", {
              method: "PUT",
              body: JSON.stringify({ lan_enabled: true, tls_enabled: true, port: ns.port }),
            });
            state.networkStatus = res;
            closeActionDialog();
            render();
            document.getElementById("ws-pair-qr-btn")?.click();
          } catch (err) { toast(err.message); }
        };
      },
    );
  };
  const btnStopLan = document.getElementById("btn-stop-lan");
  if (btnStopLan) btnStopLan.onclick = async () => {
    try {
      const res = await api("/api/network/settings", {
        method: "PUT",
        body: JSON.stringify({ lan_enabled: false, tls_enabled: state.networkStatus?.tls_enabled ?? true, port: state.networkStatus?.port || 17421 }),
      });
      state.networkStatus = res;
      toast("Phone sharing turned off");
      render();
    } catch (err) { toast(err.message); }
  };

  /* Direct Integrations: Enable Banking & eToro */
  const ebMapForm = document.getElementById("eb-mapping-form");
  if (ebMapForm) ebMapForm.onsubmit = async e => {
    e.preventDefault();
    try {
      const mappings = Array.from(ebMapForm.querySelectorAll("[data-map-uid]")).map(sel => {
        const val = sel.value;
        if (val.startsWith("link:")) {
          return { external_uid: sel.dataset.mapUid, action: "link", target_account_id: val.slice(5) };
        }
        if (val === "skip") {
          return { external_uid: sel.dataset.mapUid, action: "skip" };
        }
        return { external_uid: sel.dataset.mapUid, action: "create" };
      });
      const r = await api("/api/integrations/enable-banking/confirm-mapping", {
        method: "POST",
        body: JSON.stringify({ mappings, date_from: state.ebBackfillDate || null }),
      });
      toast(`Mapped ${r.confirmed_accounts} acct(s): +${r.inserted} tx (${r.skipped_duplicates} dups skipped)`);
      await loadAll();
    } catch (err) { toast(err.message); }
  };

  const ebf = document.getElementById("eb-cred-form");
  if (ebf) ebf.onsubmit = async e => {
    e.preventDefault();
    try {
      await api("/api/credentials/enablebanking", { method: "PUT", body: JSON.stringify({ application_id: ebf.elements.app_id.value || null, private_key_pem: ebf.elements.pem.value || null }) });
      toast("Enable Banking credentials encrypted & saved"); await loadAll();
    } catch (err) { toast(err.message); }
  };
  const EB_COUNTRIES = ["NL", "BE", "DE", "FR", "ES", "IT", "AT", "IE", "PT", "PL", "LU", "SE", "NO", "DK", "FI", "GB", "CZ", "SK", "HU", "RO", "BG", "HR", "SI", "EE", "LV", "LT", "GR", "CY", "MT", "IS", "LI"];
  const openEbLinkWizard = () => {
    const wiz = {
      step: 1,
      country: localStorage.getItem("finora_eb_last_country") || "NL",
      psuType: "personal",
      banks: [],
      search: "",
      selectedBank: null,
      redirectUrl: getEbRedirectUrl(),
      validDays: 89,
      err: "",
      loading: false,
    };
    let unlistenAuth = null;
    const cleanupAuthListener = () => {
      if (typeof unlistenAuth === "function") {
        try { unlistenAuth(); } catch {}
        unlistenAuth = null;
      }
    };
    const openBankAuthWindow = async url => {
      const inv = window.__TAURI__?.core?.invoke;
      if (inv) {
        try {
          await inv("open_bank_auth_window", { url });
          return true;
        } catch (e) {
          wiz.err = e?.message || String(e);
          return false;
        }
      }
      const w = window.open(url, "_blank", "noopener,noreferrer");
      return Boolean(w);
    };
    const exchangeCodeInWizard = async (codeRaw, formEl, submitBtn, statusEl, backBtn, reopenBtn, browserBtn) => {
      statusEl.innerHTML = "";
      if (submitBtn) {
        submitBtn.disabled = true;
        submitBtn.textContent = t("ebcode.verifying");
      }
      try {
        const res = await api("/api/integrations/enable-banking/exchange", {
          method: "POST",
          body: JSON.stringify({ code: codeRaw }),
        });
        cleanupAuthListener();
        const isZero = Boolean(res.zero_accounts);
        const okText = res.review_required
          ? t("ebcode.ok_pending", { n: res.pending ?? 1 })
          : (isZero ? t("ebcode.ok_zero") : t("ebcode.ok_done"));
        statusEl.innerHTML = `<div class="banner ${isZero ? "warn" : ""}" style="margin:0;${isZero ? "" : "border-color:var(--good);color:var(--good);background:rgba(14,124,90,0.08)"}">${esc(okText)}</div>`;
        if (formEl?.elements?.code) formEl.elements.code.disabled = true;
        if (backBtn) backBtn.hidden = true;
        if (reopenBtn) reopenBtn.hidden = true;
        if (browserBtn) browserBtn.hidden = true;
        if (submitBtn) {
          submitBtn.disabled = false;
          submitBtn.textContent = t("ebcode.done");
          submitBtn.dataset.done = "1";
        }
        if (res.review_required) state.page = "accounts";
        await loadAll();
        return true;
      } catch (err) {
        const msg = err?.message || "Authorization not completed";
        statusEl.innerHTML = `<div class="banner warn" style="margin:0">${esc(t("ebcode.err_prefix"))}${esc(msg)}</div>`;
        if (submitBtn) {
          submitBtn.disabled = false;
          submitBtn.textContent = t("ebcode.submit");
        }
        return false;
      }
    };
    const renderWiz = () => {
      const sub = wiz.step === 1
        ? t("ebw.sub1")
        : (wiz.step === 2 ? t("ebw.sub2", { n: wiz.banks.length, c: wiz.country }) : (wiz.step === 4 ? t("ebw.wait_sub") : t("ebw.sub3")));
      const activeStepIdx = wiz.step >= 3 ? 3 : wiz.step;
      const stepsBar = `<div style="display:flex;gap:6px;margin-bottom:14px" data-no-i18n>
        ${[t("ebw.step1"), t("ebw.step2"), t("ebw.step3")].map((lbl, idx) => {
          const n = idx + 1;
          const active = activeStepIdx === n;
          const done = activeStepIdx > n;
          return `<span class="tag ${active ? "" : (done ? "ok" : "")}" style="flex:1;justify-content:center;padding:5px 8px;${active ? "background:var(--accent-fill);color:#fff" : ""}">${esc(lbl)}</span>`;
        }).join("")}
      </div>`;
      let body = "";
      if (wiz.step === 1) {
        body = `
          <div class="stack u-gap-12" data-no-i18n>
            ${wiz.err ? `<div class="banner warn" style="margin:0">${esc(wiz.err)}</div>` : ""}
            <label class="field">${esc(t("ebw.country"))}
              <select id="ebw-country">
                ${EB_COUNTRIES.map(code => `<option value="${code}" ${wiz.country === code ? "selected" : ""}>${code} — ${esc(countryName(code))}</option>`).join("")}
              </select>
            </label>
            <label class="field">${esc(t("ebw.acct_type"))}
              <select id="ebw-psu">
                <option value="personal" ${wiz.psuType === "personal" ? "selected" : ""}>${esc(t("ebw.personal"))}</option>
                <option value="business" ${wiz.psuType === "business" ? "selected" : ""}>${esc(t("ebw.business"))}</option>
              </select>
            </label>
            <div class="u-row-end">
              <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
              <button class="ctl primary" type="button" id="ebw-next-1" ${wiz.loading ? "disabled" : ""}>${wiz.loading ? esc(t("ebw.loading")) : esc(t("ebw.next"))}</button>
            </div>
          </div>`;
      } else if (wiz.step === 2) {
        const q = wiz.search.trim().toLowerCase();
        const filtered = q ? wiz.banks.filter(b => `${b.name} ${b.country}`.toLowerCase().includes(q)) : wiz.banks;
        body = `
          <div class="stack u-gap-10" data-no-i18n>
            ${wiz.err ? `<div class="banner warn" style="margin:0">${esc(wiz.err)}</div>` : ""}
            <input class="input" id="ebw-search" placeholder="${esc(t("ebw.search_ph"))}" value="${esc(wiz.search)}" autocomplete="off">
            <div id="ebw-bank-list" style="max-height:260px;overflow-y:auto;display:grid;gap:6px;padding-right:2px">
              ${filtered.length ? filtered.map(b => {
                const picked = wiz.selectedBank && wiz.selectedBank.name === b.name && wiz.selectedBank.country === b.country;
                return `<button type="button" class="event-card" data-ebw-bank="${esc(b.name)}|${esc(b.country)}" style="text-align:left;padding:10px 12px;${picked ? "border-color:var(--cobalt);background:rgba(29,78,216,0.08)" : ""}">
                  <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
                    <strong>${esc(b.name)}</strong>
                    <span class="tag ${picked ? "ok" : ""}">${picked ? "✓ " : ""}${esc(b.country)}</span>
                  </div>
                </button>`;
              }).join("") : `<div class="tx-sub" style="padding:12px 4px">${esc(t("ebw.no_banks"))}</div>`}
            </div>
            <div class="u-row-end">
              <button class="ctl ghost" type="button" id="ebw-back-2">${esc(t("ebw.back"))}</button>
              <button class="ctl primary" type="button" id="ebw-next-2" ${wiz.selectedBank ? "" : "disabled"}>${esc(t("ebw.next"))}</button>
            </div>
          </div>`;
      } else if (wiz.step === 4) {
        body = `
          <form id="ebw-form-4" class="stack u-gap-12" data-no-i18n>
            <div class="guide-box" style="margin:0">
              <strong>${esc(wiz.selectedBank?.name || "")}</strong>
              <div class="tx-sub" style="margin-top:3px">${esc(t("ebw.wait_hint"))}</div>
            </div>
            <label class="field">${esc(t("ebcode.label"))}
              <textarea name="code" rows="3" placeholder="Paste either the code or https://...?code=..." required></textarea>
            </label>
            <div id="ebw-wait-status" role="alert">${wiz.err ? `<div class="banner warn" style="margin:0">${esc(t("ebcode.err_prefix"))}${esc(wiz.err)}</div>` : ""}</div>
            <div class="u-row-end" style="justify-content:space-between;flex-wrap:wrap;gap:8px">
              <div style="display:flex;gap:6px;flex-wrap:wrap">
                <button class="ctl sm" type="button" id="ebw-reopen">${esc(t("ebw.reopen"))}</button>
                <button class="ctl sm ghost" type="button" id="ebw-open-browser">${esc(t("ebw.open_browser"))}</button>
              </div>
              <div style="display:flex;gap:8px">
                <button class="ctl ghost" type="button" id="ebw-back-4">${esc(t("ebw.back"))}</button>
                <button class="ctl primary" type="submit" id="ebw-wait-submit">${esc(t("ebcode.submit"))}</button>
              </div>
            </div>
          </form>`;
      } else {
        body = `
          <form id="ebw-form-3" class="stack u-gap-12" data-no-i18n>
            ${wiz.err ? `<div class="banner warn" style="margin:0">${esc(wiz.err)}</div>` : ""}
            <div class="guide-box" style="margin:0">
              <strong>${esc(wiz.selectedBank?.name || "")}</strong>
              <div class="tx-sub" style="margin-top:3px">${esc(wiz.country)} · ${wiz.psuType === "business" ? esc(t("ebw.business")) : esc(t("ebw.personal"))}</div>
            </div>
            <label class="field">${esc(t("ebw.redirect_url"))}
              <input id="ebw-redirect" type="url" value="${esc(wiz.redirectUrl)}" required>
            </label>
            <label class="field">${esc(t("ebw.valid_days"))}
              <select id="ebw-days">
                ${[30, 60, 89, 90].map(d => `<option value="${d}" ${wiz.validDays === d ? "selected" : ""}>${esc(t("ebw.days_opt", { n: d }))}</option>`).join("")}
              </select>
            </label>
            <div class="tx-sub">${esc(t("ebw.hint"))}</div>
            <div class="u-row-end">
              <button class="ctl ghost" type="button" id="ebw-back-3">${esc(t("ebw.back"))}</button>
              <button class="ctl primary" type="submit" id="ebw-go" ${wiz.loading ? "disabled" : ""}>${esc(t("ebw.go"))}</button>
            </div>
          </form>`;
      }
      openActionDialog(t("ebw.title"), sub, stepsBar + body, () => {
        const cancelBtn = document.getElementById("ad-cancel");
        if (cancelBtn) cancelBtn.onclick = closeActionDialog;
        if (wiz.step === 1) {
          document.getElementById("ebw-country").onchange = e => { wiz.country = e.target.value; };
          document.getElementById("ebw-psu").onchange = e => { wiz.psuType = e.target.value; };
          document.getElementById("ebw-next-1").onclick = async () => {
            wiz.err = "";
            wiz.loading = true;
            renderWiz();
            try {
              localStorage.setItem("finora_eb_last_country", wiz.country);
              const list = await api(`/api/integrations/enable-banking/aspsps?country=${encodeURIComponent(wiz.country)}&psu_type=${encodeURIComponent(wiz.psuType)}`);
              wiz.banks = Array.isArray(list) ? list : [];
              wiz.selectedBank = wiz.banks.length === 1 ? wiz.banks[0] : null;
              wiz.search = "";
              wiz.step = 2;
            } catch (err) {
              wiz.err = err.message || "Failed loading banks";
            } finally {
              wiz.loading = false;
              renderWiz();
            }
          };
        } else if (wiz.step === 2) {
          const bindBankBtns = () => {
            document.querySelectorAll("[data-ebw-bank]").forEach(btn => {
              btn.onclick = () => {
                const [name, country] = btn.dataset.ebwBank.split("|");
                wiz.selectedBank = wiz.banks.find(b => b.name === name && b.country === country) || { name, country };
                const prevScroll = document.getElementById("ebw-bank-list")?.scrollTop || 0;
                renderWiz();
                const nl = document.getElementById("ebw-bank-list");
                if (nl) nl.scrollTop = prevScroll;
              };
            });
          };
          const sInp = document.getElementById("ebw-search");
          if (sInp) {
            sInp.oninput = e => {
              wiz.search = e.target.value;
              const q = wiz.search.trim().toLowerCase();
              const flt = q ? wiz.banks.filter(b => `${b.name} ${b.country}`.toLowerCase().includes(q)) : wiz.banks;
              const listEl = document.getElementById("ebw-bank-list");
              if (!listEl) return;
              listEl.innerHTML = flt.length ? flt.map(b => {
                const picked = wiz.selectedBank && wiz.selectedBank.name === b.name && wiz.selectedBank.country === b.country;
                return `<button type="button" class="event-card" data-ebw-bank="${esc(b.name)}|${esc(b.country)}" style="text-align:left;padding:10px 12px;${picked ? "border-color:var(--cobalt);background:rgba(29,78,216,0.08)" : ""}">
                  <div style="display:flex;justify-content:space-between;align-items:center;gap:8px">
                    <strong>${esc(b.name)}</strong>
                    <span class="tag ${picked ? "ok" : ""}">${picked ? "✓ " : ""}${esc(b.country)}</span>
                  </div>
                </button>`;
              }).join("") : `<div class="tx-sub" style="padding:12px 4px">${esc(t("ebw.no_banks"))}</div>`;
              bindBankBtns();
            };
          }
          bindBankBtns();
          document.getElementById("ebw-back-2").onclick = () => { wiz.err = ""; wiz.step = 1; renderWiz(); };
          document.getElementById("ebw-next-2").onclick = () => { if (wiz.selectedBank) { wiz.err = ""; wiz.step = 3; renderWiz(); } };
        } else if (wiz.step === 4) {
          const reopenBtn = document.getElementById("ebw-reopen");
          const browserBtn = document.getElementById("ebw-open-browser");
          const backBtn = document.getElementById("ebw-back-4");
          const formEl = document.getElementById("ebw-form-4");
          const submitBtn = document.getElementById("ebw-wait-submit");
          const statusEl = document.getElementById("ebw-wait-status");
          if (reopenBtn) reopenBtn.onclick = () => { if (wiz.authUrl) openBankAuthWindow(wiz.authUrl); };
          if (browserBtn) browserBtn.onclick = () => { if (wiz.authUrl) openExternally(wiz.authUrl); };
          if (backBtn) backBtn.onclick = () => { cleanupAuthListener(); wiz.err = ""; wiz.step = 3; renderWiz(); };

          cleanupAuthListener();
          const listenFn = window.__TAURI__?.event?.listen;
          if (listenFn) {
            listenFn("bank-auth-result", async ev => {
              const p = ev?.payload || {};
              if (p.error) {
                wiz.err = p.error;
                statusEl.innerHTML = `<div class="banner warn" style="margin:0">${esc(t("ebcode.err_prefix"))}${esc(p.error)}</div>`;
              } else if (p.code) {
                formEl.elements.code.value = p.code;
                await exchangeCodeInWizard(p.code, formEl, submitBtn, statusEl, backBtn, reopenBtn, browserBtn);
              }
            }).then(fn => { unlistenAuth = fn; }).catch(() => {});
          }

          formEl.onsubmit = async e => {
            e.preventDefault();
            if (submitBtn.dataset.done === "1") { cleanupAuthListener(); closeActionDialog(); return; }
            await exchangeCodeInWizard(formEl.elements.code.value.trim(), formEl, submitBtn, statusEl, backBtn, reopenBtn, browserBtn);
          };
        } else {
          document.getElementById("ebw-back-3").onclick = () => { wiz.err = ""; wiz.step = 2; renderWiz(); };
          document.getElementById("ebw-redirect").oninput = e => { wiz.redirectUrl = e.target.value; };
          document.getElementById("ebw-days").onchange = e => { wiz.validDays = Number(e.target.value) || 89; };
          document.getElementById("ebw-form-3").onsubmit = async e => {
            e.preventDefault();
            wiz.err = "";
            wiz.loading = true;
            renderWiz();
            try {
              const rUrl = wiz.redirectUrl.trim();
              setEbRedirectUrl(rUrl);
              const res = await api("/api/integrations/enable-banking/authorize", {
                method: "POST",
                body: JSON.stringify({
                  aspsp_name: wiz.selectedBank.name,
                  country: wiz.selectedBank.country,
                  redirect_url: rUrl,
                  psu_type: wiz.psuType,
                  valid_days: wiz.validDays,
                }),
              });
              if (res.url) {
                wiz.authUrl = res.url;
                wiz.loading = false;
                wiz.step = 4;
                renderWiz();
                await openBankAuthWindow(res.url);
              } else {
                wiz.err = "No authorization URL returned";
                wiz.loading = false;
                renderWiz();
              }
            } catch (err) {
              wiz.err = err.message || "Failed starting authorization";
              wiz.loading = false;
              renderWiz();
            }
          };
        }
      });
    };
    renderWiz();
  };
  const ebPaste = document.getElementById("eb-paste-code-btn");
  if (ebPaste) ebPaste.onclick = openEbPasteModal;
  const ebdf = document.getElementById("eb-date-from");
  if (ebdf) ebdf.onchange = () => { state.ebBackfillDate = ebdf.value; };
  const ebsync = document.getElementById("eb-sync-btn");
  if (ebsync) ebsync.onclick = async () => {
    try {
      const body = state.ebBackfillDate ? { date_from: state.ebBackfillDate } : {};
      const res = await api("/api/integrations/enable-banking/sync", { method: "POST", body: JSON.stringify(body) });
      toast(`Synced ${res.inserted} new transactions (${res.skipped} duplicates skipped)`); await loadAll();
    } catch (err) { toast(err.message); }
  };
  document.querySelectorAll(".sched-form").forEach(form => {
    form.onsubmit = async e => {
      e.preventDefault();
      try {
        const prov = form.dataset.schedProv;
        await api(`/api/integrations/settings/${prov}`, {
          method: "PUT",
          body: JSON.stringify({
            auto_sync_enabled: form.elements.enabled.checked,
            interval_minutes: Number(form.elements.interval.value || 1440),
            lookback_days: form.elements.lookback ? Number(form.elements.lookback.value || 90) : 0,
          }),
        });
        toast(`Saved auto-sync settings for ${prov}`);
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-acct-save]").forEach(btn => {
    btn.onclick = async () => {
      try {
        const id = btn.dataset.acctSave;
        const inp = document.querySelector(`[data-acct-name="${CSS.escape(id)}"]`);
        await api(`/api/accounts/${encodeURIComponent(id)}`, { method: "PUT", body: JSON.stringify({ name: inp.value }) });
        toast("Account renamed");
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-acct-pause]").forEach(btn => {
    btn.onclick = async () => {
      try {
        const id = btn.dataset.acctPause;
        const paused = btn.dataset.pauseNext === "1";
        await api(`/api/accounts/${encodeURIComponent(id)}/sync-pause`, {
          method: "PUT",
          body: JSON.stringify({ paused }),
        });
        toast(paused ? t("conn.paused_toast") : t("conn.resumed_toast"));
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-acct-archive]").forEach(btn => {
    btn.onclick = async () => {
      try {
        const id = btn.dataset.acctArchive;
        const active = btn.dataset.acctNext === "1";
        await api(`/api/accounts/${encodeURIComponent(id)}/archive`, { method: "POST", body: JSON.stringify({ is_active: active }) });
        toast(active ? "Account restored" : "Account archived");
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  document.querySelectorAll("[data-acct-sync]").forEach(btn => {
    btn.onclick = async () => {
      try {
        const id = btn.dataset.acctSync;
        const body = state.ebBackfillDate ? { date_from: state.ebBackfillDate } : {};
        const r = await api(`/api/accounts/${encodeURIComponent(id)}/sync`, { method: "POST", body: JSON.stringify(body) });
        toast(`${r.account_name}: +${r.inserted} tx (${r.skipped} skipped)`);
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });
  const etf = document.getElementById("et-cred-form");
  if (etf) etf.onsubmit = async e => {
    e.preventDefault();
    try {
      await api("/api/credentials/etoro", { method: "PUT", body: JSON.stringify({ environment: etf.elements.env.value, public_key: etf.elements.pub.value || null, secret_key: etf.elements.sec.value || null }) });
      try {
        const syncRes = await api("/api/integrations/etoro/sync", { method: "POST" });
        toast(t("etoro.connected_synced", { n: Number(syncRes?.position_count ?? 0) }));
      } catch (syncErr) {
        toast(t("etoro.saved_sync_failed", { err: syncErr?.message || String(syncErr) }));
      }
      await loadAll();
    } catch (err) { toast(err.message); }
  };
  document.querySelectorAll("[data-broker-sync]").forEach(btn => {
    btn.onclick = async () => {
      const provider = btn.dataset.brokerSync;
      try {
        const res = await api(`/api/integrations/${provider}/sync`, { method: "POST" });
        toast(t("broker.synced", { name: BROKERS[provider].name, n: res.position_count }) + ` · ${cashLine(res, provider)}`); await loadAll();
      } catch (err) { toast(err.message); }
    };
  });

  /* CSV */
  const cf = document.getElementById("csv-file");
  if (cf) cf.onchange = async () => {
    const file = cf.files[0]; if (!file) return;
    state.csvFilename = file.name;
    state.csvContent = await file.text();
  };
  const cp = document.getElementById("csv-prev-btn");
  if (cp) cp.onclick = async () => {
    try {
      if (!state.csvContent) { toast("Select a CSV file first"); return; }
      state.csvPreview = await api("/api/imports/csv/preview", { method: "POST", body: JSON.stringify({ content: state.csvContent, filename: state.csvFilename }) });
      render();
    } catch (e) { toast(e.message); }
  };
  const cc = document.getElementById("csv-commit-btn");
  if (cc) cc.onclick = async () => {
    try {
      const res = await api("/api/imports/csv/commit", { method: "POST", body: JSON.stringify({ account_name: document.getElementById("csv-acct").value, content: state.csvContent }) });
      state.csvPreview = null; state.csvContent = "";
      toast(`Imported ${res.imported} rows (${res.skipped_duplicates} duplicates skipped)`);
      await loadAll();
    } catch (e) { toast(e.message); }
  };

  /* Categories & Rules */
  const catForm = document.getElementById("cat-create-form");
  if (catForm) catForm.onsubmit = async e => {
    e.preventDefault();
    try {
      await api("/api/categories", { method: "POST", body: JSON.stringify({ name: document.getElementById("cc-name").value, monthly_budget: 0, color: document.getElementById("cc-color").value }) });
      toast("Category created"); await loadAll();
    } catch (err) { toast(err.message); }
  };
  document.querySelectorAll("[data-del-cat]").forEach(b => {
    b.onclick = () => {
      const catId = b.dataset.delCat;
      const cat = state.categories.find(c => c.id === catId);
      const catName = cat ? cat.name : catId;
      const others = state.categories.filter(c => c.id !== catId && c.id !== "other");
      openActionDialog(
        t("cat.del_title", { name: catName }),
        t("cat.del_sub"),
        `<form id="f-del-cat" class="stack u-gap-12" data-no-i18n>
          <label class="field">${esc(t("cat.del_target"))}
            <select id="del-cat-target">
              <option value="other" selected>${esc(t("cat.del_uncat_opt"))}</option>
              ${others.map(c => `<option value="${esc(c.id)}">${esc(tr(c.name))}</option>`).join("")}
            </select>
          </label>
          <div class="tx-sub" id="del-cat-hint">${esc(t("cat.del_hint_uncat"))}</div>
          <div class="u-row-end">
            <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button>
            <button class="ctl danger" type="submit">${esc(t("cat.del_confirm"))}</button>
          </div>
        </form>`,
        () => {
          document.getElementById("ad-cancel").onclick = closeActionDialog;
          const sel = document.getElementById("del-cat-target");
          const hint = document.getElementById("del-cat-hint");
          sel.onchange = () => {
            hint.textContent = sel.value === "other" ? t("cat.del_hint_uncat") : t("cat.del_hint_move");
          };
          document.getElementById("f-del-cat").onsubmit = async e => {
            e.preventDefault();
            try {
              const res = await api(`/api/categories/${encodeURIComponent(catId)}?reassign_to=${encodeURIComponent(sel.value)}`, {
                method: "DELETE",
              });
              closeActionDialog();
              toast(t("cat.del_done", { n: Number(res.reassigned_transactions || 0) + Number(res.reassigned_splits || 0) }));
              await loadAll();
            } catch (err) { toast(err.message); }
          };
        },
      );
    };
  });
  document.querySelectorAll("[data-inv-mode]").forEach(btn => {
    btn.onclick = () => {
      state.invMode = btn.dataset.invMode;
      render();
    };
  });
  document.querySelectorAll("[data-inv-group]").forEach(btn => {
    btn.onclick = () => {
      state.invGroupBy = btn.dataset.invGroup;
      state.invHoverKey = null;
      render();
    };
  });
  document.querySelectorAll("[data-inv-acct]").forEach(btn => {
    btn.onclick = () => {
      state.invAccountFilter = btn.dataset.invAcct;
      state.invSelectedByMode[state.invGroupBy || "position"] = null;
      state.invHoverKey = null;
      render();
    };
  });
  document.querySelectorAll("[data-inv-range]").forEach(btn => {
    btn.onclick = async () => {
      state.invRange = btn.dataset.invRange;
      try {
        state.investmentsData = await api(`/api/investments/trends?range=${encodeURIComponent(state.invRange)}`);
      } catch (err) { toast(err.message); }
      render();
    };
  });
  document.querySelectorAll("[data-inv-check]").forEach(cb => {
    cb.onchange = () => {
      const k = cb.dataset.invCheck;
      const gb = state.invGroupBy || "position";
      if (!state.invSelectedByMode[gb]) state.invSelectedByMode[gb] = new Set();
      if (cb.checked) state.invSelectedByMode[gb].add(k);
      else state.invSelectedByMode[gb].delete(k);
      render();
    };
  });
  const invAllBtn = document.getElementById("inv-sel-all");
  if (invAllBtn) invAllBtn.onclick = () => {
    const gb = state.invGroupBy || "position";
    const data = state.investmentsData || { positions: [], points: [] };
    const { series } = buildGroupedInvestments(data, gb, state.invAccountFilter || "all");
    state.invSelectedByMode[gb] = new Set(series.map(p => p.key));
    render();
  };
  const invNoneBtn = document.getElementById("inv-sel-none");
  if (invNoneBtn) invNoneBtn.onclick = () => {
    const gb = state.invGroupBy || "position";
    state.invSelectedByMode[gb] = new Set();
    render();
  };
  const refreshInvChart = () => {
    const wrap = document.getElementById("inv-chart-wrap");
    const data = state.investmentsData;
    if (!wrap || !data) return;
    const gb = state.invGroupBy || "position";
    const { series, points } = buildGroupedInvestments(data, gb, state.invAccountFilter || "all");
    const selSet = state.invSelectedByMode[gb] || new Set();
    const sel = series.filter(p => selSet.has(p.key));
    if (sel.length) {
      wrap.innerHTML = `${buildInvestmentsChartSvg({ ...data, points }, sel, state.invMode)}<div class="chart-tip" id="inv-chart-tip" hidden></div>`;
      bindInvHover();
    }
  };
  document.querySelectorAll("[data-inv-row]").forEach(row => {
    row.onmouseenter = () => {
      state.invHoverKey = row.dataset.invRow;
      refreshInvChart();
    };
    row.onmouseleave = () => {
      state.invHoverKey = null;
      refreshInvChart();
    };
  });
  const bindInvHover = () => {
    const wrap = document.getElementById("inv-chart-wrap");
    const tip = document.getElementById("inv-chart-tip");
    const line = document.getElementById("inv-crosshair");
    const data = state.investmentsData;
    if (!wrap || !tip || !data) return;
    const gb = state.invGroupBy || "position";
    const { series, points } = buildGroupedInvestments(data, gb, state.invAccountFilter || "all");
    const selSet = state.invSelectedByMode[gb] || new Set();
    const sel = series.filter(p => selSet.has(p.key));
    const cur = data.base_currency || "EUR";
    wrap.querySelectorAll("[data-inv-idx]").forEach(rect => {
      rect.onmousemove = ev => {
        const di = Number(rect.dataset.invIdx);
        const pt = points[di];
        if (!pt) return;
        const rectBox = wrap.getBoundingClientRect();
        const xSvg = Number(rect.getAttribute("x")) + Number(rect.getAttribute("width")) / 2;
        if (line) {
          line.setAttribute("x1", String(xSvg));
          line.setAttribute("x2", String(xSvg));
          line.style.display = "";
        }
        let totalSel = 0;
        const rowsHtml = sel.map(p => {
          const val = Number(pt.values?.[p.key] ?? 0);
          totalSel += val;
          let txt = fmt(val, false, cur);
          if (state.invMode === "pct") {
            const firstPt = points.find(x => Math.abs(Number(x.values?.[p.key] ?? 0)) > 0.0001);
            const base = firstPt ? Number(firstPt.values[p.key]) : 0;
            const pct = base > 0 ? ((val - base) / base) * 100 : 0;
            txt = `${pct >= 0 ? "+" : ""}${pct.toFixed(2)}%`;
          }
          return `<div style="display:flex;justify-content:space-between;gap:14px;align-items:center"><span style="display:flex;align-items:center;gap:6px"><i style="width:8px;height:8px;border-radius:50%;background:${p._color};display:inline-block"></i>${esc(p.symbol || p.name)}</span><strong class="num">${esc(txt)}</strong></div>`;
        }).join("");
        tip.innerHTML = `<div style="font-weight:600;margin-bottom:4px">${esc(pt.date)}</div>${rowsHtml}${state.invMode !== "pct" && sel.length > 1 ? `<div style="border-top:1px solid var(--line-soft);margin-top:4px;padding-top:4px;display:flex;justify-content:space-between;gap:14px"><span>${esc(t("inv.total_lbl"))}</span><strong class="num">${fmt(totalSel, false, cur)}</strong></div>` : ""}`;
        tip.hidden = false;
        const mx = ev.clientX - rectBox.left;
        const my = ev.clientY - rectBox.top;
        const flip = mx > rectBox.width * 0.62;
        tip.style.left = flip ? "auto" : `${Math.min(rectBox.width - 180, mx + 14)}px`;
        tip.style.right = flip ? `${Math.max(8, rectBox.width - mx + 14)}px` : "auto";
        tip.style.top = `${Math.max(6, Math.min(rectBox.height - 60, my - 12))}px`;
      };
      rect.onmouseleave = () => {
        tip.hidden = true;
        if (line) line.style.display = "none";
      };
    });
  };
  bindInvHover();

  const addRuleBtn = document.getElementById("btn-add-rule");
  if (addRuleBtn) addRuleBtn.onclick = () => openActionDialog(
    "Add auto-categorize rule",
    "Sort future transactions into a category automatically",
    `<form id="m-rule-form" class="stack u-gap-12">
      <label class="field">Match rule
        <select name="kind" id="m-rule-kind">
          <option value="contains">Transaction text contains word (recommended)</option>
          <option value="exact">Store name is exactly</option>
        </select>
      </label>
      <label class="field">Word or store name
        <input name="text" id="m-rule-text" required placeholder="e.g. Uber or Albert Heijn" autofocus>
      </label>
      <label class="field">Put into category
        <select name="cat">${state.categories.map(c => `<option value="${esc(c.id)}">${esc(tr(c.name))}</option>`).join("")}</select>
      </label>
      <details class="auth-adv" id="m-rule-adv">
        <summary>Advanced: regular expression (regex)</summary>
        <label class="switch u-mt-8"><input type="checkbox" name="is_regex" id="m-rule-regex"> Match using regex (for power users, e.g. <code>uber|bolt</code>)</label>
      </details>
      <div id="m-rule-preview" class="tx-sub"></div>
      <div style="display:flex;gap:8px;justify-content:space-between;align-items:center;flex-wrap:wrap">
        <button class="ctl sm" type="button" id="m-rule-check">Check matches</button>
        <div style="display:flex;gap:8px">
          <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
          <button class="ctl primary" type="submit">Save rule</button>
        </div>
      </div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      const kindEl = document.getElementById("m-rule-kind");
      const advEl = document.getElementById("m-rule-adv");
      const reEl = document.getElementById("m-rule-regex");
      const checkBtn = document.getElementById("m-rule-check");
      const prevEl = document.getElementById("m-rule-preview");
      kindEl.onchange = () => {
        const isExact = kindEl.value === "exact";
        advEl.style.display = isExact ? "none" : "";
        checkBtn.style.display = isExact ? "none" : "";
        if (isExact) { reEl.checked = false; prevEl.textContent = ""; }
      };
      checkBtn.onclick = async () => {
        const text = document.getElementById("m-rule-text").value.trim();
        if (!text) return toast("Enter a word first");
        try {
          const r = await api("/api/rules/pattern/preview", { method: "POST", body: JSON.stringify({ pattern: text, is_regex: reEl.checked }) });
          prevEl.innerHTML = `Matches <strong>${r.match_count}</strong> existing transaction(s).`;
        } catch (err) { toast(err.message); }
      };
      document.getElementById("m-rule-form").onsubmit = async e => {
        e.preventDefault();
        const f = e.target;
        const text = f.text.value.trim();
        try {
          if (f.kind.value === "exact") {
            await api("/api/rules/merchant", { method: "POST", body: JSON.stringify({ merchant_name: text, category_id: f.cat.value }) });
          } else {
            await api("/api/rules/pattern", { method: "POST", body: JSON.stringify({ pattern: text, is_regex: Boolean(reEl.checked), category_id: f.cat.value }) });
          }
          closeActionDialog(); toast("Rule saved"); await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  document.querySelectorAll("[data-del-mrule]").forEach(b => { b.onclick = async () => { await api(`/api/rules/merchant/${b.dataset.delMrule}`, { method: "DELETE" }); toast("Rule deleted"); await loadAll(); }; });
  document.querySelectorAll("[data-del-prule]").forEach(b => { b.onclick = async () => { await api(`/api/rules/pattern/${b.dataset.delPrule}`, { method: "DELETE" }); toast("Rule deleted"); await loadAll(); }; });
  const btnAddTrule = document.getElementById("btn-add-trule");
  if (btnAddTrule) btnAddTrule.onclick = () => {
    const activeAccts = (state.accountsList || []).filter(a => a.is_active);
    if (!activeAccts.length) return toast("Add an account first");
    openActionDialog(
      t("xfer.modal_title"),
      t("xfer.modal_sub"),
      `<form id="f-add-trule" class="stack u-gap-10" data-no-i18n>
        <label class="field">${esc(t("xfer.pattern"))}<input name="pattern" required autofocus></label>
        <label class="field">${esc(t("xfer.target_label"))}
          <select name="target_account_id" required>
            ${activeAccts.map(a => `<option value="${esc(a.id)}">${esc(a.name)} (${esc(tr(a.provider))} · ${esc(a.currency)})</option>`).join("")}
          </select>
        </label>
        <label class="switch"><input type="checkbox" name="is_regex"> ${esc(t("xfer.is_regex"))}</label>
        <label class="switch"><input type="checkbox" name="apply_existing" checked> ${esc(t("xfer.apply_existing"))}</label>
        <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("drawer.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("xfer.save"))}</button></div>
      </form>`,
      () => {
        document.getElementById("ad-cancel").onclick = closeActionDialog;
        document.getElementById("f-add-trule").onsubmit = async e => {
          e.preventDefault();
          const f = e.target;
          try {
            const res = await api("/api/transfer-rules", {
              method: "POST",
              body: JSON.stringify({
                pattern: f.pattern.value.trim(),
                target_account_id: f.target_account_id.value,
                is_regex: f.is_regex.checked,
                apply_existing: f.apply_existing.checked,
              }),
            });
            closeActionDialog();
            toast(res.applied_count ? `${t("xfer.rule_saved_toast")} (${res.applied_count})` : t("xfer.save"));
            await loadAll();
          } catch (err) { toast(err.message); }
        };
      },
    );
  };
  document.querySelectorAll("[data-toggle-trule]").forEach(cb => {
    cb.onchange = async () => {
      try {
        await api(`/api/transfer-rules/${cb.dataset.toggleTrule}`, {
          method: "PUT",
          body: JSON.stringify({ is_enabled: cb.checked }),
        });
        await loadAll();
      } catch (err) { toast(err.message); render(); }
    };
  });
  document.querySelectorAll("[data-del-trule]").forEach(btn => {
    btn.onclick = async () => {
      try {
        await api(`/api/transfer-rules/${btn.dataset.delTrule}`, { method: "DELETE" });
        toast("Rule removed");
        await loadAll();
      } catch (err) { toast(err.message); }
    };
  });

  const wsForm = document.getElementById("ws-settings-form");
  if (wsForm) wsForm.onsubmit = async e => {
    e.preventDefault();
    try {
      const newStartDay = Number(wsForm.elements.start.value);
      const prevStartDay = Number(state.settings?.month_start_day || 1);
      await api("/api/settings", { method: "PUT", body: JSON.stringify({ base_currency: wsForm.elements.base.value.toUpperCase(), month_start_day: newStartDay, recurring_tolerance_pct: Number(wsForm.elements.tol.value) }) });
      if (newStartDay !== prevStartDay && state.dateMode === "cycle") {
        state.month = cycleMonthForDate(localIsoToday(), newStartDay);
      }
      localStorage.setItem("finora_prefs_reviewed", "1");
      toast("Preferences saved"); await loadAll();
    } catch (err) { toast(err.message); }
  };

  const authSetup = document.getElementById("auth-setup-form");
  if (authSetup) authSetup.onsubmit = async e => {
    e.preventDefault();
    const f = e.target;
    if (f.password.value !== f.confirm.value) { toast("Passwords do not match"); return; }
    try {
      const r = await api("/api/auth/setup", {
        method: "POST",
        body: JSON.stringify({
          username: f.username.value.trim(),
          password: f.password.value,
          device_label: IS_MAC_APP ? "macOS app" : (IS_TAURI ? "Android app" : "web"),
        }),
      });
      setSessionToken(r.session_token);
      toast(`Login enabled for ${r.username}`);
      await loadAll();
    } catch (err) { toast(err.message); }
  };
  const btnLogout = document.getElementById("btn-logout");
  if (btnLogout) btnLogout.onclick = async () => {
    state.mcpDraft = {};
    await api("/api/auth/logout", { method: "POST" }).catch(() => {});
    setSessionToken("");
    toast("Signed out");
    await loadAll();
  };
  const btnMfaEnroll = document.getElementById("btn-mfa-enroll");
  if (btnMfaEnroll) btnMfaEnroll.onclick = async () => {
    try {
      const enroll = await api("/api/auth/mfa/enroll", { method: "POST" });
      openActionDialog(
        "Enable Two-Factor Authentication",
        "Scan this offline QR code with Google Authenticator, 1Password, or Authy",
        `<div class="stack u-gap-12">
          <div class="qr-box">${enroll.qr_svg}</div>
          <div class="tx-sub" style="text-align:center">Manual key: <code class="mfa-secret">${esc(enroll.secret)}</code></div>
          <form id="f-mfa-confirm" class="stack u-gap-10">
            <label class="field">Enter the 6-digit code to confirm
              <input name="code" inputmode="numeric" maxlength="6" placeholder="123456" required autofocus>
            </label>
            <div class="u-row-end">
              <button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button>
              <button class="ctl primary" type="submit">Activate 2FA</button>
            </div>
          </form>
        </div>`,
        () => {
          document.getElementById("ad-cancel").onclick = closeActionDialog;
          document.getElementById("f-mfa-confirm").onsubmit = async e => {
            e.preventDefault();
            try {
              const res = await api("/api/auth/mfa/confirm", {
                method: "POST",
                body: JSON.stringify({ code: e.target.code.value.trim() }),
              });
              openActionDialog(
                "Save your recovery codes",
                "Each code can be used once if you lose your authenticator app.",
                `<div class="stack u-gap-12">
                  <div class="banner warn">These codes are shown <strong>only once</strong>. Store them in a password manager.</div>
                  <div class="recovery-grid">${res.recovery_codes.map(c => `<code>${esc(c)}</code>`).join("")}</div>
                  <div style="display:flex;gap:8px;flex-wrap:wrap;justify-content:space-between;align-items:center">
                    <div style="display:flex;gap:8px">
                      <button class="ctl sm" type="button" id="rc-copy">Copy codes</button>
                      <button class="ctl sm" type="button" id="rc-dl">Download .txt</button>
                    </div>
                    <button class="ctl primary" type="button" id="rc-done">Done</button>
                  </div>
                </div>`,
                () => {
                  const cpBtn = document.getElementById("rc-copy");
                  if (cpBtn) cpBtn.onclick = async () => {
                    const ok = await copyTextSafe(res.recovery_codes.join("\n"));
                    toast(ok ? "Recovery codes copied" : "Select and copy the codes manually");
                  };
                  const dlBtn = document.getElementById("rc-dl");
                  if (dlBtn) dlBtn.onclick = () => {
                    downloadRecoveryCodesTxt(res.recovery_codes);
                    toast("Recovery codes saved as .txt");
                  };
                  document.getElementById("rc-done").onclick = async () => { closeActionDialog(); await loadAll(); };
                },
              );
            } catch (err) { toast(err.message); }
          };
        },
      );
    } catch (err) { toast(err.message); }
  };
  const btnMfaDisable = document.getElementById("btn-mfa-disable");
  if (btnMfaDisable) btnMfaDisable.onclick = () => openActionDialog(
    "Disable Two-Factor Authentication",
    "Confirm with your password and a valid authenticator or recovery code",
    `<form id="f-mfa-disable" class="stack u-gap-10">
      <label class="field">Current password<input name="password" type="password" required></label>
      <label class="field">Authenticator / recovery code<input name="code" required></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl danger" type="submit">Disable 2FA</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-mfa-disable").onsubmit = async e => {
        e.preventDefault();
        try {
          await api("/api/auth/mfa/disable", {
            method: "POST",
            body: JSON.stringify({ password: e.target.password.value, code: e.target.code.value.trim() }),
          });
          closeActionDialog(); toast("2FA disabled"); await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  const btnChangePw = document.getElementById("btn-change-pw");
  if (btnChangePw) btnChangePw.onclick = () => openActionDialog(
    "Change password",
    "Other active device sessions will be signed out automatically",
    `<form id="f-change-pw" class="stack u-gap-10">
      <label class="field">Current password<input name="cur" type="password" required></label>
      <label class="field">New password (min 8 chars)<input name="next" type="password" minlength="8" required></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Update password</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-change-pw").onsubmit = async e => {
        e.preventDefault();
        try {
          await api("/api/auth/password", {
            method: "POST",
            body: JSON.stringify({ current_password: e.target.cur.value, new_password: e.target.next.value }),
          });
          closeActionDialog(); toast("Password updated"); await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );
  document.querySelectorAll("[data-revoke-sess]").forEach(btn => {
    btn.onclick = async () => {
      await api(`/api/auth/sessions/${encodeURIComponent(btn.dataset.revokeSess)}`, { method: "DELETE" });
      toast("Session revoked"); await loadAll();
    };
  });

  const btnEncDb = document.getElementById("btn-encrypt-db");
  if (btnEncDb) btnEncDb.onclick = () => openActionDialog(
    t("enc.mig_title"),
    t("enc.mig_sub"),
    `<form id="f-enc-db" class="stack u-gap-10" data-no-i18n>
      <label class="field">${esc(t("enc.mig_mode"))}
        <select name="mode" id="enc-mode-sel">
          <option value="password">${esc(t("enc.mig_mode_pw"))}</option>
          <option value="managed">${esc(t("enc.mig_mode_mg"))}</option>
        </select>
      </label>
      <label class="field" id="enc-pw-wrap">${esc(t("enc.mig_pw"))}<input name="password" type="password" autocomplete="current-password" required></label>
      <div class="banner warn" style="font-size:12px">${esc(t("enc.rk_warn"))}</div>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("enc.mig_submit"))}</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      const ms = document.getElementById("enc-mode-sel");
      const pwW = document.getElementById("enc-pw-wrap");
      const pwInp = pwW.querySelector("input");
      ms.onchange = () => {
        const needPw = ms.value === "password";
        pwW.hidden = !needPw;
        pwInp.required = needPw;
      };
      document.getElementById("f-enc-db").onsubmit = async e => {
        e.preventDefault();
        try {
          const res = await api("/api/vault/encrypt-db", {
            method: "POST",
            body: JSON.stringify({
              new_mode: ms.value,
              password: ms.value === "password" ? e.target.password.value : null,
            }),
          });
          openActionDialog(
            t("enc.mig_done"),
            `${res.counts?.transactions ?? 0} transactions · ${res.counts?.accounts ?? 0} accounts · ${res.counts?.portfolio_positions ?? 0} holdings`,
            `<div class="stack u-gap-10" data-no-i18n>
              <div class="banner warn" style="font-size:12px">${esc(t("enc.rk_warn"))}</div>
              <div style="background:var(--surface-2);border:1px solid var(--line);border-radius:var(--radius);padding:12px">
                <code style="display:block;font-size:12.5px;line-height:1.6;word-break:break-all;user-select:all">${esc(res.recovery_key)}</code>
                <div class="tx-sub" style="margin-top:6px">${esc(t("enc.rk_fp"))}: <code>${esc(res.recovery_fingerprint)}</code></div>
              </div>
              ${res.backup_file ? `<div class="tx-sub">${esc(t("enc.mig_backup"))}: <code>${esc(res.backup_file)}</code></div>` : ""}
              <div style="display:flex;gap:8px">
                <button class="ctl sm" type="button" id="mig-rk-copy" style="flex:1">${esc(t("enc.rk_copy"))}</button>
                <button class="ctl sm" type="button" id="mig-rk-dl" style="flex:1">${esc(t("enc.rk_dl"))}</button>
              </div>
              <button class="ctl primary" type="button" id="mig-rk-done">${esc(t("enc.mig_done_btn"))}</button>
            </div>`,
            () => {
              document.getElementById("mig-rk-copy").onclick = async () => {
                const ok = await copyTextSafe(res.recovery_key);
                document.getElementById("mig-rk-copy").textContent = ok ? "Copied ✓" : "Select & copy";
              };
              document.getElementById("mig-rk-dl").onclick = () => {
                downloadRecoveryKeyTxt(res.recovery_key, state.authStatus?.username, res.recovery_fingerprint);
                document.getElementById("mig-rk-dl").textContent = "Downloaded ✓";
              };
              document.getElementById("mig-rk-done").onclick = async () => {
                closeActionDialog();
                toast(t("enc.mig_done"));
                await loadAll();
              };
            },
          );
        } catch (err) { toast(err.message); }
      };
    },
  );

  const btnRotRk = document.getElementById("btn-rotate-rk");
  if (btnRotRk) btnRotRk.onclick = async () => {
    const ok = await openConfirmDialog(
      t("enc.btn_rotate_rk"),
      "Any previously saved Recovery Key will immediately stop working. Generate a brand-new offline Recovery Key?",
      { confirmText: t("enc.btn_rotate_rk") },
    );
    if (!ok) return;
    try {
      const res = await api("/api/vault/recovery-key/rotate", { method: "POST" });
      openActionDialog(
        t("enc.rk_title"),
        t("enc.rk_sub"),
        `<div class="stack u-gap-10" data-no-i18n>
          <div class="banner warn" style="font-size:12px">${esc(t("enc.rk_warn"))}</div>
          <div style="background:var(--surface-2);border:1px solid var(--line);border-radius:var(--radius);padding:12px">
            <code style="display:block;font-size:12.5px;line-height:1.6;word-break:break-all;user-select:all">${esc(res.recovery_key)}</code>
            <div class="tx-sub" style="margin-top:6px">${esc(t("enc.rk_fp"))}: <code>${esc(res.recovery_fingerprint)}</code></div>
          </div>
          <div style="display:flex;gap:8px">
            <button class="ctl sm" type="button" id="rot-rk-copy" style="flex:1">${esc(t("enc.rk_copy"))}</button>
            <button class="ctl sm" type="button" id="rot-rk-dl" style="flex:1">${esc(t("enc.rk_dl"))}</button>
          </div>
          <button class="ctl primary" type="button" id="rot-rk-done">${esc(t("enc.mig_done_btn"))}</button>
        </div>`,
        () => {
          document.getElementById("rot-rk-copy").onclick = async () => {
            const c = await copyTextSafe(res.recovery_key);
            document.getElementById("rot-rk-copy").textContent = c ? "Copied ✓" : "Select & copy";
          };
          document.getElementById("rot-rk-dl").onclick = () => {
            downloadRecoveryKeyTxt(res.recovery_key, state.authStatus?.username, res.recovery_fingerprint);
            document.getElementById("rot-rk-dl").textContent = "Downloaded ✓";
          };
          document.getElementById("rot-rk-done").onclick = async () => { closeActionDialog(); await loadAll(); };
        },
      );
    } catch (err) { toast(err.message); }
  };

  const btnVerRk = document.getElementById("btn-verify-rk");
  if (btnVerRk) btnVerRk.onclick = () => openActionDialog(
    t("enc.btn_verify_rk"),
    t("enc.rk_label"),
    `<form id="f-ver-rk" class="stack u-gap-10" data-no-i18n>
      <label class="field">${esc(t("enc.rk_label"))}<input name="recovery_key" autocomplete="off" placeholder="finora-rk-XXXX-..." required></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">${esc(t("enc.btn_verify_rk"))}</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      document.getElementById("f-ver-rk").onsubmit = async e => {
        e.preventDefault();
        try {
          const res = await api("/api/vault/recovery-key/verify", {
            method: "POST",
            body: JSON.stringify({ recovery_key: e.target.recovery_key.value.trim() }),
          });
          toast(res.valid ? t("enc.verify_ok") : t("enc.verify_bad"));
          if (res.valid) closeActionDialog();
        } catch (err) { toast(err.message); }
      };
    },
  );

  const alSel = document.getElementById("vault-autolock-sel");
  if (alSel) alSel.onchange = async () => {
    try {
      await api("/api/vault/settings", { method: "PUT", body: JSON.stringify({ auto_lock_minutes: Number(alSel.value) }) });
      toast("Auto-lock updated");
      await loadAll();
    } catch (err) { toast(err.message); }
  };
  const lockBtn = document.getElementById("btn-lock-vault");
  if (lockBtn) lockBtn.onclick = async () => {
    await api("/api/vault/lock", { method: "POST" });
    toast("Vault key cleared from memory");
    await loadAll();
  };
  const rotBtn = document.getElementById("btn-rotate-kek");
  if (rotBtn) rotBtn.onclick = () => openActionDialog(
    "Change encryption unlock mode",
    "Re-wraps your existing SQLCipher DEK instantaneously without rewriting database rows",
    `<form id="f-rot-kek" class="stack u-gap-10">
      <label class="field">New unlock mode
        <select name="mode" id="rot-mode-sel">
          <option value="password">Password-derived (Argon2id · zero key on disk)</option>
          <option value="managed">Managed (auto-unlocked on host · Touch ID)</option>
        </select>
      </label>
      <label class="field" id="rot-pw-wrap">Password (min 8 chars)<input name="pw" type="password" minlength="8" required></label>
      <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Update mode</button></div>
    </form>`,
    () => {
      document.getElementById("ad-cancel").onclick = closeActionDialog;
      const ms = document.getElementById("rot-mode-sel");
      const pwW = document.getElementById("rot-pw-wrap");
      const pwInp = pwW.querySelector("input");
      ms.onchange = () => {
        const needPw = ms.value === "password";
        pwW.hidden = !needPw;
        pwInp.required = needPw;
      };
      document.getElementById("f-rot-kek").onsubmit = async e => {
        e.preventDefault();
        try {
          await api("/api/vault/rotate-kek", {
            method: "POST",
            body: JSON.stringify({
              new_mode: ms.value,
              new_password: ms.value === "password" ? e.target.pw.value : null,
            }),
          });
          closeActionDialog(); toast("Unlock mode updated"); await loadAll();
        } catch (err) { toast(err.message); }
      };
    },
  );

  const lanForm = document.getElementById("lan-settings-form");
  if (lanForm) lanForm.onsubmit = async e => {
    e.preventDefault();
    const f = e.target;
    try {
      const res = await api("/api/network/settings", {
        method: "PUT",
        body: JSON.stringify({
          lan_enabled: f.lan_enabled.checked,
          tls_enabled: f.tls_enabled.checked,
          port: Number(f.port.value),
        }),
      });
      state.networkStatus = res;
      toast(res.lan_running ? `LAN sync active on ${res.url}` : "LAN sync disabled (local only)");
      render();
    } catch (err) { toast(err.message); }
  };

  const wsConn = document.getElementById("ws-conn-form");
  if (wsConn) wsConn.onsubmit = async e => {
    e.preventDefault();
    const base = wsConn.elements.base.value.trim().replace(/\/+$/, "");
    const token = wsConn.elements.token.value.trim();
    if (base) localStorage.setItem("finance_os_api_base", base);
    else localStorage.removeItem("finance_os_api_base");
    if (token) localStorage.setItem("finance_os_api_token", token);
    else localStorage.removeItem("finance_os_api_token");
    toast("Connection updated");
    await loadAll();
  };
  const wsPairBtn = document.getElementById("ws-pair-qr-btn");
  if (wsPairBtn) wsPairBtn.onclick = async () => {
    try {
      const p = await api("/api/sync/pairing-qr");
      openActionDialog(
        "Pair Android phone",
        "Scan this offline QR code to fill the LAN URL and verify the host fingerprint",
        `<div class="stack u-gap-12">
          ${!p.remote_exposed ? `<div class="banner warn">LAN sync is currently <strong>OFF</strong> (local only <code>127.0.0.1</code>). Turn on <strong>Allow LAN sync port</strong> in Settings above before scanning.</div>` : `<div class="banner">Active on LAN (${p.tls_enabled ? "TLS HTTPS" : "HTTP"}) · mDNS broadcasting <code>_financeos._tcp.local.</code></div>`}
          <div class="qr-box">${p.qr_svg}</div>
          <div class="list-row" style="padding:4px 0"><span class="tx-sub">LAN URL</span><code>${esc(p.url)}</code></div>
          ${p.tls_cert_fingerprint ? `<div class="list-row" style="padding:4px 0;gap:8px;flex-wrap:wrap"><span class="tx-sub">TLS cert SHA-256</span><code style="font-size:11px;word-break:break-all">${esc(p.tls_cert_fingerprint.slice(0, 24))}…</code></div>` : ""}
          <div class="list-row" style="padding:4px 0"><span class="tx-sub">Key fingerprint</span><code>${esc(p.key_fingerprint)}</code></div>
          <div class="list-row" style="padding:4px 0"><span class="tx-sub">Auth</span><span class="tag ${p.auth_configured || p.api_token_required ? "ok" : "warn"}">${p.auth_configured ? "Login enabled" : (p.api_token_required ? "Token enabled" : "Set up login first")}</span></div>
          <div style="display:flex;justify-content:flex-end"><button class="ctl primary" type="button" id="ad-cancel">Close</button></div>
        </div>`,
        () => { document.getElementById("ad-cancel").onclick = closeActionDialog; },
      );
    } catch (err) { toast(err.message); }
  };

  const wsClear = document.getElementById("ws-conn-clear");
  if (wsClear) wsClear.onclick = async () => {
    localStorage.removeItem("finance_os_api_base");
    localStorage.removeItem("finance_os_api_token");
    toast("Switched to local host");
    await loadAll();
  };

  /* Encrypted backup (.fosbak v2 X25519 & v1 passphrase) */
  document.querySelectorAll("[data-bakmode]").forEach(b => {
    b.onclick = () => { state.backupExportMode = b.dataset.bakmode; render(); };
  });
  const genKpBtn = document.getElementById("bak-gen-kp-btn");
  if (genKpBtn) genKpBtn.onclick = async () => {
    try {
      const kp = await api("/api/backups/keypair", { method: "POST" });
      openActionDialog("Save your backup recovery key", `Key ID: ${kp.fingerprint}`, `
        <div class="stack u-gap-10">
          <div class="banner warn"><strong>Think of a padlock &amp; key:</strong> Finora only keeps the <strong>padlock (public key)</strong> so it can create locked backups. <strong>Your secret private key is NEVER saved in the database</strong> — download or copy it now.</div>
          <label class="field">Your secret key (private — KEEP SAFE, never sent to server)
            <input id="kp-sec-val" readonly value="${esc(kp.private_key)}" onclick="this.select()">
          </label>
          <label class="field">Lock (public key — saved so Finora can seal backups)
            <input readonly value="${esc(kp.public_key)}" onclick="this.select()">
          </label>
          <div class="u-row-wrap">
            <button class="ctl sm" type="button" id="kp-copy-sec">Copy secret key</button>
            <button class="ctl sm" type="button" id="kp-dl-sec">Download .key file</button>
            <button class="ctl sm primary" type="button" id="kp-save-pub" style="margin-left:auto">Save lock &amp; finish</button>
          </div>
        </div>`, () => {
        document.getElementById("kp-copy-sec").onclick = async () => {
          const ok = await copyTextSafe(kp.private_key);
          toast(ok ? "Secret key copied" : "Select and copy the key manually");
        };
        document.getElementById("kp-dl-sec").onclick = () => {
          const blob = new Blob([kp.private_key + "\n"], { type: "text/plain" });
          const url = URL.createObjectURL(blob);
          const a = document.createElement("a");
          a.href = url; a.download = `finora-backup-${kp.fingerprint}.key`; a.click();
          URL.revokeObjectURL(url);
          toast("Private key file downloaded");
        };
        document.getElementById("kp-save-pub").onclick = async () => {
          try {
            await api("/api/backups/public-key", { method: "PUT", body: JSON.stringify({ public_key: kp.public_key }) });
            closeActionDialog();
            toast("Backup public key saved");
            await loadAll();
          } catch (err) { toast(err.message); }
        };
      });
    } catch (e) { toast(e.message); }
  };
  const savePubBtn = document.getElementById("bak-save-pub-btn");
  if (savePubBtn) savePubBtn.onclick = async () => {
    try {
      const pub = document.getElementById("bak-pubkey").value.trim();
      await api("/api/backups/public-key", { method: "PUT", body: JSON.stringify({ public_key: pub }) });
      toast(pub ? "Backup public key saved" : "Backup public key cleared");
      await loadAll();
    } catch (e) { toast(e.message); }
  };
  const be = document.getElementById("bak-export-btn");
  if (be) be.onclick = async () => {
    try {
      const isPub = state.backupExportMode === "public_key";
      const payload = isPub
        ? { mode: "public_key", public_key: (document.getElementById("bak-pubkey")?.value || "").trim() }
        : { mode: "passphrase", passphrase: document.getElementById("bak-pass")?.value || "" };
      const env = await api("/api/backups/export", { method: "POST", body: JSON.stringify(payload) });
      const blob = new Blob([JSON.stringify(env, null, 2)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url; a.download = `finora-${new Date().toISOString().slice(0, 10)}-v${env.version}.fosbak`; a.click();
      URL.revokeObjectURL(url);
      toast(`Encrypted v${env.version} .fosbak downloaded`);
    } catch (e) { toast(e.message); }
  };
  const bf = document.getElementById("bak-file");
  if (bf) bf.onchange = async () => {
    const file = bf.files[0]; if (!file) return;
    bf.value = "";
    try {
      const env = JSON.parse(await file.text());
      const isV2 = env.version === 2;
      const headerHint = isV2
        ? `<div class="banner">Encrypted for recipient key fingerprint <code>${esc(env.recipient_key_fingerprint || "unknown")}</code>. Upload or paste only your <strong>private key</strong> (<code>finora-sec:...</code>) — no public key needed.</div>`
        : `<div class="banner">Legacy v1 passphrase-encrypted backup (Argon2id + AES-256-GCM).</div>`;
      const keyInput = isV2
        ? `<label class="field">Private key (<code>finora-sec:...</code>)<input name="secret" type="password" placeholder="finora-sec:..." required autocomplete="off"></label>
           <label class="field">Or load <code>.key</code> file<input id="bak-key-file" type="file" accept=".key,.txt" style="font-size:12px"></label>`
        : `<label class="field">Backup passphrase<input name="secret" type="password" required autocomplete="off"></label>`;
      openActionDialog(
        isV2 ? "Decrypt v2 backup (X25519)" : "Decrypt v1 backup (Passphrase)",
        `Created ${esc((env.created_at || "").slice(0, 19).replace("T", " "))}`,
        `<form id="f-bak-verify" class="stack u-gap-10">
          ${headerHint}
          ${env.dek_fingerprint ? `<div class="tx-sub">Source vault DEK fingerprint: <code>${esc(env.dek_fingerprint)}</code></div>` : ""}
          ${keyInput}
          <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl primary" type="submit">Verify backup</button></div>
        </form>`,
        () => {
          document.getElementById("ad-cancel").onclick = closeActionDialog;
          const kf = document.getElementById("bak-key-file");
          if (kf) kf.onchange = async () => {
            const f = kf.files[0]; if (!f) return;
            document.querySelector("#f-bak-verify [name=secret]").value = (await f.text()).trim();
          };
          document.getElementById("f-bak-verify").onsubmit = async e => {
            e.preventDefault();
            const secret = e.target.secret.value.trim();
            const creds = isV2 ? { private_key: secret } : { passphrase: secret };
            try {
              const v = await api("/api/backups/verify", { method: "POST", body: JSON.stringify({ envelope: env, ...creds }) });
              openActionDialog("Restore encrypted backup", `${v.account_count} accounts · ${v.transaction_count} transactions verified`, `
                <form id="f-restore" class="stack u-gap-10">
                  <div class="banner warn">SHA-256 verified: <code>${esc(v.sha256.slice(0, 16))}…</code>. This replaces the live SQLite database.</div>
                  <label class="field">Type RESTORE to confirm<input name="confirm" required autocomplete="off"></label>
                  <div class="u-row-end"><button class="ctl ghost" type="button" id="ad-cancel">${esc(t("common.cancel"))}</button><button class="ctl danger" type="submit">Restore now</button></div>
                </form>`, () => {
                document.getElementById("ad-cancel").onclick = closeActionDialog;
                document.getElementById("f-restore").onsubmit = async ev => {
                  ev.preventDefault();
                  try {
                    await api("/api/backups/restore", { method: "POST", body: JSON.stringify({ envelope: env, ...creds, confirm: ev.target.confirm.value }) });
                    closeActionDialog(); toast("Backup restored"); await loadAll();
                  } catch (err) { toast(err.message); }
                };
              });
            } catch (err) { toast(err.message); }
          };
        },
      );
    } catch (err) { toast(err.message || "Invalid .fosbak file"); }
  };
}

/* Global bindings */
document.getElementById("scrim").onclick = closeDrawers;
document.getElementById("tx-drawer-close").onclick = closeDrawers;
document.getElementById("tx-drawer-cancel").onclick = closeDrawers;
document.getElementById("ad-close").onclick = closeActionDialog;
document.getElementById("action-dialog").addEventListener("close", () => {
  if (lastFocusedBeforeDialog && document.contains(lastFocusedBeforeDialog)) {
    lastFocusedBeforeDialog.focus();
  }
  lastFocusedBeforeDialog = null;
});
document.getElementById("features-close").onclick = () => document.getElementById("features-dialog").close();

document.getElementById("tx-drawer-form").onsubmit = async e => {
  e.preventDefault();
  if (!state.activeTxId) return;
  try {
    const tripVal = document.getElementById("tx-trip").value;
    const refundSel = document.getElementById("tx-refund-select");
    const payload = {
      note: document.getElementById("tx-note").value,
      category_id: document.getElementById("tx-cat").value,
      event_id: tripVal ? Number(tripVal) : null,
      is_recurring: document.getElementById("tx-rec").checked,
    };
    if (refundSel) {
      payload.refund_of_transaction_id = refundSel.value ? Number(refundSel.value) : null;
    }
    const upd = await api(`/api/transactions/${state.activeTxId}`, {
      method: "PUT",
      body: JSON.stringify(payload),
    });
    if (state.splitMode) {
      await api(`/api/transactions/${state.activeTxId}/splits`, {
        method: "PUT",
        body: JSON.stringify({ splits: state.splitDraft }),
      });
    } else {
      await api(`/api/transactions/${state.activeTxId}/splits`, {
        method: "PUT",
        body: JSON.stringify({ splits: [] }),
      });
    }
    closeDrawers();
    toast(upd.outside_trip_dates ? "Saved (note: date is outside trip window)" : "Transaction saved");
    await loadAll();
  } catch (err) { toast(err.message); }
};

document.getElementById("tx-delete-btn").onclick = async () => {
  if (!state.activeTxId) return;
  await api(`/api/transactions/${state.activeTxId}`, { method: "DELETE" });
  closeDrawers(); toast("Transaction deleted"); await loadAll();
};

document.addEventListener("click", e => {
  if (state.monthPickerOpen && !e.target.closest?.("#month-stepper-wrap")) {
    state.monthPickerOpen = false;
    render();
  }
});

document.addEventListener("keydown", e => {
  if (e.key === "Escape") {
    if (state.monthPickerOpen) { state.monthPickerOpen = false; render(); return; }
    closeDrawers();
    return;
  }
  if (!(e.metaKey || (IS_MAC_APP && e.ctrlKey))) return;
  const tag = (e.target?.tagName || "").toLowerCase();
  if (tag === "input" || tag === "textarea" || tag === "select") return;
  const navMap = { "1": "dashboard", "2": "transactions", "3": "budget", "4": "wealth", "5": "settings" };
  if (navMap[e.key] && state.dashboard) {
    e.preventDefault();
    state.page = navMap[e.key];
    render();
  } else if (e.key.toLowerCase() === "n" && state.dashboard) {
    e.preventDefault();
    openAddTxModal();
  } else if (e.key.toLowerCase() === "l" && state.authStatus?.auth_configured && state.authStatus?.authenticated) {
    e.preventDefault();
    triggerScreenLock("Locked");
  } else if (e.key.toLowerCase() === "r" && IS_MAC_APP && state.dashboard) {
    e.preventDefault();
    const sa = document.getElementById("btn-sync-all");
    if (sa) sa.click();
    else loadAll();
  } else if (e.key === "," && IS_MAC_APP && state.dashboard) {
    e.preventDefault();
    state.page = "settings";
    render();
  } else if (e.key === "\\" && state.dashboard) {
    e.preventDefault();
    const next = localStorage.getItem("finora_sidebar_collapsed") !== "1";
    localStorage.setItem("finora_sidebar_collapsed", next ? "1" : "0");
    render();
  }
});

// Listen for native macOS menu bar commands emitted by Tauri
if (window.__TAURI__?.event?.listen) {
  window.__TAURI__.event.listen("menu-action", event => {
    const action = event?.payload;
    if (!state.dashboard && action !== "lock") return;
    if (action === "settings") {
      state.page = "settings";
      render();
    } else if (action === "new-tx") {
      openAddTxModal();
    } else if (action === "sync-all") {
      const sa = document.getElementById("btn-sync-all");
      if (sa) sa.click();
      else loadAll();
    } else if (action === "lock" && state.authStatus?.auth_configured && state.authStatus?.authenticated) {
      triggerScreenLock("Locked");
    }
  }).catch(() => {});
}

let lockClockTimer = null;
let lastActivityMs = Date.now();
let isScreenLockedUi = false;

function formatLockClock() {
  const now = new Date();
  const loc = getDateLocale();
  const time = now.toLocaleTimeString(loc, { hour: "2-digit", minute: "2-digit", hour12: false });
  const date = now.toLocaleDateString(loc, { weekday: "long", day: "numeric", month: "long" });
  return { time, date };
}

function showLockScreen(reason = "Locked") {
  const root = document.getElementById("lock-screen");
  const shell = document.getElementById("app-shell");
  const authRoot = document.getElementById("auth-root");
  if (!root) return;
  document.getElementById("onb-lightbox")?.remove();
  isScreenLockedUi = true;
  if (shell) shell.classList.add("is-locked");
  if (authRoot && !authRoot.hidden) authRoot.classList.add("is-locked");
  const user = state.authStatus?.username || "Finora";
  const { time, date } = formatLockClock();

  root.classList.remove("is-unlocking");
  root.hidden = false;
  root.innerHTML = `
    <div class="lock-orb a" aria-hidden="true"></div>
    <div class="lock-orb b" aria-hidden="true"></div>
    <svg class="lock-lines" viewBox="0 0 1200 800" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient id="lockRibbonGrad" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stop-color="#7cb3ff" stop-opacity="0"/>
          <stop offset="48%" stop-color="#93c5fd" stop-opacity="0.95"/>
          <stop offset="76%" stop-color="#e2c59c" stop-opacity="0.9"/>
          <stop offset="100%" stop-color="#ffffff" stop-opacity="0"/>
        </linearGradient>
      </defs>
      <path class="lock-ribbon" d="M-80 610 C 260 510, 440 280, 740 310 S 1060 140, 1280 90"/>
      <path class="lock-ribbon slow" d="M-60 720 C 240 620, 480 560, 780 430 S 1040 260, 1280 220"/>
      <path class="lock-ribbon fast" d="M-80 240 C 210 180, 420 420, 760 220 S 1050 90, 1280 150"/>
    </svg>
    <div class="lock-stage">
      <div class="lock-clock-wrap">
        <div class="lock-time num" id="lock-time-el">${esc(time)}</div>
        <div class="lock-date" id="lock-date-el">${esc(date)}</div>
      </div>
      <div class="lock-emblem-wrap" aria-hidden="true">
        <div class="lock-orbit"></div>
        <div class="lock-emblem">
          <svg viewBox="0 0 64 64" fill="none">
            <rect width="64" height="64" rx="16" fill="#f2ece1"/>
            <path d="M24.2 21.8 L39.8 21.8 L45.6 31.2 L18.4 31.2 Z" stroke="#98774f" stroke-width="3.8" stroke-linejoin="round" stroke-linecap="round"/>
            <path d="M19.8 38.2 L44.2 38.2" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/>
            <path d="M23.5 44.8 L40.5 44.8" stroke="#98774f" stroke-width="3.8" stroke-linecap="round"/>
          </svg>
        </div>
      </div>
      <form class="lock-card" id="lock-unlock-form" autocomplete="off"></form>
    </div>
  `;

  if (lockClockTimer) clearInterval(lockClockTimer);
  lockClockTimer = setInterval(() => {
    const t = document.getElementById("lock-time-el");
    const d = document.getElementById("lock-date-el");
    if (!t || !d) return;
    const c = formatLockClock();
    t.textContent = c.time;
    d.textContent = c.date;
  }, 1000);

  const form = document.getElementById("lock-unlock-form");
  const canTouchId = () => Boolean(state.touchidAvailable && state.biometricStatus?.enabled);
  let lockMode = canTouchId() ? "touchid" : "password";
  let userTypedPw = false;

  const fpIcon = `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><path d="M12 11a3 3 0 0 1 3 3c0 2.5-.6 4.8-1.5 6.8"/><path d="M9 14c0 1.8-.3 3.6-1 5.2"/><path d="M6.5 11.5A5.5 5.5 0 0 1 17.5 11c0 3.2-.8 6.2-2.2 8.8"/><path d="M4.2 13.5A8 8 0 0 1 19.8 11c0 1.4-.1 2.8-.4 4"/><path d="M12 14v.5"/></svg>`;

  const renderLockForm = (errMsg = "") => {
    const tidReady = canTouchId();
    if (!tidReady) lockMode = "password";

    if (lockMode === "touchid") {
      form.innerHTML = `
        <button class="lock-unlock-btn lock-touchid-primary" type="button" id="lock-touchid-btn">
          ${fpIcon}
          <span>${esc(t("lock.unlock_touchid"))}</span>
        </button>
        <div class="lock-err" id="lock-err-el" role="alert">${esc(errMsg)}</div>
        <div class="lock-footer">
          <button class="lock-link" type="button" id="lock-switch-pw">${esc(t("lock.use_password"))}</button>
          <span class="lock-sep" aria-hidden="true">·</span>
          <button class="lock-link" type="button" id="lock-signout-btn">${esc(t("lock.sign_out"))}</button>
        </div>
      `;
      const tidBtn = document.getElementById("lock-touchid-btn");
      setTimeout(() => tidBtn?.focus(), 100);
      tidBtn.onclick = async () => {
        const errEl = document.getElementById("lock-err-el");
        errEl.textContent = "";
        try {
          const invoke = window.__TAURI__?.core?.invoke;
          if (!invoke) return;
          tidBtn.disabled = true;
          const unlockToken = await invoke("touchid_unlock", { account: user });
          const res = await fetch(`${getApiBase()}/api/auth/unlock-biometric`, {
            method: "POST",
            headers: { "Content-Type": "application/json", ...authHeaders() },
            credentials: "include",
            body: JSON.stringify({ unlock_token: unlockToken }),
          });
          const data = await res.json().catch(() => ({}));
          if (!res.ok) {
            errEl.textContent = data.error || "Touch ID failed";
            return;
          }
          state.authStatus.screen_locked = false;
          state.authStatus.vault_locked = false;
          lastActivityMs = Date.now();
          const stayInAuth = !document.getElementById("auth-root")?.hidden;
          hideLockScreen();
          if (!stayInAuth) await loadAll();
        } catch (err) {
          const msg = String(err || "");
          if (!msg.toLowerCase().includes("cancel")) errEl.textContent = msg;
        } finally {
          tidBtn.disabled = false;
        }
      };
      document.getElementById("lock-switch-pw").onclick = () => {
        lockMode = "password";
        renderLockForm("");
      };
    } else {
      form.innerHTML = `
        <input class="lock-input" id="lock-pw-input" name="password" type="password" placeholder="${esc(t("lock.password_ph"))}" required autofocus>
        <div class="lock-err" id="lock-err-el" role="alert">${esc(errMsg)}</div>
        <button class="lock-unlock-btn" type="submit">${esc(t("lock.unlock"))}</button>
        <div class="lock-footer">
          ${tidReady ? `<button class="lock-link" type="button" id="lock-switch-tid">${esc(t("lock.use_touchid"))}</button><span class="lock-sep" aria-hidden="true">·</span>` : ""}
          <button class="lock-link" type="button" id="lock-signout-btn">${esc(t("lock.sign_out"))}</button>
        </div>
      `;
      const pwEl = document.getElementById("lock-pw-input");
      pwEl.addEventListener("input", () => { userTypedPw = true; }, { once: true });
      setTimeout(() => pwEl?.focus(), 100);
      const swTid = document.getElementById("lock-switch-tid");
      if (swTid) swTid.onclick = () => {
        lockMode = "touchid";
        renderLockForm("");
      };
    }

    document.getElementById("lock-signout-btn").onclick = async () => {
      try { await fetch(`${getApiBase()}/api/auth/logout`, { method: "POST", headers: authHeaders(), credentials: "include" }); } catch {}
      localStorage.removeItem("finance_os_session_token");
      hideLockScreen(true);
      renderAuthExperience("login", "");
    };
  };

  form.onsubmit = async e => {
    e.preventDefault();
    if (lockMode === "touchid") {
      document.getElementById("lock-touchid-btn")?.click();
      return;
    }
    const errEl = document.getElementById("lock-err-el");
    const pwEl = document.getElementById("lock-pw-input");
    errEl.textContent = "";
    const password = form.elements.password.value;
    try {
      const res = await fetch(`${getApiBase()}/api/auth/unlock`, {
        method: "POST",
        headers: { "Content-Type": "application/json", ...authHeaders() },
        credentials: "include",
        body: JSON.stringify({ password }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        errEl.textContent = data.error || "Incorrect password";
        form.classList.remove("shake");
        void form.offsetWidth;
        form.classList.add("shake");
        pwEl?.select();
        return;
      }
      state.authStatus.screen_locked = false;
      state.authStatus.vault_locked = false;
      lastActivityMs = Date.now();
      const stayInAuth = !document.getElementById("auth-root")?.hidden;
      hideLockScreen();
      if (!stayInAuth) await loadAll();
    } catch {
      errEl.textContent = "Unable to reach backend";
    }
  };

  renderLockForm("");

  if (!state.touchidProbed) {
    Promise.all([
      probeTouchIdStatus(),
      fetch(`${getApiBase()}/api/auth/biometric/status`, { headers: authHeaders(), credentials: "include" })
        .then(r => r.ok ? r.json() : null)
        .catch(() => null),
    ]).then(([avail, bio]) => {
      if (bio) state.biometricStatus = bio;
      if (!isScreenLockedUi || !avail || !state.biometricStatus?.enabled) return;
      if (!userTypedPw) {
        lockMode = "touchid";
        renderLockForm("");
      }
    }).catch(() => {});
  }
}

function hideLockScreen(instant = false) {
  const root = document.getElementById("lock-screen");
  const shell = document.getElementById("app-shell");
  const authRoot = document.getElementById("auth-root");
  if (lockClockTimer) { clearInterval(lockClockTimer); lockClockTimer = null; }
  isScreenLockedUi = false;
  if (shell) shell.classList.remove("is-locked");
  if (authRoot) authRoot.classList.remove("is-locked");
  if (!root) return;
  if (instant) {
    root.hidden = true;
    root.innerHTML = "";
    return;
  }
  root.classList.add("is-unlocking");
  setTimeout(() => {
    root.hidden = true;
    root.classList.remove("is-unlocking");
    root.innerHTML = "";
  }, 420);
}

function isInAuthOrOnboarding() {
  const ar = document.getElementById("auth-root");
  return Boolean(ar && !ar.hidden);
}

async function triggerScreenLock(reason = "Locked") {
  if (isScreenLockedUi || isInAuthOrOnboarding() || !state.authStatus?.auth_configured || !state.authStatus?.authenticated) return;
  try {
    await fetch(`${getApiBase()}/api/auth/lock`, {
      method: "POST",
      headers: authHeaders(),
      credentials: "include",
    });
  } catch { /* show lock overlay even if network blips */ }
  state.authStatus.screen_locked = true;
  showLockScreen(reason);
}

// Idle auto-lock watcher
["pointerdown", "keydown", "mousemove", "scroll", "touchstart"].forEach(ev => {
  window.addEventListener(ev, () => { lastActivityMs = Date.now(); }, { passive: true });
});
setInterval(() => {
  if (isScreenLockedUi || isInAuthOrOnboarding()) return;
  if (!state.authStatus?.auth_configured || !state.authStatus?.authenticated) return;
  const mins = Number(state.vaultStatus?.auto_lock_minutes ?? state.authStatus?.auto_lock_minutes ?? 0);
  if (mins > 0 && Date.now() - lastActivityMs >= mins * 60_000) {
    triggerScreenLock(`Locked after ${mins} min idle`);
  }
}, 5000);

startAutoTranslate();
if (IS_MOBILE_TAURI) {
  bootMobileStandalone().catch(err => {
    console.error("[finora-mobile] boot failed:", err);
    document.body.innerHTML = `<div style="padding:28px;font-family:system-ui"><h2>Finora</h2><p>${String(err)}</p></div>`;
  });
} else {
  loadAll();
}
