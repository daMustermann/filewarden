# Datenträgerbelegung

Die Seite **Datenträgerbelegung** zeigt, wohin der Platz unter einem Ordner oder
Laufwerk geht. Sie ist der TreeSize-Teil von Filewarden: eine Liste und eine
Karte, beide nach Größe sortiert.

## Öffnen

- Rechtsklick auf einen Ordner → **Datenträgerbelegung anzeigen**.
- Rechtsklick in den leeren Bereich eines Ordners → dieselbe Zeile.
- Ein Laufwerk in der Seitenleiste: sein Kontextmenü bietet die Analyse auch an.

## Was die Seite zeigt

- **Liste**: die Kinder des geöffneten Ordners, größte zuerst. Ein Doppelklick
  steigt in einen Ordner hinein; Zurück und Vorwärts funktionieren wie im
  Browser. `F5` misst neu.
- **Karte**: ein Squarified Treemap. Die Fläche eines Rechtecks ist die Größe.
  Ordner zeigen ihre eigenen Kinder eine Ebene tief, sobald das Rechteck groß
  genug ist. So sieht man auf einen Blick, welcher Unterordner die Wurzel des
  Problems ist.
- **Größe**: wahlweise logisch (Dateigröße) oder auf der Platte belegt. Beides
  steht im Kopf der Seite.

Der Durchlauf läuft mit niedriger Priorität auf eigenen Threads. Das Schließen
des Tabs stoppt ihn. Auf einer langsamen Festplatte **und** mit den nötigen
Administratorrechten liest die App zuerst die NTFS-Dateitabelle; sonst läuft ein
normaler Durchlauf.

## Doppelte Dateien

Der zweite Tab **Duplikate** sucht unter dem gezeigten Ordner nach Dateien mit
gleichem Inhalt. Die Suche geht billig vor:

1. gleiche Größe (aus dem Baum, ohne Lesen),
2. gleiche erste 64 KB (BLAKE3),
3. gleicher gesamter Inhalt (BLAKE3).

Die zu löschenden Kopien sind vorab angehakt, jeweils alle außer der neuesten.
Sie gehen in den Papierkorb, nie endgültig. Vorher prüft die App jede Datei noch
einmal: Was sich seit der Suche geändert hat, bleibt liegen.

## Ordnergrößen in der normalen Liste

In der Detailansicht kann die Größe eines Ordners in seiner Zeile stehen. Drei
Wege, je nach Einstellung:

- **Aus Everything**: Läuft Everything und indexiert es Ordnergrößen, kommt die
  Zahl aus seinem Index, ohne die Platte zu lesen.
- **Berechnen**: die App misst den Ordner, wenn die Spalte sichtbar ist.
- **Nur auf Anforderung**: die Größe erscheint erst nach einem Klick.

**Einstellungen › Dateien › Ordnergrößen** steuert das. Unbekannte Ordner misst
die App nur, wenn **Ordnergrößen berechnen** an ist oder jemand danach fragt.

## Grenzen

- Ein Ordner mit sehr vielen Dateien braucht beim ersten Durchlauf Zeit; die
  Karte erscheint danach sofort.
- Reparse-Punkte (Junctions, Cloud-Platzhalter) werden nicht doppelt gezählt.
  Cloud-Dateien, deren Inhalt nicht auf der Platte liegt, werden für Duplikate
  nicht heruntergeladen.
- Der Baum ist eine Momentaufnahme. `F5` macht eine neue.
