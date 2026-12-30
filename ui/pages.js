"use strict";
// Texte von Webseiten nur per textContent einsetzen.
const send = (type, data = {}) => window.ipc.postMessage(JSON.stringify({ type, ...data }));
const main = document.querySelector("main");
const dialog = document.querySelector("dialog");
const page = location.pathname.slice(1);

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function confirmed(question, action) {
  document.getElementById("question").textContent = question;
  dialog.returnValue = "no";
  dialog.onclose = () => { if (dialog.returnValue === "yes") action(); };
  dialog.showModal();
}

function link(url, title) {
  const a = el("a", { className: "entry", href: url }, el("span", { textContent: title || url }), el("span", { textContent: url }));
  a.addEventListener("click", (e) => { e.preventDefault(); send("open_url", { url }); });
  return a;
}

function button(text, action, label) {
  const b = el("button", { type: "button", textContent: text });
  if (label) b.setAttribute("aria-label", label);
  b.addEventListener("click", action);
  return b;
}

const heading = (text) => { document.title = text; return el("h1", { textContent: text }); };
const list = (items, empty) => items.length ? el("ul", {}, ...items) : el("p", { className: "muted", textContent: empty });
const content = el("div");

const views = {
  start: {
    build: () => [heading("Lesezeichen"), content],
    update: (d) => list(d.bookmarks.map((b) => el("li", {}, link(b.url, b.title))),
      "Noch keine Lesezeichen. Mit dem Stern in der Adressleiste merkst du dir eine Seite."),
  },
  bookmarks: {
    build: () => [heading("Lesezeichen"), content],
    update: (d) => list(d.bookmarks.map((b) => el("li", {}, link(b.url, b.title),
      button("Entfernen", () => send("remove_bookmark", { url: b.url }), `${b.title || b.url} entfernen`))),
      "Noch keine Lesezeichen. Mit dem Stern in der Adressleiste merkst du dir eine Seite."),
  },
  history: {
    build: () => {
      const search = el("input", { type: "search", placeholder: "Verlauf durchsuchen" });
      search.setAttribute("aria-label", "Verlauf durchsuchen");
      search.addEventListener("input", () => send("search_history", { query: search.value }));
      return [heading("Verlauf"), el("div", { className: "tools" }, search,
        button("Verlauf löschen", () => confirmed("Den gesamten Verlauf löschen? Das lässt sich nicht rückgängig machen.", () => send("clear_history")))), content];
    },
    update: (d) => list(d.visits.map((v) => {
      const date = new Date(v.visited_at * 1000);
      return el("li", {}, el("time", { dateTime: date.toISOString(), textContent: date.toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" }) }),
        link(v.url, v.title), button("Entfernen", () => send("delete_visit", { id: v.id }), `${v.title || v.url} entfernen`));
    }), d.query ? "Keine Treffer." : "Der Verlauf ist leer."),
  },
  downloads: {
    build: () => [heading("Downloads"), content],
    update: (d) => list(d.downloads.map((x) => {
      const text = { running: "läuft", done: "fertig", failed: "fehlgeschlagen" }[x.state];
      const row = el("li", {}, el("div", { className: "entry" }, el("span", { textContent: x.name }), el("span", { textContent: x.host })),
        el("span", { className: x.state === "failed" ? "failed" : "muted", textContent: x.state === "done" && !x.exists ? "nicht mehr im Ordner" : text }));
      if (x.exists) row.append(button("Ordner öffnen", () => send("show_download", { id: x.id }), `Ordner von ${x.name} öffnen`));
      return row;
    }), "Noch keine Downloads."),
  },
  settings: {
    build: () => {
      const select = el("select", { id: "engine" }, ...[["duck_duck_go", "DuckDuckGo"], ["google", "Google"], ["bing", "Bing"], ["startpage", "Startpage"]]
        .map(([value, textContent]) => el("option", { value, textContent })));
      select.addEventListener("change", () => send("set_search_engine", { engine: select.value }));
      return [heading("Einstellungen"),
        el("h2", {}, el("label", { htmlFor: "engine", textContent: "Suchmaschine" })), select,
        el("h2", { textContent: "Browserdaten" }),
        el("p", { className: "muted", textContent: "Löscht Cookies und Cache. Du wirst dabei überall abgemeldet. Verlauf und Lesezeichen bleiben." }),
        button("Browserdaten löschen", () => confirmed("Cookies und Cache löschen? Du wirst auf allen Seiten abgemeldet.", () => send("clear_browsing_data")))];
    },
    update: (d) => { document.getElementById("engine").value = d.engine; },
  },
};

const view = views[page];
main.append(...view.build());
window.setPage = (data) => {
  const result = view.update(data);
  if (result) content.replaceChildren(result);
};
send("ready");
