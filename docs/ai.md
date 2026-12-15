# Filewarden: die KI-Funktionen

Filewarden ist ein Dateimanager mit einem Assistenten als Hauptfunktion. Er baut auf dem MIT-lizenzierten Code von **rustyfiles** auf (siehe [NOTICE](../NOTICE)).
Das Modell ist austauschbar: jeder **OpenAI-kompatible Endpunkt** geht, lokal oder
extern. Ohne Endpunkt läuft die App wie ein normaler Dateimanager.

## Einrichten

1. Das Zahnrad im Assistenten-Panel: der KI-Knopf in der Symbolleiste, oder `?` in
   der Adressleiste. Ist der Assistent schon eingerichtet, führt auch
   **Rechtsklick → Filewarden › Optionen…** dorthin.
2. **Endpunkt** eintragen, z. B.:
   - llama.cpp: `http://127.0.0.1:8080/v1`
   - Ollama: `http://127.0.0.1:11434/v1`
   - LM Studio: `http://127.0.0.1:1234/v1`
   - OpenAI: `https://api.openai.com/v1`
   - OpenRouter: `https://openrouter.ai/api/v1`
3. **Modelle laden** drücken: die App fragt `GET /v1/models` und zeigt die Namen als
   Knöpfe. Ein Klick trägt den Namen ein. So muss niemand die Schreibweise raten.
4. **Schlüssel** nur bei Diensten, die einen verlangen. Er wird für das Windows-Konto
   mit DPAPI verschlüsselt in `ai_keys.dat` gespeichert, nie in `settings.toml`.

Beim llama.cpp-Server das Vision-Projektor mitladen, wenn Bilder gehen sollen:

```sh
llama-server -m qwen3.5-2b-q4_k_m.gguf --mmproj mmproj-qwen3.5-2b-f16.gguf \
  --host 127.0.0.1 --port 8080 -c 16384 --jinja
```

`--jinja` ist nötig, damit der Server Tool-Calls im OpenAI-Format annimmt.

## Optionen

Alles außer dem Senden an externe Endpunkte ist zuerst an. Der Nutzer entscheidet,
was bleiben soll: das Panel speichert die Schalter in `settings.toml` unter `[ai]`.

| Schalter | Standard | Wirkung |
|---|---|---|
| Datei-Werkzeuge | an | Das Modell darf Ordner lesen, suchen und Dateien ansehen. Aus: nur Chat. |
| Im Kontextmenü zeigen | an | Die Zeilen unter **Filewarden** erscheinen im Rechtsklick-Menü. |
| Dokumente lesen | an | Das Werkzeug `read_document` liest DOCX, XLSX, PPTX, ODF, RTF und HTML. |
| Text in Bildern lesen | an | Das Werkzeug `read_image_text` liest Text mit Windows OCR, ohne Netz. |
| Änderungspläne erlauben | an | Schreib-Werkzeuge werden angeboten. Aus: nur lesen und antworten. |
| Vorschaubilder senden | an | Genau eine ausgewählte Rastergrafik bis 2 MB geht als Bild mit. |
| An externen Endpunkt senden | aus | Ohne diese Zustimmung geht nichts an einen nicht-lokalen Endpunkt. |
| Verlauf | 8 | So viele frühere Zeilen der Unterhaltung gehen mit (0 bis 20, im Panel einstellbar). |

Ein ausgeschaltetes Werkzeug wird dem Modell gar nicht erst angeboten. Ein Aufruf
kommt dann nicht als Fehler zurück, sondern es gibt ihn nicht.

## Benutzen

- **Fragezeile**: in der Adressleiste `?` tippen, Frage schreiben, Enter.
- **Kontextmenü**: Rechtsklick auf Dateien, Ordner oder den leeren Bereich →
  **Filewarden**. Die Zeilen richten sich nach der Auswahl:
  - Ordner: aufräumen, nach Inhalt sortieren, zusammenfassen.
  - Fotos: nach Datum sortieren, nach Datum umbenennen, beschreiben, **Text lesen**.
  - Dokumente: Rechnungen finden, umbenennen, **Inhalt zusammenfassen**.
  - Mehrere Dateien: umbenennen, nach Typ in Ordner legen.
  - Leerer Bereich: großen und alten Ballast finden, Kopien finden.
- **Panel**: rechts angedockt, Zahnrad für die Optionen, Esc schließt.
  Es kennt den offenen Ordner und die Auswahl.

### Chat je Ordner

Jeder Ordner hat im Panel seine eigene Unterhaltung, mit ihrem Plan und ihrem
Rückgängig-Knopf. Beim nächsten Senden in einem anderen Ordner wechselt der Chat;
wer zurückkommt, findet die alten Zeilen und den offenen Plan wieder. Der Kopf des
Panels zeigt den Ordner der angezeigten Unterhaltung vor dem Modell. Die Chats
liegen nur im Arbeitsspeicher: ein Schließen des Fensters oder ein Neustart leert
sie, so wie den Verlauf bisher.

