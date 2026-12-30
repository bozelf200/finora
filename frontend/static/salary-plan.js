// FIN-008: salary split and emergency fund. Shows advice only; no money is moved.
import { t } from "./i18n.js?v=2.26.63";

const BUCKETS = ["need", "want", "saving"];

/** The three amounts with their destination; also used on the overview page. */
export function allocationRowsHtml(data, { fmt, esc }) {
  return (data.allocation || []).map(a => {
    const where = !a.account_name ? t("salary.no_account")
      : a.stays ? t("salary.stays", { account: a.account_name })
        : t("salary.move_to", { account: a.account_name });
    return `<div class="list-row">
      <div><strong>${esc(t(`salary.${a.bucket}`))} <span class="tx-sub">${a.percent}%</span></strong><div class="tx-sub">${esc(where)}</div>${a.cash > 0 ? `<div class="tx-sub">${esc(t("salary.cash_part", { total: fmt(a.total), cash: fmt(a.cash) }))}</div>` : ""}</div>
      <strong class="disp-num" style="font-size:19px">${fmt(a.amount)}</strong>
    </div>`;
  }).join("");
}

const online = share => Math.round((100 - share) * 10) / 10;

function cashSummaryHtml(c, { fmt, esc }) {
  if (!c) return "";
  const row = (label, value) => `<div class="list-row"><span>${esc(label)}</span><strong class="num">${fmt(value)}</strong></div>`;
  return `${row(t("salary.cash_received", { from: c.from, to: c.to }), c.received)}
    ${c.withdraw > 0 ? row(t("salary.cash_withdraw"), c.withdraw) : ""}${c.deposit > 0 ? row(t("salary.cash_deposit"), c.deposit) : ""}
    <div class="tx-sub" style="margin-top:8px">${esc(t("salary.cash_mix", { cash: c.share_pct, online: online(c.share_pct) }))} <button class="text-link" type="button" data-nav="cash">${esc(t("salary.open_cash"))} →</button></div>`;
}

function emergencyHtml(e, { fmt, esc }) {
  if (!(e.target > 0)) return `<p class="tx-sub">${esc(t("salary.fund_unset"))}</p>`;
  const cell = (label, value) => `<div><div class="tx-sub">${esc(label)}</div><strong class="disp-num" style="font-size:19px">${value}</strong></div>`;
  return `<div style="display:flex;gap:28px;flex-wrap:wrap;margin-bottom:10px">
      ${cell(t("salary.fund_target"), fmt(e.target))}
      ${cell(t("salary.fund_saved"), e.saved === null ? "–" : fmt(e.saved))}
      ${cell(t("salary.fund_gap"), e.gap === null ? "–" : fmt(e.gap))}
    </div>
    <div class="cat-bar" style="height:8px;margin-bottom:8px"><i style="width:${e.progress_pct}%;background:var(--good)"></i></div>
    <p class="tx-sub">${esc(e.saved === null ? t("salary.fund_no_balance")
      : e.gap === 0 ? t("salary.fund_done")
        : e.monthly_cost ? t("salary.fund_months", { n: (e.saved / e.monthly_cost).toFixed(1) }) : "")}</p>`;
}

