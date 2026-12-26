# Installieren

Ein fertiges Setup zum Herunterladen gibt es noch nicht. Bis dahin baust du es selbst. Das geht unter Windows und unter Linux und steht unter [Bauen und Testen](Bauen-und-Testen.md). Heraus kommt die Datei `NyuPhotos-Setup.exe`.

## Was du brauchst

- Windows 10 oder 11 mit 64 Bit. Auf anderen Fassungen bricht das Setup mit einem Hinweis ab.
- Keine Administratorrechte. Die App wird nur für dich installiert, nicht für andere Benutzer am selben PC.

## Mit Fenster

1. Starte `NyuPhotos-Setup.exe`.
2. Wähle den Ordner oder lass den Vorschlag stehen.
3. Am Ende kannst du die App gleich starten.

Das Setup spricht Deutsch und Englisch.

**Warnung von Windows:** Das Setup ist nicht digital unterschrieben. Windows kann deshalb warnen, wenn du es startest. Starte nur ein Setup, das du selbst gebaut hast oder dessen Herkunft du kennst.

## Ohne Fragen

Für Skripte gibt es einen stillen Modus. Er zeigt keine Fenster und fragt nichts:

```bat
NyuPhotos-Setup.exe /S
```

Einen anderen Ordner gibst du mit `/D` an. Das muss ganz am Ende stehen, ohne Anführungszeichen:

```bat
NyuPhotos-Setup.exe /S /D=D:\Apps\NyuPhotos
```

| Rückgabe | Bedeutung |
| --- | --- |
| 0 | Alles hat geklappt. |
| 2 | Die App läuft noch, es wurde nichts geändert. |
| 3 | Dieses Windows passt nicht. |

Für deinen Benutzer muss der Ordner beschreibbar sein, denn das Setup fragt nicht nach mehr Rechten.

## Was wohin kommt

| Was | Wohin |
| --- | --- |
| App, Lizenztexte und `Entfernen.exe` | `%LOCALAPPDATA%\Programs\NyuPhotos` |
| Eintrag im Startmenü | „NyuPhotos“ |
| Eintrag unter „Installierte Apps“ | „NyuPhotos“ |
| Daten der App | `%LOCALAPPDATA%\NyuOS\Fotos` |

`%LOCALAPPDATA%` ist ein versteckter Ordner in deinem Benutzerordner. Du kannst den Namen so in die Adresszeile des Explorers tippen. Den Ordner mit den Daten legt erst die App beim Start an.

## Neue Fassung einspielen

Starte einfach das neue Setup. Es schlägt den alten Ordner vor und ersetzt die App darin. Alben, Favoriten und Bearbeitungen bleiben.

Läuft die App noch, bittet dich das Setup, sie zu schließen. Von selbst beendet es sie nie.

## Entfernen

Öffne in Windows die Einstellungen, dann „Installierte Apps“, und entferne dort „NyuPhotos“. Ohne Fragen geht es mit `Entfernen.exe /S` im Ordner der App.

Entfernt wird nur, was das Setup angelegt hat. Das bleibt liegen:

- deine Fotos
- der Ordner `%LOCALAPPDATA%\NyuOS\Fotos` mit Alben, Favoriten, Bearbeitungen und Vorschaubildern
- fremde Dateien, die du selbst in den Ordner der App gelegt hast

Installierst du die App später wieder, ist deine Mediathek wie vorher da. Willst du alles loswerden, lösche den Ordner `%LOCALAPPDATA%\NyuOS\Fotos` von Hand. Alben, Favoriten und Bearbeitungen sind dann weg, deine Fotos nicht.
