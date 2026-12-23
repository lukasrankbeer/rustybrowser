# RustyBrowser: Design für Version 1

Stand: 2026-12-23. Status: vom Nutzer freigegeben.

Markierung: **[Nutzer]** = vom Nutzer gewünscht oder bestätigt. **[Festlegung]** = Entscheidung von Claude, kann geändert werden.

## 1. Zweck

Ein einfacher Browser in Rust, mit dem man im Alltag surfen kann. **[Nutzer]**

Version 1 ist gelungen, wenn man damit einen normalen Tag lang surfen kann, ohne wegen einer fehlenden Grundfunktion den Browser zu wechseln. **[Festlegung]**

## 2. Umfang

### Enthalten **[Nutzer]**

1. Tabs, die nach einem Neustart wieder da sind
2. Adressleiste, die auch als Suchfeld dient
3. Zurück, Vor, Neu laden und übliche Tastenkürzel
4. Lesezeichen und Verlauf
5. Downloads

### Nicht enthalten

- Passwortspeicher, Werbeblocker, Erweiterungen **[Nutzer]**
- Vorschläge beim Tippen, Import aus anderen Browsern, privater Modus, Synchronisierung, Installer, automatische App-Updates, macOS und Linux **[Festlegung]**

### Darf nicht passieren

- Eine Webseite kann Verlauf, Lesezeichen oder Browserfunktionen auslesen oder steuern.
- Ein Absturz oder eine beschädigte Datei löscht Lesezeichen, ohne dass eine Kopie bleibt.
- Die Oberfläche friert ein, während eine Seite lädt.

## 3. Ansätze

| Ansatz | Vorteil | Nachteil |
|---|---|---|
| **`wry` + `tao` (gewählt)** **[Nutzer]** | Wenig Ballast, viel Kontrolle, Oberfläche in HTML/CSS | Tab-Verwaltung wird selbst geschrieben |
| Tauri | Installer und Updates dabei | Mehrere Webansichten in einem Fenster gelten als instabil |
| Direkt WebView2 + Windows | Volle Kontrolle | Deutlich mehr Code für dieselben Funktionen |

Eine eigene Engine scheidet aus, weil zu viele moderne Seiten damit nicht laufen.

## 4. Rahmenbedingungen

- Windows 11, WebView2 Runtime (installiert: 159.0.4402.72).
- `wry` 0.58.2 und `tao` 0.38.0 waren am 2026-12-23 die neuesten stabilen Versionen. `wry` verlangt mindestens Rust 1.92.
- Rust muss noch installiert werden, dazu die C++ Build Tools von Microsoft, falls sie fehlen. Beides erst nach Zustimmung des Nutzers.

## 5. Aussehen **[Nutzer]**

```
┌──────────────────────────────────────────────┐
│ [Wikipedia ×] [YouTube ×] [+]        _  □  × │
│ ←  →  ⟳  [ Suchen oder Adresse…     ☆ ]   ☰ │
├──────────────────────────────────────────────┤
│                  Webseite                    │
└──────────────────────────────────────────────┘
```

- Hell oder dunkel nach Windows-Einstellung.
- Die Tab-Zeile ersetzt die Titelleiste. Fenster ziehen, Doppelklick zum Maximieren und Größe ändern am Rand funktionieren weiterhin.
- Bei vielen Tabs werden sie schmaler, danach ist die Zeile scrollbar.
- ☰ öffnet ein natives Windows-Menü mit Lesezeichen, Verlauf, Downloads und Einstellungen. Ein HTML-Menü würde am Rand der schmalen Leiste abgeschnitten. **[Festlegung]**
- Diese vier Bereiche öffnen sich als interne Seiten in einem Tab. **[Festlegung]**

## 6. Verhalten

### Tabs
- Neue Tabs zeigen eine schlichte Startseite mit den Lesezeichen; der Cursor steht in der Adressleiste.
- Links, die ein neues Fenster verlangen, öffnen einen neuen Tab. Die Verbindung zur Ursprungsseite bleibt erhalten, weil manche Logins sie brauchen.
- Wird der letzte Tab geschlossen, schließt sich der Browser.
- Beim Start kommen Tabs, Reihenfolge und aktiver Tab zurück. Zunächst lädt nur der aktive Tab, die anderen beim Anklicken. Der Zurück-Verlauf je Tab wird nicht wiederhergestellt.

### Adressleiste
Die Eingabe wird ohne Leerzeichen am Rand der Reihe nach geprüft:
1. Leer: nichts passiert.
2. Beginnt mit `http://` oder `https://`: direkt öffnen.
3. `localhost` oder eine IP-Adresse, auch mit Port und Pfad: mit `http://` öffnen.
4. Enthält kein Leerzeichen und sieht wie eine Domain aus: mit `https://` öffnen.
5. Alles andere: Suche.

`javascript:`, `data:` und `file:` werden nicht ausgeführt, sondern als Suchtext behandelt. Die Leiste zeigt immer die echte Adresse des aktiven Tabs. Unverschlüsselte Seiten (`http://`) erhalten den Hinweis „Nicht sicher“.

### Suche
Standard ist DuckDuckGo **[Nutzer]**. In den Einstellungen stehen außerdem Google, Bing und Startpage zur Wahl.