export function salaryPlanHtml(data, deps) {
  const { fmt, esc, accounts } = deps;
  const { plan, salary, emergency } = data;
  const select = (name, current) => `<select name="${name}"><option value="">${esc(t("salary.choose_account"))}</option>${accounts
    .filter(a => a.is_active || a.id === current)
    .map(a => `<option value="${esc(a.id)}" ${a.id === current ? "selected" : ""}>${esc(a.name)}</option>`).join("")}</select>`;
  const payers = [...new Set([...(data.payers || []), plan.salary_payer].filter(Boolean))];
  const suggest = n => emergency.monthly_cost
    ? `<button class="ctl sm" type="button" data-fund-suggest="${Math.round(emergency.monthly_cost * n)}">${esc(t("salary.fund_suggest", { n }))} ${fmt(Math.round(emergency.monthly_cost * n))}</button>` : "";
  return `<div class="stack" data-no-i18n style="max-width:780px">
    <div class="card">
      <h3>${esc(t("salary.title"))}${salary ? ` <span class="tag ${salary.arrived ? "ok" : "warn"}">${esc(t(salary.arrived ? "salary.arrived" : "salary.waiting"))}</span>` : ""}</h3>
      ${salary ? `<div style="margin-bottom:10px"><strong class="disp-num" style="font-size:26px">${fmt(salary.amount)}</strong>
          <div class="tx-sub">${esc(salary.merchant_name)} · ${esc(salary.booked_at.slice(0, 10))} · ${esc(salary.account_name)}</div>
          ${salary.arrived ? "" : `<div class="tx-sub">${esc(t("salary.showing_last"))}</div>`}
          ${salary.fx_missing ? `<div class="tx-sub" style="color:var(--warn)">${esc(t("salary.fx_missing"))}</div>` : ""}</div>
        ${allocationRowsHtml(data, deps)}
        ${cashSummaryHtml(data.cash, deps)}
        <p class="tx-sub" style="margin-top:10px">${esc(t("salary.advice"))}</p>`
    : `<p class="tx-sub">${esc(t("salary.none"))}</p>`}
    </div>
    <div class="card"><h3>${esc(t("salary.fund"))}</h3>${emergencyHtml(emergency, deps)}</div>
    <form class="card stack u-gap-10" id="f-salary-plan">
      <h3>${esc(t("salary.settings"))}</h3>
      ${BUCKETS.map(b => `<div class="grid-2">
        <label class="field"><span>${esc(t(`salary.${b}`))} · ${esc(t("salary.share"))} <span class="tx-sub" data-share-pct="${b}"></span></span><input name="${b}" type="number" min="0" max="1000" step="any" required value="${plan[b]}"></label>
        <label class="field">${esc(t("salary.to_account"))}${select(`${b}_account_id`, plan[`${b}_account_id`])}</label>
      </div>`).join("")}
      <label class="switch"><input type="checkbox" name="has_cash" ${plan.has_cash ? "checked" : ""}> <span>${esc(t("salary.has_cash"))}<br><small class="tx-sub">${esc(t("salary.has_cash_hint"))}</small></span></label>
      <label class="field" id="cash-options" ${plan.has_cash ? "" : "hidden"}><span>${esc(t("salary.cash_share"))} <span class="tx-sub" id="cash-online"></span></span><input name="cash_share_pct" type="number" min="0" max="100" step="any" placeholder="${esc(t("salary.cash_auto"))}" value="${plan.cash_share_pct ?? ""}"></label>
      <label class="field">${esc(t("salary.payer"))}<select name="salary_payer"><option value="">${esc(t("salary.payer_auto"))}</option>${payers.map(p => `<option value="${esc(p)}" ${p === plan.salary_payer ? "selected" : ""}>${esc(p)}</option>`).join("")}</select></label>
      <div class="grid-2">
        <label class="field"><span>${esc(t("salary.fund"))} · ${esc(t("salary.fund_target"))}</span><input name="emergency_target" type="number" min="0" step="0.01" value="${plan.emergency_target}"></label>
        <label class="field"><span>${esc(t("salary.fund"))} · ${esc(t("salary.fund_account"))}</span>${select("emergency_account_id", plan.emergency_account_id)}</label>
      </div>
      <div class="tx-sub">${esc(emergency.monthly_cost ? t("salary.cost", { n: emergency.months_used }) : t("salary.cost_unknown"))} ${emergency.monthly_cost ? `<strong>${fmt(emergency.monthly_cost)}</strong>` : ""}</div>
      <div class="u-row-wrap">${suggest(3)}${suggest(6)}</div>
      <div class="u-row-end"><button class="ctl primary" type="submit">${esc(t("salary.save"))}</button></div>
    </form>
  </div>`;
}

export function bindSalaryPlan(onSave) {
  const form = document.getElementById("f-salary-plan");
  if (!form) return;
  const showShares = () => {
    const total = BUCKETS.reduce((sum, b) => sum + Number(form[b].value || 0), 0);
    BUCKETS.forEach(b => {
      form.querySelector(`[data-share-pct="${b}"]`).textContent = total > 0 ? `${Math.round(Number(form[b].value || 0) / total * 1000) / 10}%` : "";
    });
  };
  BUCKETS.forEach(b => { form[b].oninput = showShares; });
  showShares();
  form.querySelectorAll("[data-fund-suggest]").forEach(btn => {
    btn.onclick = () => { form.emergency_target.value = btn.dataset.fundSuggest; };
  });
  const showOnline = () => {
    const v = form.cash_share_pct.value;
    document.getElementById("cash-online").textContent = v === "" ? "" : t("salary.cash_online", { n: online(Number(v)) });
  };
  form.cash_share_pct.oninput = showOnline;
  showOnline();
  form.has_cash.onchange = () => { document.getElementById("cash-options").hidden = !form.has_cash.checked; };
  form.onsubmit = e => {
    e.preventDefault();
    const body = { salary_payer: form.salary_payer.value, emergency_target: Number(form.emergency_target.value || 0), emergency_account_id: form.emergency_account_id.value || null,
      has_cash: form.has_cash.checked, cash_share_pct: form.cash_share_pct.value === "" ? null : Number(form.cash_share_pct.value) };
    BUCKETS.forEach(b => {
      body[b] = Number(form[b].value);
      body[`${b}_account_id`] = form[`${b}_account_id`].value || null;
    });
    onSave(body);
  };
}
