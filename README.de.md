<p align="center">
  <a href="README.md">English</a> ·
  <b>Deutsch</b>
</p>

# Filewarden

**Ein Dateimanager für Windows mit KI-Assistent, schneller Suche und Datenträgerbelegung.**

Filewarden ist ein eigenständiges Projekt unter der MIT-Lizenz. Es baut auf dem
Open-Source-Code von rustyfiles von Özer Güzel und Mitwirkenden auf (siehe
[NOTICE](NOTICE)) und ergänzt einen Assistenten, der Dateien lesen, durchsuchen und
Änderungen planen kann.

## Funktionen

### KI-Assistent

- Arbeitet mit jedem OpenAI-kompatiblen Endpunkt: llama.cpp, Ollama, LM Studio,
  OpenAI, OpenRouter, vLLM.
- Liest Text, Office-Dokumente (DOCX, XLSX, PPTX, ODF, RTF, HTML) und auf Wunsch
  Text in Bildern mit Windows-OCR. Diese Leser laufen auf deinem PC.
- Schlägt Änderungen als **Plan** vor. Nichts läuft, bis du **Anwenden** drückst.
  Verschieben und Kopieren nutzen die Engine der App, Löschen geht in den
  Papierkorb, und ein Klick nimmt einen ganzen Plan zurück.
- Ein Chat je Ordner. Jeder Ordner behält seine Zeilen, seinen Plan und seinen
  Rückgängig-Knopf für die Sitzung; das Schließen des Fensters löscht sie.
- Jeder Teil ist optional: Kontextmenü, Dateiwerkzeuge, Dokumente, OCR, Pläne,
  Bildlesen, entfernte Endpunkte und Verlaufslänge haben eigene Schalter.
- Einrichtung, Datenschutz und Grenzen: [docs/ai.md](docs/ai.md).

### Suche

- **Namenssuche** mit einem Index der Dateinamen: Treffer von lokalen Laufwerken
  in Millisekunden, wie bei Everything. Everything kann als Rückfall dienen, wenn
  es läuft.
- **Inhaltssuche** mit `inhalt:wort` (auch `content:` und `içerik:`): liest
  Textdateien, Office-Dokumente und, wenn eingeschaltet, Text in Bildern. PDFs und
  Archive werden nicht gelesen.
- **Gespeicherte Suchen** unter dem Suchfeld. Ein Klick führt eine gespeicherte
  Suche erneut aus.
- Einzelheiten und Grenzen: [docs/search.md](docs/search.md).

### Datenträgerkarte

Eine TreeSize-ähnliche Treemap der Datenträgerbelegung zeigt, was Platz belegt: zuerst die größten Ordner,
dann Dateien. Einzelheiten: [docs/disk-usage.md](docs/disk-usage.md).

### Dateimanager

Tabs, zwei Bereiche, Lesezeichen, Ordnerbaum, Archive, die sich wie Ordner öffnen,
eine Vorschau mit <kbd>Leertaste</kbd> (DirectLook), Stapel-Umbenennen, Tags, Undo,
Netzwerk- und FTP/SFTP-Orte, Papierkorb, Konverter für Bilder, Audio, Video,
Dokumente, Tabellen und Archive, und eine Kopier-Engine, die nicht am
Oberflächen-Thread hängt.

## Voraussetzungen

