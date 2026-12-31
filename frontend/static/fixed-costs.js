// FIN-018: fixed monthly and yearly costs, shown for information beside the salary split.
import { getDateLocale, t } from "./i18n.js?v=2.26.66";

const monthName = m => new Date(2026, m - 1, 1).toLocaleDateString(getDateLocale(), { month: "long" });
const when = c => c.period === "year"
  ? `${t("fixed.year")}${c.due_month ? ` · ${monthName(c.due_month)}` : ""}`
  : t("fixed.month");

/** `need` is the monthly amount for needs, or null when no salary is known. */
export function fixedCostsHtml(data, need, { fmt, esc }) {
  const left = need === null ? null : need - data.monthly_total;
  return `<div class="card" data-no-i18n>
    <h3>${esc(t("fixed.title"))}</h3>
    ${data.items.map(c => `<div class="list-row">
      <div><strong>${esc(c.name)}</strong><div class="tx-sub">${esc(when(c))}${c.period === "year" ? ` · ${esc(t("fixed.per_month", { amount: fmt(c.monthly) }))}` : ""}</div>
        <button class="text-link" type="button" data-fixed-edit="${c.id}">${esc(t("fixed.edit"))}</button> <button class="text-link" type="button" data-fixed-del="${c.id}">${esc(t("fixed.remove"))}</button></div>
      <strong class="num">${fmt(c.amount)}</strong>
    </div>`).join("") || `<p class="tx-sub">${esc(t("fixed.none"))}</p>`}
    ${data.items.length ? `<div class="list-row"><span>${esc(t("fixed.total"))}</span><strong class="disp-num" style="font-size:19px">${fmt(data.monthly_total)}</strong></div>
      ${left === null ? "" : `<p class="tx-sub"${left < 0 ? ' style="color:var(--warn)"' : ""}>${esc(t(left < 0 ? "fixed.short" : "fixed.left", { need: fmt(need), amount: fmt(Math.abs(left)) }))}</p>`}` : ""}
    ${data.suggestions.length ? `<div style="margin-top:14px"><strong>${esc(t("fixed.found"))}</strong>
      ${data.suggestions.map((c, i) => `<div class="list-row"><div><strong>${esc(c.name)}</strong> <span class="num">${fmt(c.amount)}</span><div class="tx-sub">${esc(when(c))}</div></div>
        <div style="display:flex;gap:6px"><button class="ctl sm primary" type="button" data-fixed-accept="${i}">${esc(t("fixed.accept"))}</button><button class="ctl sm ghost" type="button" data-fixed-ignore="${i}">${esc(t("fixed.ignore"))}</button></div></div>`).join("")}</div>` : ""}
    <details id="fixed-add" style="margin-top:14px"><summary>${esc(t("fixed.add"))}</summary>
      <form id="f-fixed" class="stack u-gap-10" style="margin-top:10px">
        <label class="field">${esc(t("fixed.name"))}<input name="cost_name" required maxlength="120"></label>
        <label class="field">${esc(t("cash.amount"))}<input name="amount" type="number" min="0.01" step="0.01" required></label>
        <label class="field">${esc(t("fixed.period"))}<select name="period"><option value="month">${esc(t("fixed.month"))}</option><option value="year">${esc(t("fixed.year"))}</option></select></label>
        <label class="field" id="fixed-due" hidden>${esc(t("fixed.due"))}<select name="due_month"><option value="">–</option>${Array.from({ length: 12 }, (_, i) => `<option value="${i + 1}">${esc(monthName(i + 1))}</option>`).join("")}</select></label>
        <div class="u-row-end"><button class="ctl primary" type="submit">${esc(t("salary.save"))}</button></div>
      </form></details>
  </div>`;
}

export function bindFixedCosts(data, { onSave, onRemove }) {
  const form = document.getElementById("f-fixed");
  if (!form || !data) return;
  let editing = null;
  const showDue = () => { document.getElementById("fixed-due").hidden = form.period.value !== "year"; };
  form.period.onchange = showDue;
  form.onsubmit = e => {
    e.preventDefault();
    onSave(editing, { name: form.cost_name.value, amount: Number(form.amount.value), period: form.period.value, due_month: Number(form.due_month.value) || null });
  };
  const on = (attr, fn) => document.querySelectorAll(`[data-fixed-${attr}]`).forEach(b => { b.onclick = () => fn(Number(b.getAttribute(`data-fixed-${attr}`))); });
  on("accept", i => onSave(null, data.suggestions[i]));
  on("ignore", i => onSave(null, { ...data.suggestions[i], ignored: true }));
  on("del", onRemove);
  on("edit", id => {
    const c = data.items.find(x => x.id === id);
    editing = id;
    form.cost_name.value = c.name;
    form.amount.value = c.amount;
    form.period.value = c.period;
    form.due_month.value = c.due_month || "";
    showDue();
    document.getElementById("fixed-add").open = true;
    form.cost_name.focus();
  });
}
