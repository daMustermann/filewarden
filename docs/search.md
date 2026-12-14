# Suche mit Namensindex

Filewarden findet Dateien über einen eigenen Index der Dateinamen. Die Suche
antwortet in Sekundenbruchteilen, auch wenn ein Laufwerk Millionen Einträge hat.
Das ist dieselbe Idee wie bei Everything, nur in die App eingebaut.

## Wie der Index entsteht

- Für jedes gewählte Laufwerk speichert die App eine Liste der Namen mit ihrem
  Ordner. Ein Name steht nur einmal in der Datei: ein Laufwerk mit 4,8 Millionen
  Einträgen, aber 490 Tausend verschiedenen Namen braucht etwa 61 MB.
- Ein Ordner-Wächter hält den Index aktuell, solange die App läuft.
- Zwischen zwei Läufen liest die App das Änderungsjournal von NTFS (USN). Dann
  listet ein Start nur die geänderten Ordner neu auf: 0,2 s statt eines vollen
  Durchlaufs von 30 s auf `C:`.
- Netzwerk- und Cloud-Laufwerke haben kein verlässliches Journal. Sie werden
  regelmäßig neu gelesen, damit Änderungen von anderen Geräten ankommen.
- App-Daten, Caches, `node_modules` und `.git` bleiben außen vor. Wer in einem
  solchen Ordner sucht, durchsucht die Festplatte.

## Wo suchen

- **Schnellsuche** (`Alt+Space`): ein kleines Fenster über jeder App. Es findet
  Programme, Dateien und Ordner, Lesezeichen und bietet eine Websuche. Enter
  öffnet, `Ctrl+Enter` zeigt den Ordner, `Shift+Enter` öffnet die Vorschau.
- **Ordnersuche** (`Ctrl+F` in der Liste): sucht im offenen Ordner und darunter.
  Der Index beantwortet Suchanfragen für ganze Laufwerke.
- **Everything als Rückfall**: Läuft Everything und ist kein eigener Index bereit,
  fragt die App Everything über dessen IPC. So gibt es auch während des ersten
  Aufbaus sofort Ergebnisse.

## Inhaltssuche

Die Namenssuche findet Dateien an ihrem Namen. Für den Text **in** den Dateien gibt
es `inhalt:`:

- `inhalt:Rechnung` sucht in Textdateien, Code, Konfiguration und CSV.
- `inhalt:Stadtwerke 2026` sucht die Wörter auch mit Leerzeichen.
- `content:` und `içerik:` (türkisch für Inhalt) tun dasselbe.

Was gelesen wird:

- Text: TXT, MD, LOG, CSV, JSON, XML, TOML, INI, YAML und verbreitete
  Programmiersprachen.
- **Office-Dokumente** (DOCX, XLSX, PPTX, ODF, RTF, HTML): derselbe Leser wie beim
  Assistenten. Die Option ist an.
- **Bilder** mit Windows OCR: PNG, JPEG, TIFF und andere. Die Option ist aus, weil
  OCR langsam ist.

Beide Optionen stehen unter dem leeren Suchfeld. Dort lassen sich Suchen auch
**merken**: ein Klick auf eine gespeicherte Suche führt sie sofort aus, das X
vergisst sie. Eine gespeicherte Suche läuft im Ordner, der gerade offen ist; die
Liste liegt in `settings.toml` und wird nicht exportiert.

Ein Treffer ergibt **eine Zeile pro Datei**, nicht pro Zeile. Die Liste verhält
sich wie jede andere Suche: Enter öffnet die Datei, das Kontextmenü bietet ihre
Befehle.

### Grenzen der Inhaltssuche

- Eine **PDF** wird nicht gelesen. Es gibt keine Textextraktion; die Vorschau
  zeigt die Seite als Bild.
- Höchstens 40.000 Dateien werden geprüft, jede Art, auch Bilder ohne OCR.
  Danach steht **unvollständig** in der Statusleiste. Textdateien bis 4 MB werden
  ganz gelesen, größere übersprungen.
- Binärdateien ohne lesbaren Text werden übersprungen. Archive (ZIP, 7z, RAR)
  werden nicht geöffnet.
- Versteckte Dateien und Ordner bleiben außen vor, solange **Versteckte Elemente**
  aus ist. `.git`, `node_modules`, `target` und ähnliche Ordner werden immer
  übersprungen.
- Die Suche läuft auf einem Hintergrund-Thread. Das **X** neben dem Fortschritt in
  der Statusleiste beendet sie. Der Zähler dort nennt die geprüften Dateien und die
  Treffer, auch während die Suche noch läuft.

## Einstellungen

**Einstellungen › Suche › Dateisuche und Index**:

- **Schneller Suchindex**: schaltet den Index ein oder aus.
- Laufwerke wählen, harte Platten und Cloud-Laufwerke zulassen.
- Ordner ausschließen, die nie im Index erscheinen sollen.
- **Schnellsuche**: Kürzel, Zahl der Dateitreffer, Lesezeichen und Websuche.
- **Ordnergrößen**: Größen aus Everything übernehmen, statt die Platte zu lesen.

## Grenzen

- Der Index kennt **Namen**, keinen Inhalt. Für Text in Dateien gibt es `inhalt:`
  und den Werkzeugaufruf `search_text` des Assistenten.
- Versteckte und Systemordner sind je nach Einstellung ausgenommen.
- Ein Laufwerk, das noch nie indexiert wurde, wird beim ersten Start einmal
  gelesen. Währenddessen antwortet Everything, wenn es läuft.

## Messwerte

Aus dem Geschwindigkeitstest des Projekts (Ryzen 7 9800X3D, NVMe, Windows 11):

| Suche | Zeit |
|---|--:|
| 3,6 Millionen Einträge nach „rapor“ | 0,38 s |
| `*.dll` unter `C:\Windows` (342.492 Einträge) | 7,8 s |
| `dir /s /b` auf denselben Ordner | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

Die Suche läuft auf sechs Threads mit Hintergrundpriorität. Sie folgt keinen
Junctions, damit der Rest des Rechners bedienbar bleibt.
