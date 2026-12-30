# RustyBrowser

Ein einfacher Browser für Windows 11, geschrieben in Rust. Webseiten zeigt die
Engine von Microsoft Edge (WebView2) an. Fenster, Tabs, Adressleiste, Verlauf,
Lesezeichen und Downloads sind eigener Code.

## Starten

`target\release\rustybrowser.exe`

## Bauen

Voraussetzungen: Rust ab 1.92, die C++-Tools von Visual Studio und das Windows SDK.
`build-env.ps1` erwartet das SDK im Ordner `.sdk` (nicht im Repository):

- `.sdk\cpp`: Inhalt des NuGet-Pakets `Microsoft.Windows.SDK.CPP`
- `.sdk\x64`: Inhalt des NuGet-Pakets `Microsoft.Windows.SDK.CPP.x64`

Ist das SDK über den Visual Studio Installer eingerichtet, entfällt `build-env.ps1`.

```powershell
. .\build-env.ps1
cargo test
cargo build --release
```

Nicht in Git Bash bauen: Dessen `link.exe` verdeckt den Linker von Microsoft.

## Tastenkürzel

| Kürzel | Wirkung |
|---|---|
| Strg+T / Strg+W | Tab öffnen / schließen |
| Strg+Umschalt+T | Geschlossenen Tab wieder öffnen |
| Strg+Tab / Strg+Umschalt+Tab | Nächster / vorheriger Tab |
| Strg+L | Adressleiste |
| Strg+R, F5 | Neu laden |
| Alt+Links / Alt+Rechts | Zurück / Vor |
| Strg+D / Strg+H / Strg+J | Lesezeichen / Verlauf / Downloads |

## Daten

Alles liegt in `%LOCALAPPDATA%\RustyBrowser`, ohne Konto und ohne eigene Telemetrie.
Microsoft SmartScreen ist an und kann Daten zu Seiten und Downloads an Microsoft
senden. `RUSTYBROWSER_DATA_DIR` legt für Tests einen anderen Ordner fest.

## Bekannte Grenzen

- Kein Passwortspeicher, kein Werbeblocker, keine Erweiterungen
- Keine Vorschläge beim Tippen, kein Import, kein privater Modus
- Fenster, die eine Seite ohne Klick öffnet, werden blockiert
- Downloads ohne Prozentanzeige; ein abgebrochener Download lässt sich nicht fortsetzen
- Strg+S speichert keine Seite; Bilder und Links gehen über das Kontextmenü
- Der Zurück-Verlauf eines Tabs geht beim Neustart verloren