- Windows 11, x64 oder ARM64. Windows 10 ist nicht getestet.
- [Rust](https://rustup.rs) stabil.
- Visual Studio Build Tools mit der Arbeitslast **Desktop development with C++**.
- Optional: ein Windows-OCR-Sprachpaket für Text in Bildern.

Der übernommene Code enthält auch eine macOS-App. Dieses Repository testet sie
nicht; der Windows-Build wird unterstützt.

## Bauen und starten

```sh
cargo build --release -p rf-app --bin filewarden
target\release\filewarden.exe
```

Für die Entwicklung:

```sh
cargo run -p rf-app --bin filewarden -- C:\irgendein\ordner
```

Einen Build testen, ohne die eigenen Einstellungen zu ändern:

```sh
set FILEWARDEN_CONFIG_DIR=%TEMP%\filewarden-test
set RUSTYFILES_MULTI_INSTANCE=1
target\release\filewarden.exe
```

(`RUSTYFILES_MULTI_INSTANCE` ist ein alter Variablenname und funktioniert weiter.)

## Tests

```sh
cargo test -p rf-app -p rf-core -p rf-win
cargo test -p rf-ai -p rf-agent
```

## Assistent einrichten

1. Einen lokalen OpenAI-kompatiblen Server starten (llama.cpp, Ollama oder LM
   Studio), oder einen entfernten Dienst nutzen.
2. Das Assistenten-Panel öffnen (der **KI**-Knopf) und das Zahnrad drücken.
3. Endpunkt eintragen, Modellliste laden, ein Modell wählen und nur dann einen
   API-Schlüssel eintragen, wenn der Dienst einen braucht.
4. Im Panel fragen, oder `?` in der Adressleiste tippen.

Entfernte Endpunkte sind gesperrt, bis du sie in den Optionen erlaubst.
API-Schlüssel werden für dein Windows-Konto mit DPAPI verschlüsselt und in
`ai_keys.dat` gespeichert, nie in `settings.toml`. Die vollständige Anleitung ist
[docs/ai.md](docs/ai.md).

## Datenschutz

- Keine Telemetrie, keine Analyse, keine Konten.
- Der Assistent spricht nur mit dem Endpunkt, den du einstellst.
- OCR und Dokumenttext werden auf deinem PC gelesen. Nur der Ausschnitt, den das
  Modell als Werkzeug-Ergebnis bekommt, verlässt den Rechner, und nur nachdem du
  einen entfernten Endpunkt erlaubt hast.
- Automatische Updates sind in diesem Build ausgeschaltet.
- Der Add-on-Katalog und Themes werden aus diesem Repository gelesen, nicht aus
  dem rustyfiles-Projekt.
- Die vollständige Liste der Verbindungen steht in [PRIVACY.md](PRIVACY.md).

## Dokumentation

| Seite | Inhalt |
|---|---|
| [docs/ai.md](docs/ai.md) | Assistent: Einrichtung, Optionen, Pläne, Undo, Datenschutz, Grenzen |
| [docs/search.md](docs/search.md) | Namensindex, Inhaltssuche, gespeicherte Suchen |
| [docs/disk-usage.md](docs/disk-usage.md) | Datenträgerbelegung (Treemap) |
| [PRIVACY.md](PRIVACY.md) | Jede Netzwerkverbindung und wie man sie abschaltet |
| [SECURITY.md](SECURITY.md) | Sicherheitsprobleme melden |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Bauen, Tests, Pull Requests |
| [AGENTS.md](AGENTS.md) | Regeln für KI-Werkzeuge |
| [NOTICE](NOTICE) | Herkunft und Lizenz des Basiscodes |

## Stand und Grenzen

Filewarden ist ein junges Projekt. Assistent, Inhaltssuche, gespeicherte Suchen
und Chats je Ordner sind neu. Mit Ecken und Kanten ist zu rechnen.

- Noch keine Releases; automatische Updates sind aus.
- PDF-Text wird nicht gelesen. Die Vorschau zeigt PDF-Seiten als Bilder.
- Keine semantische Suche.
- Der macOS-Teil ist übernommen und hier nicht getestet.
- Das Projekt ist eigenständig; die rustyfiles-Autoren haben es nicht
  befürwortet.

## Mitmachen

Issues und Pull Requests sind willkommen:
<https://github.com/daMustermann/filewarden/issues>.

Lies zuerst [CONTRIBUTING.md](CONTRIBUTING.md). Für KI-Werkzeuge stehen die
kurzen Regeln in [AGENTS.md](AGENTS.md).

## Lizenz und Herkunft

Filewarden steht unter der MIT-Lizenz (siehe [LICENSE](LICENSE)). Der Basiscode ist
Copyright (c) Özer Güzel und Mitwirkende. [NOTICE](NOTICE) nennt die Herkunft und
die Änderungen in diesem Projekt.