Das Panel zeigt Antworten beim Streamen, jeden Werkzeugaufruf als kurze Zeile und
am Ende eine **Plan-Karte**. Erst **Anwenden** führt aus. Verschieben und Kopieren
laufen über die Engine der App, Löschen geht in den Papierkorb. Nichts wird
überschrieben.

### Rückgängig

Jeder erfolgreiche Schritt eines angewendeten Plans landet als **ein** Eintrag im
Undo-Stapel der App. Nach dem Anwenden steht **Rückgängig** an der Antwort; `Ctrl+Z`
tut dasselbe. Ein Klick nimmt alle Schritte dieses Plans in umgekehrter Reihenfolge
zurück, nicht nur den letzten. Ist inzwischen ein neuerer Vorgang oben, sagt der
Knopf das und ändert nichts. Der Stapel hält 50 Vorgänge; ein Neustart leert ihn.

### Dokumente und OCR

`read_document` liest den Text aus Office- und ODF-Dateien, RTF und HTML. Die
Umwandlung ist dieselbe, die die Vorschau nutzt: Text und Tabellen, keine Bilder
und kein Seitenlayout. Eine PDF wird **nicht** als Text gelesen; für eine Seite
gibt es die Vorschau als Bild.

`read_image_text` nutzt Windows.Media.Ocr. Das ist lokal, schnell und braucht keine
Zusatzsoftware. Die Sprache kommt aus den OCR-Sprachpaketen des Systems. Das
Werkzeug liest nur Text; das Bild selbst wird nicht an das Modell geschickt, wenn
die Option **Vorschaubilder senden** aus ist.

## Datenschutz

- Lokale Endpunkte (`localhost`, `127.0.0.1`, `::1`) brauchen keine Zustimmung.
- Externe Endpunkte sind standardmäßig gesperrt; **An externen Endpunkt senden**
  schaltet sie frei. Text, Dokumentauszüge und ein Vorschaubild verlassen dann das
  Gerät.
- OCR und Dokumenttext entstehen auf dem PC. Nur der Auszug, den das Modell als
  Werkzeug-Ergebnis bekommt, geht an den Endpunkt.
- Schlüssel liegen verschlüsselt für das Windows-Konto in `ai_keys.dat`.

## Umgebungsvariablen

| Variable | Zweck |
|---|---|
| `FILEWARDEN_CONFIG_DIR` | eigenes Datenverzeichnis (Testkopien) |
| `RUSTYFILES_CONFIG_DIR` | alte Variable, weiterhin als Alias gelesen |
| `FILEWARDEN_AI_KEY` | Schlüssel für einen Lauf, ohne DPAPI-Datei |
| `RUSTYFILES_AI_KEY` | alter Alias |

## Grenzen dieses Stands

- Kein PDF-Text: PDF-Seiten zeigt die Vorschau, `read_document` liest sie nicht.
- Keine semantische Suche. Der Assistent findet Dateien über Namen und Werkzeuge,
  nicht über Bedeutung.
- Keine Hintergrundarbeit: das Modell plant, der Nutzer wendet an. Automatische
  Regeln sind Sache des Datei-Organizers, nicht des Assistenten.
- Manche kleinen Modelle schreiben Werkzeugaufrufe als Text, zum Beispiel
  `plan: list_files(path='C:\\Users\\me\\Downloads')`. Filewarden liest solche
  Zeilen, ordnet bekannte Namen wie `list_files` dem echten Werkzeug `list_folder`
  zu und führt den Aufruf aus. Ein Modell mit echten Tool-Aufrufen ist besser.
- Kein Audit-Protokoll als JSONL und kein Modell-Download.
- Die Chats im Panel gelten für die geöffnete Sitzung; sie werden nicht gespeichert.
- Noch nicht gebaut: eine Übersetzung von Alltagssprache in Suchfilter, ein
  Regelentwurf für den Datei-Organizer aus einem Satz, semantische Suche und
  Aktionen des Assistenten in der Dateiliste (Auswahl, Vorschau, Sprung in einen
  Ordner).
- Der Assistent führt nichts im Hintergrund aus. Automatische Regeln gehören dem
  Datei-Organizer.

## Siehe auch

- [Suche und Namensindex](search.md): sofortige Suche über lokale Laufwerke.
- [Datenträgerbelegung](disk-usage.md): der Baum, der zeigt, was Platz braucht.

## Tests

```sh
cargo +1.100.1 test -p rf-ai -p rf-agent --lib
cargo +1.100.1 test -p rf-app --lib ai::
cargo +1.100.1 build --profile fast -p rf-app --bin filewarden
```

Der Test `a_turn_asks_the_endpoint_turns_the_call_into_a_plan_and_applies_it`
startet einen Mock-Endpunkt im Prozess: Anfrage → Tool-Call → Plan → Apply auf
einen Temp-Ordner. `a_switched_off_feature_takes_its_tool_out_of_the_request`
prüft, dass die Options-Schalter die Werkzeugliste wirklich kürzen.
`a_text_plan_lists_the_folder_and_is_not_shown_raw` prüft den Fall aus dem
Fehlerbericht: Das Modell schreibt `plan: list_files(path=...)`, der Aufruf wird
als `list_folder` ausgeführt, und der rohe Text erscheint nicht im Chat.
