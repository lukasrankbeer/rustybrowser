"use strict";
// Zeigt nur an, was Rust per setState schickt. Texte von Webseiten nur per textContent.
const $ = (id) => document.getElementById(id);
const send = (type, data = {}) => window.ipc.postMessage(JSON.stringify({ type, ...data }));

const address = $("address");
const elements = new Map();
let state = null;
let typing = false;

const buttons = {
  "new-tab": "new_tab", minimize: "minimize", maximize: "toggle_maximize", close: "close_window",
  back: "back", forward: "forward", reload: "reload", bookmark: "toggle_bookmark",
  downloads: "open_downloads", menu: "open_menu",
};
for (const [id, type] of Object.entries(buttons)) $(id).addEventListener("click", () => send(type));
$("notice-action").addEventListener("click", () => send(state?.notice?.reload ? "reload" : "dismiss_notice"));

function createTab(id) {
  const tab = document.createElement("div");
  tab.className = "tab";
  tab.setAttribute("role", "tab");
  const title = document.createElement("span");
  title.className = "title";
  const close = document.createElement("button");
  close.tabIndex = -1;
  close.append($("close").firstElementChild.cloneNode(true));
  close.addEventListener("click", (e) => { e.stopPropagation(); send("close_tab", { id }); });
  tab.append(title, close);
  tab.addEventListener("mousedown", (e) => {
    if (e.button === 1) e.preventDefault();
    if (e.button === 0 && !close.contains(e.target)) send("activate_tab", { id });
  });
  tab.addEventListener("auxclick", (e) => { if (e.button === 1) send("close_tab", { id }); });
  tab.addEventListener("keydown", (e) => {
    if (e.target !== tab) return;
    if (e.key === "Enter" || e.key === " ") send("activate_tab", { id });
    if (e.key === "Delete") send("close_tab", { id });
    const next = { ArrowRight: tab.nextElementSibling, ArrowLeft: tab.previousElementSibling }[e.key];
    next?.focus();
  });
  return tab;
}

function renderTabs() {
  const open = new Set(state.tabs.map((t) => t.id));
  for (const [id, tab] of elements) if (!open.has(id)) { tab.remove(); elements.delete(id); }
  state.tabs.forEach((t, index) => {
    let tab = elements.get(t.id);
    if (!tab) elements.set(t.id, (tab = createTab(t.id)));
    if ($("tabs").children[index] !== tab) $("tabs").insertBefore(tab, $("tabs").children[index] ?? null);
    const active = t.id === state.active;
    const changed = tab.getAttribute("aria-selected") !== String(active);
    tab.setAttribute("aria-selected", active);
    tab.tabIndex = active ? 0 : -1;
    tab.classList.toggle("loading", t.loading);
    tab.firstElementChild.textContent = t.title;
    tab.title = t.title;
    tab.lastElementChild.setAttribute("aria-label", `${t.title} schließen`);
    if (active && changed) tab.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
}

window.setState = (next) => {
  const switched = state?.active !== next.active;
  const moved = state?.address !== next.address;
  state = next;
  renderTabs();
  if (switched || (moved && !document.hasFocus())) typing = false;
  // Waehrend der Eingabe bleibt der Text des Nutzers stehen.
  if (!typing && address.value !== state.address) {
    address.value = state.address;
    if (document.activeElement === address) address.select();
  }
  $("insecure").hidden = !state.insecure || typing;
  $("back").disabled = !state.can_back;
  $("forward").disabled = !state.can_forward;
  $("bookmark").disabled = !state.can_bookmark;
  $("bookmark").setAttribute("aria-pressed", state.bookmarked);
  $("maximize").setAttribute("aria-label", state.maximized ? "Verkleinern" : "Maximieren");
  $("downloads").hidden = !state.downloads;
  const label = state.downloads === "running" ? "Download läuft" : "Download beendet";
  $("downloads").setAttribute("aria-label", label);
  $("downloads").title = `${label} (Strg+J)`;
  $("notice").hidden = !state.notice;
  $("notice-text").textContent = state.notice?.text ?? "";
  $("notice-action").textContent = state.notice?.reload ? "Neu laden" : "Schließen";
};

window.focusAddress = () => { address.focus(); address.select(); };

address.addEventListener("input", () => { typing = true; $("insecure").hidden = true; });
let clicked = false;
address.addEventListener("mousedown", () => { clicked = document.activeElement !== address; });
address.addEventListener("mouseup", () => {
  if (clicked && address.selectionStart === address.selectionEnd) address.select();
  clicked = false;
});
window.resetAddress = () => {
  typing = false;
  address.value = state?.address ?? "";
  $("insecure").hidden = !state?.insecure;
};
address.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  window.resetAddress();
  address.select();
});
$("address-form").addEventListener("submit", (e) => {
  e.preventDefault();
  if (!address.value.trim()) return;
  typing = false;
  send("navigate", { input: address.value });
  address.blur();
});

$("strip").addEventListener("mousedown", (e) => {
  if (e.button !== 0 || !["strip", "drag", "tabs"].includes(e.target.id)) return;
  send(e.detail === 2 ? "toggle_maximize" : "drag_window");
});
$("tabs").addEventListener("wheel", (e) => { $("tabs").scrollLeft += e.deltaY || e.deltaX; }, { passive: true });
document.addEventListener("contextmenu", (e) => { if (e.target !== address) e.preventDefault(); });
for (const type of ["dragover", "drop"]) {
  document.addEventListener(type, (e) => { if (e.target !== address) e.preventDefault(); });
}

send("ready");
