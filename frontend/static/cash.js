// FIN-017: cash wallet page. Only reachable when "I have cash income" is switched on.
import { t, tr } from "./i18n.js?v=2.26.61";

const KINDS = ["income", "expense", "withdraw", "deposit"];

const countForm = (first, { esc }) => `<form id="f-cash-count" style="display:flex;gap:10px;align-items:flex-end;flex-wrap:wrap">
    <label class="field" style="flex:1;min-width:180px"><span>${esc(t(first ? "cash.first_count" : "cash.count"))}</span><input name="amount" type="number" min="0" step="0.01" required></label>
    <button class="ctl ${first ? "primary" : ""}" type="submit">${esc(t("salary.save"))}</button>
  </form>
  <p class="tx-sub" style="margin-top:8px">${esc(t(first ? "cash.first_hint" : "cash.count_hint"))}</p>`;

export function cashHtml(data, deps) {
  const { fmt, esc, categories, today } = deps;
  if (!data.opened) return `<div class="stack" data-no-i18n style="max-width:780px"><div class="card"><h3>${esc(t("cash.title"))}</h3>${countForm(true, deps)}</div></div>`;
  const cell = (label, value) => `<div><div class="tx-sub">${esc(label)}</div><strong class="disp-num" style="font-size:17px">${fmt(value)}</strong></div>`;
  return `<div class="stack" data-no-i18n style="max-width:780px">
    <div class="card">
      <h3>${esc(t("cash.title"))}</h3>
      <strong class="disp-num" style="font-size:26px">${fmt(data.balance)}</strong>
      <div style="display:flex;gap:28px;flex-wrap:wrap;margin-top:12px">
        ${cell(t("cash.month_income"), data.month.income)}${cell(t("cash.month_spent"), data.month.spent)}
        ${cell(t("cash.kind.withdraw"), data.month.withdrawn)}${cell(t("cash.kind.deposit"), data.month.deposited)}
      </div>
    </div>
    <form class="card stack u-gap-10" id="f-cash-entry">
      <h3>${esc(t("cash.add"))}</h3>
      <div class="grid-2">
        <label class="field">${esc(t("cash.kind"))}<select name="kind">${KINDS.map(k => `<option value="${k}">${esc(t(`cash.kind.${k}`))}</option>`).join("")}</select></label>
        <label class="field">${esc(t("cash.amount"))}<input name="amount" type="number" min="0.01" step="0.01" required></label>
        <label class="field">${esc(t("cash.date"))}<input name="booked_at" type="date" required max="${esc(today)}" value="${esc(today)}"></label>
        <label class="field">${esc(t("cash.label"))}<input name="label" maxlength="120"></label>
      </div>
      <label class="field" id="cash-category" hidden>${esc(t("cash.category"))}<select name="category_id">${categories.map(c => `<option value="${esc(c.id)}" ${c.id === "other" ? "selected" : ""}>${esc(tr(c.name))}</option>`).join("")}</select></label>
      <p class="tx-sub">${esc(t("cash.transfer_hint"))}</p>
      <div class="u-row-end"><button class="ctl primary" type="submit">${esc(t("salary.save"))}</button></div>
    </form>
    <div class="card"><h3>${esc(t("cash.count_title"))}</h3>${countForm(false, deps)}</div>
    <div class="card"><h3>${esc(t("cash.entries"))}</h3>
      ${data.entries.map(e => {
        const out = e.kind === "expense" || e.kind === "deposit";
        return `<div class="list-row" style="flex-wrap:wrap">
          <div><strong>${esc(e.kind === "opening" ? t("cash.kind.opening") : e.label)}</strong><div class="tx-sub">${esc(e.booked_at.slice(0, 10))} · ${esc(t(`cash.kind.${e.kind}`))}</div></div>
          <div style="display:flex;gap:12px;align-items:center"><strong class="num">${out ? "−" : "+"}${fmt(e.amount)}</strong>${e.kind === "opening" ? "" : `<button class="ctl sm ghost" type="button" data-cash-del="${e.id}">${esc(t("cash.remove"))}</button>`}</div>
          ${e.matches.map(m => `<div class="tx-sub" style="flex-basis:100%">${esc(t("cash.match", { name: m.merchant_name, date: m.booked_at.slice(0, 10) }))} <button class="ctl sm" type="button" data-cash-match="${e.id}" data-tx="${m.id}">${esc(t("cash.match_yes"))}</button></div>`).join("")}
        </div>`;
      }).join("")}
    </div>
  </div>`;
}

export function bindCash({ onEntry, onMatch, onRemove, today }) {
  const count = document.getElementById("f-cash-count");
  if (count) count.onsubmit = e => {
    e.preventDefault();
    onEntry({ kind: "count", amount: Number(count.amount.value), booked_at: today, label: t(document.getElementById("f-cash-entry") ? "cash.unrecorded" : "cash.kind.opening") });
  };
  const form = document.getElementById("f-cash-entry");
  if (form) {
    form.kind.onchange = () => { document.getElementById("cash-category").hidden = form.kind.value !== "expense"; };
    form.onsubmit = e => {
      e.preventDefault();
      const kind = form.kind.value;
      onEntry({ kind, amount: Number(form.amount.value), booked_at: form.booked_at.value, label: form.label.value.trim() || t(`cash.kind.${kind}`), category_id: form.category_id.value });
    };
  }
  document.querySelectorAll("[data-cash-match]").forEach(b => { b.onclick = () => onMatch(b.dataset.cashMatch, Number(b.dataset.tx)); });
  document.querySelectorAll("[data-cash-del]").forEach(b => { b.onclick = () => onRemove(b.dataset.cashDel); });
}