### Lesezeichen und Verlauf
- ☆ fügt die aktuelle Seite hinzu oder entfernt sie. Eine flache Liste ohne Ordner genügt.
- Der Verlauf speichert Adresse, Titel und Zeitpunkt, ist durchsuchbar, und Einträge lassen sich einzeln oder komplett löschen.
- „Verlauf löschen“ entfernt keine Cookies. Dafür gibt es in den Einstellungen „Browserdaten löschen“ mit Rückfrage.

### Downloads
- Ziel ist der Windows-Ordner „Downloads“. Gleiche Namen bekommen eine Nummer, nichts wird überschrieben.
- Die Liste zeigt „läuft“, „fertig“ oder „fehlgeschlagen“, dazu „Ordner öffnen“. Ohne Prozentanzeige in Version 1.
- Dateien werden nie automatisch geöffnet.

### Tastenkürzel
| Kürzel | Wirkung |
|---|---|
| Strg+T / Strg+W | Tab öffnen / schließen |
| Strg+Umschalt+T | Zuletzt geschlossenen Tab öffnen |
| Strg+Tab / Strg+Umschalt+Tab | Nächster / vorheriger Tab |
| Strg+L | Adressleiste |
| Strg+R, F5 | Neu laden |
| Alt+Links / Alt+Rechts | Zurück / Vor |
| Strg+D / Strg+H / Strg+J | Lesezeichen / Verlauf / Downloads |

Sie müssen auch wirken, wenn der Fokus in der Webseite liegt. Suchen (Strg+F), Zoom, Drucken und Vollbild kommen von WebView2; bei Vollbild blendet der Browser seine Leiste aus.

## 7. Aufbau

Ein Fenster (`tao`) enthält eine Webansicht für die Leiste und je geladenem Tab eine weitere. Nur der aktive Tab ist sichtbar.

| Teil | Aufgabe |
|---|---|
| `app` | Fenster, Ereignisschleife, verbindet die Teile |
| `tabs` | Reine Tab-Logik ohne Fenster: öffnen, schließen, wechseln, Sitzung |
| `address` | Eingabe zu Adresse oder Suche |
| `store` | Speichern und Laden der Daten |
| `webview` | Webansichten anlegen, Ereignisse von WebView2 weiterreichen |
| `downloads` | Dateinamen und Status |
| `ui/` | HTML, CSS und JavaScript für Leiste und interne Seiten, ins Programm eingebettet |

**Ablauf:** Klick in der Leiste → Nachricht an Rust → Rust ändert den Zustand → Rust schickt den neuen Zustand an die Leiste. Der gültige Zustand liegt nur in Rust.

## 8. Daten

- Ablage unter `%LOCALAPPDATA%\RustyBrowser`, ohne Konto und ohne eigene Telemetrie. **[Nutzer]**
- SQLite für Verlauf, Lesezeichen, Downloads, Einstellungen und Sitzung. Der Verlauf wächst stetig, dafür ist eine Datenbank besser als eine Textdatei. **[Festlegung]**
- Cookies und Cache verwaltet WebView2 in einem eigenen Unterordner.
- Die Sitzung wird bei jeder Tab-Änderung gespeichert, damit sie einen Absturz übersteht.

## 9. Sicherheit

- Nur die Leiste und interne Seiten dürfen Nachrichten an Rust senden. Tabs mit Webseiten bekommen diese Schnittstelle nicht. Wechselt ein Tab zwischen interner Seite und Webseite, wird seine Webansicht neu angelegt.
- Rust prüft jede Nachricht und lehnt unbekannte ab.
- Titel und Adressen von Webseiten werden in der Oberfläche nur als Text eingesetzt, nie als HTML.
- SmartScreen bleibt an und kann Daten zu Seiten und Downloads an Microsoft senden. **[Nutzer]**
- Kamera, Mikrofon, Standort und Benachrichtigungen fragen über den Dialog von WebView2 nach.
- Zertifikatsfehler zeigen die Warnseite von WebView2 und werden nie automatisch übergangen.

## 10. Fehlerfälle

| Fall | Verhalten |
|---|---|
| Seite nicht erreichbar | Fehlerseite von WebView2, Adresse bleibt stehen |
| Tab stürzt ab | Hinweis mit „Neu laden“, andere Tabs laufen weiter |
| Datenbank beschädigt | Alte Datei als Kopie behalten, neu beginnen, Nutzer informieren |
| WebView2 fehlt | Verständliche Meldung statt stillem Abbruch |
| Download schlägt fehl | Eintrag „fehlgeschlagen“ |

## 11. Prüfung

- Automatische Tests für `address`, `tabs`, `store`, Dateinamen von Downloads und die Prüfung der Nachrichten.
- Vor dem eigentlichen Bau ein kleiner Test-Prototyp: zwei Tabs, Tastenkürzel bei Fokus in der Seite, Login über ein neues Fenster, Vollbildvideo. Scheitert einer dieser Punkte, wird das Design angepasst, bevor der Rest entsteht.
- Am Ende ein Durchlauf im echten Programm: Suche, YouTube, Download, neues Fenster, Neustart mit Tabs. Logins testet der Nutzer selbst.

## 12. Offen für die Umsetzung

Genaue Farben, Abstände, Symbole, Datenbanktabellen und Nachrichtenformate entscheidet die Umsetzung im Rahmen dieses Dokuments.
