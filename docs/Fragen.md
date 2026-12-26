# Fragen

## Wo kann ich NyuPhotos herunterladen?

Noch nirgends. Bisher musst du das Setup [selbst bauen](Bauen-und-Testen.md).

## Kostet die App etwas, und brauche ich ein Konto?

Nein, beides nicht.

## Schickt die App meine Fotos irgendwohin?

Nein. Ins Netz geht sie nur, wenn du Immich verbindest, und dann nur zu der Adresse, die du einträgst. Dort liest sie und lädt nichts hoch. Suchst du etwas, geht dein Suchtext an deinen Immich-Server.

## Warum steht ein Bild doppelt da, obwohl es auch bei Immich liegt?

Beide Dateien sind dann nicht Byte für Byte gleich. Das passiert, wenn ein Programm sie neu gespeichert oder verkleinert hat. Direkt nach dem Verbinden kann es auch daran liegen, dass die App deine Fotos noch vergleicht.

Liegt deine Datei nur online bei OneDrive, vergleicht die App sie nicht, weil sie sie dafür herunterladen müsste.

Liegt das Bild bei Immich in einer externen Bibliothek, bleibt es immer doppelt. Immich nennt dort keine Prüfsumme des Inhalts. Nach dem Namen geht die App nicht, sonst würde sie verschiedene Bilder verwechseln.

## Warum fehlt eine Person, die ich in Immich sehe?

Personen ohne Namen, die nur auf wenigen Bildern sind, nennt Immich anderen Programmen nicht. Gib ihnen dort einen Namen. Ausgeblendete Personen zeigt die App auch nicht.

## Kann die App Fotos zu Immich hochladen oder sichern?

Nein, noch nicht.

## Verändert die App meine Originale?

Nein. Bearbeitungen stehen getrennt von der Bilddatei. Auch beim Drehen bleibt die Datei, wie sie ist. Nur wenn du ein Foto löschst, wandert es in den Papierkorb.

## Warum sieht mein bearbeitetes Foto in anderen Programmen aus wie vorher?

Weil dort das unveränderte Original liegt. Wähle beim Foto „Als Kopie speichern“, dann entsteht eine neue Datei mit deinen Änderungen.

## Warum fehlen Bilder von meinem Handy?

Viele Handys speichern in HEIC. Das öffnet die App noch nicht, genauso wenig wie Videos. Unter „Alle Fotos“ steht unten im Fenster, wie viele Bilder in anderen Formaten in deinen Ordnern liegen.

## Mein Handy oder meine Kamera taucht beim Importieren nicht auf. Was nun?

Die App kann nur Ordner und Laufwerke auswählen. Stecke die Speicherkarte in den PC, oder kopiere die Bilder zuerst mit dem Explorer in einen Ordner.

## Ein Foto steht am falschen Tag. Warum?

In der Datei steht dann kein Aufnahmedatum oder ein falsches. Fehlt es, nimmt die App die Zeit der letzten Änderung. Das Datum in der App zu ändern geht noch nicht.

## Kann ich ein gelöschtes Foto zurückholen?

Ja, 30 Tage lang unter „Zuletzt gelöscht“, solange du den Papierkorb von Windows nicht leerst. Danach löscht die App es endgültig.

## Ich habe einen Stick abgezogen. Sind meine Alben weg?

Nein. Der Ordner steht nur auf „Nicht angeschlossen“, und seine Fotos lassen sich nicht öffnen. Steckst du den Stick wieder an, geht alles weiter wie vorher.

Das gilt nur, wenn er denselben Laufwerksbuchstaben bekommt. Unter einem anderen Buchstaben hält die App die Fotos für neu, ohne Alben, Favoriten und Bearbeitungen. Gib dem Stick dann in der Datenträgerverwaltung von Windows den alten Buchstaben zurück.

## Die App meldet, das alte Verzeichnis war unlesbar. Was heißt das?

Beide Dateien mit der Mediathek waren beschädigt. Deine Fotos sind noch da, aber Alben, Favoriten und Bearbeitungen beginnen von vorn. Die alten Dateien liegen mit der Endung `.kaputt` weiter unter `%LOCALAPPDATA%\NyuOS\Fotos`. Hast du eine Sicherung dieses Ordners, spiele sie bei geschlossener App zurück.

## Die App sagt, die Mediathek stammt von einer neueren Fassung. Und jetzt?

Du hast eine ältere Fassung gestartet als zuletzt. Sie öffnet die Mediathek nicht, damit nichts verloren geht. Installiere wieder die neuere.

## Warum warnt Windows vor dem Setup?

Weil es nicht digital unterschrieben ist. Mehr dazu steht unter [Installieren](Installieren.md).

## Gibt es NyuPhotos für Mac, Linux oder das Handy?

Nein. Es gibt nur die Fassung für Windows mit 64 Bit. In NyuOS ist die App als „Fotos“ dabei.

## Wo melde ich einen Fehler?

An [ideas@nyuos.de](mailto:ideas@nyuos.de). Bei Sicherheitslücken gilt ein anderer Weg, siehe [Mitmachen](Mitmachen.md).
