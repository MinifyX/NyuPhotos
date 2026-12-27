# Benutzen

## Das Fenster

Links stehen „Alle Fotos“, „Favoriten“, „Zuletzt gelöscht“, deine Alben und deine Quellen. „Alle Alben“ zeigt jedes Album mit Titelbild und Anzahl, auch wenn links nicht für alle Platz ist. Mit Immich kommt „Personen“ dazu. In der Mitte liegt die Zeitleiste, das neueste Foto zuerst. Oben suchst du, wählst die Gliederung und importierst. Ganz unten stehen Meldungen und die Anzahl der Fotos.

## Zeitleiste

Oben stellst du auf „Jahre“, „Monate“ oder „Tage“. Bei „Tage“ steht nur der letzte Monat Tag für Tag, davor fasst die App nach Monaten zusammen.

Das Datum kommt aus den Aufnahmedaten im Bild. Fehlen sie, zählt, wann die Datei zuletzt geändert wurde. Bei PNG ist das immer so. Auch bei WebP, AVIF und TIFF über 64 MB kann es so sein, wenn die Aufnahmedaten dort weit hinten stehen.

Die App sieht beim Start in deinen Ordnern nach, dazu wenn du zum Fenster zurückkehrst und wenn du F5 drückst. Versteckte Dateien und Ordner lässt sie aus.

## Ordner

Der Ordner „Bilder“ von Windows gehört immer dazu, samt Unterordnern. Mit „Quelle verbinden“ und „Ordner oder Laufwerk“ nimmst du weitere dazu. Die Bilder bleiben dabei, wo sie sind.

Einen Ordner nimmst du mit dem Kreuz neben seinem Namen wieder heraus. Es erscheint, wenn die Maus auf dem Ordner steht. Gelöscht wird dabei nichts. „Bilder“ lässt sich nicht herausnehmen.

Ziehst du einen Stick ab, steht am Ordner „Nicht angeschlossen“. Seine Fotos kannst du dann nicht öffnen. Alben, Favoriten und Bearbeitungen merkt sich die App, bis der Stick unter demselben Laufwerksbuchstaben zurück ist.

Auch ein Ordner im Netz geht, zum Beispiel `\\nas\fotos` oder ein verbundenes Laufwerk. Die App sieht ihn für sich durch, ein langsames NAS hält die Fotos auf deinem PC also nicht auf. Ist es aus, steht am Ordner „Nicht angeschlossen“, und nichts davon gilt als gelöscht. Löschen kann die App dort nichts, denn im Netz gibt es keinen Papierkorb. Schreiben tut sie nur, wenn du eine bearbeitete Kopie speicherst, die landet neben dem Original.

Verschiebst du ein Foto innerhalb eines Ordners aus der Liste oder benennst es um, erkennt die App es wieder. Das klappt nicht, wenn sie es mit einem anderen verwechseln könnte. Verschiebst du es von einem Ordner der Liste in einen anderen, kann es als neues Foto gelten.

## Immich verbinden

Hast du einen eigenen [Immich](https://immich.app/)-Server, zeigt die App auch dessen Bilder. Sie liest dort nur und ändert nichts. Nötig ist Immich ab 3.2, geprüft ist die Anbindung mit 4.0.0.

1. Lege in Immich in den Kontoeinstellungen unter „API-Schlüssel“ einen neuen Schlüssel an. Gib ihm nur die Rechte aus der Tabelle, mehr braucht die App nicht.
2. Klicke in der App links auf „Quelle verbinden“ und dann auf „Immich“.
3. Trage die Adresse ein, zum Beispiel `https://fotos.example.com`. Port und Unterpfad gehen auch, `/api` am Ende darf stehen oder fehlen.
4. Füge den Schlüssel ein und klicke auf „Verbinden“.

| Recht | Wofür |
| --- | --- |
| `asset.read` | Liste der Bilder und Suche |
| `asset.view` | Vorschaubilder |
| `asset.download` | Originale |
| `album.read` | Alben |
| `person.read` | Personen und ihre Gesichter |

Fängt die Adresse mit `http://` an, ist die Verbindung nicht verschlüsselt. Die App warnt dich dann, bevor sie den Schlüssel abschickt. Traut Windows dem Zertifikat des Servers nicht, verbindet sie sich nicht. Bei einem selbst ausgestellten Zertifikat musst du dessen Aussteller erst in Windows als vertrauenswürdig eintragen.

Danach stehen die Bilder zusammen mit deinen in „Alle Fotos“, sortiert nach der Aufnahmezeit. Unter „Quellen“ zeigt „Immich“ nur die vom Server, seine Alben stehen mit einer Wolke bei deinen, auch unter „Alle Alben“.

- Ein Bild, das hier und dort liegt, steht nur einmal da. Die App erkennt es am Inhalt, nicht am Namen.
- Die **Wolke** auf einem Bild heißt: Es liegt nur bei Immich.
- Rechts neben einem offenen Foto steht unter „Liegt hier“, wo es überall ist.
- HEIC und RAW öffnet die App nicht selbst. Von Immich zeigt sie dann die große Vorschau und schreibt das dazu.
- Von Videos siehst du Standbild und Dauer.
- Archivierte, gesperrte und gelöschte Bilder von Immich zeigt die App nicht.
- Favorit, Bearbeiten, Löschen und „Zum Album“ gibt es nur für Fotos auf deinem PC. Favoriten von Immich siehst du, ändern kannst du sie nur dort.

Neues holt die App beim Start, alle 10 Minuten und wenn du F5 drückst. Ist der Server nicht da, steht das an der Quelle. Was die App schon kennt, bleibt dann sichtbar, und nichts davon gilt als gelöscht. Sie versucht es jede Minute wieder.

Zum Trennen fährst du mit der Maus auf „Immich“ und klickst auf das Kreuz. Auf deinem PC verschwinden dann der Schlüssel und alles, was von Immich gespeichert ist. Auf dem Server bleibt alles, wie es ist. Den Schlüssel selbst löschst du bei Bedarf in Immich.

## Importieren

„Importieren“ kopiert alle Bilder aus einem Ordner, von einem Stick oder von einer Speicherkarte nach „Bilder“. Dort landen sie in Ordnern nach Monaten, zum Beispiel `2026-12`. Kameras und Handys gehen nur, wenn Windows sie als Laufwerk zeigt.

Was schon in der Mediathek ist, bleibt aus. Die App vergleicht dafür den Inhalt. Überschrieben wird nie etwas, und auf dem Stick bleibt alles liegen. Kopiert werden nur Bilder, die die App auch öffnet, also keine Videos, HEIC oder RAW.

## Suchen

Gesucht wird in Namen, Ordnern, Alben und im Datum, zum Beispiel „Dezember 2026“ oder „Samstag“. Mit „favoriten“ findest du deine Favoriten. Tippst du mehrere Wörter, müssen alle passen. Unter „Alle Alben“ sucht das Feld nur in den Namen der Alben.

Bilder von Immich findest du auch über den Ort und die Namen der Personen. Dazu fragt die App Immich nach dem Inhalt, zum Beispiel „Hund am Strand“. Das klappt, wenn dort die intelligente Suche eingeschaltet ist. Dein Suchtext geht dafür nur an deinen eigenen Server.

## Auswählen, Favoriten und Alben

Ein Klick öffnet ein Foto. Mit dem Kreis in der Ecke oder mit Strg und Klick wählst du es aus. Danach wählt jeder weitere Klick auch aus, bis du die Auswahl mit Esc aufhebst. Oben erscheinen „Favorit“, „Zum Album“ und „Löschen“, in einem Album auch „Aus Album“.

„Zum Album“ zeigt deine Alben in einer Liste. Sind es mehr, als hineinpassen, rollst du mit dem Mausrad, dem Balken oder den Pfeiltasten. Tippst du einen neuen Namen ein, entsteht ein Album. Alben von Immich stehen nicht in der Liste, dort ändert die App nichts.

Ein Foto kann in mehreren Alben liegen. Entfernst du ein Album, bleiben die Fotos darin in der Mediathek. Alben gibt es nur in der App, auf der Festplatte entstehen dafür keine Ordner.

## Ein Foto ansehen

Rechts neben dem Bild stehen Name, Aufnahmezeit, Maße, Größe und der Ordner. Mit dem Mausrad vergrößerst du bis auf das 16-Fache der Größe, die ins Fenster passt. Ein Doppelklick vergrößert auch, der nächste zeigt wieder das ganze Bild.

Übergibst du der App beim Start den Pfad eines Bildes aus einem anderen Ordner, zeigt sie es zusammen mit den Bildern daneben. Bearbeiten, Favoriten, Alben und Löschen gehen dort erst, wenn der Ordner zur Mediathek gehört.

## Bearbeiten

Beim Bearbeiten ziehst du die Ecken zum Zuschneiden und drehst in Vierteln. Drei Regler ändern Helligkeit, Kontrast und Farbe. Steht „Farbe“ ganz links, wird das Bild schwarz-weiß. „Zurücksetzen“ stellt alles auf das Original zurück. Was du geändert hast, gilt erst nach „Fertig“. „Abbrechen“ verwirft es.

**Die Originaldatei ändert sich dabei nie.** Die App merkt sich nur, was du eingestellt hast. Andere Programme sehen deshalb weiter das Original. Mit „Original zeigen“ vergleichst du beides.

„Als Kopie speichern“ schreibt die bearbeitete Fassung als neues JPEG neben das Original, zum Beispiel `Strand - bearbeitet.jpg`. Von den Aufnahmedaten übernimmt sie nur die Zeit. Ort und Kamera stehen nicht in der Kopie, und durchsichtige Stellen werden weiß.

## Löschen und zurückholen

Gelöschte Fotos kommen in den Papierkorb von Windows und stehen in der App unter „Zuletzt gelöscht“. Dort wählst du sie mit einem Klick aus und holst sie zurück oder löschst sie endgültig.

**Nach 30 Tagen löscht die App sie von selbst endgültig**, sobald sie das nächste Mal in deinen Ordnern nachsieht. Leerst du vorher den Papierkorb von Windows, sind sie endgültig weg. Hat ein Laufwerk keinen Papierkorb, löscht die App dort nichts und sagt das.

## Tasten

In der Zeitleiste:

| Taste | Was passiert |
| --- | --- |
| Pfeile, Pos1, Ende | durch die Fotos gehen |
| Bild auf, Bild ab | die Zeitleiste blättern |
| Eingabe | Foto öffnen |
| Leertaste | Foto auswählen |
| Strg+A | alle auswählen |
| Entf | löschen, mit Nachfrage |
| Strg+F | suchen |
| F5 | Ordner neu durchsehen |
| Tab, Umschalt+Tab | zum nächsten oder vorigen Knopf |
| Esc | Suche leeren, Auswahl aufheben, Dialog schließen |

Unter „Alle Alben“ gehen die Pfeile, Pos1 und Ende durch die Alben, Eingabe öffnet eins. Aus dem Suchfeld kommst du mit Pfeil nach unten dorthin.

Bei einem offenen Foto:

| Taste | Was passiert |
| --- | --- |
| Pfeil links, Bild auf | voriges Foto |
| Pfeil rechts, Bild ab, Leertaste | nächstes Foto |
| + und - | größer und kleiner |
| F | Favorit an oder aus |
| R | nach rechts drehen |
| Entf | löschen, mit Nachfrage |
| Esc | zurück, beim Bearbeiten abbrechen |

Beim Bearbeiten gelten davon nur R und Esc.

## Formate

| Format | Endungen | Was geht |
| --- | --- | --- |
| JPEG | `.jpg`, `.jpeg`, `.jpe`, `.jfif` | ansehen, bearbeiten, importieren |
| PNG | `.png` | ansehen, bearbeiten, importieren |
| WebP | `.webp` | ansehen, bearbeiten, importieren |
| AVIF | `.avif` | ansehen, bearbeiten, importieren |
| TIFF | `.tif`, `.tiff` | ansehen, bearbeiten, importieren |
| HEIC, GIF, BMP, JPEG XL, RAW | zum Beispiel `.heic`, `.gif`, `.dng` | wird nur gezählt |

Ein Bild darf höchstens 256 MB groß und je Seite 16.384 Punkte lang sein. Dazu gibt es ein paar Grenzen je Format:

- **JPEG:** Mit CMYK, also mit Druckfarben, geht es nicht.
- **WebP:** Von bewegten Bildern siehst du nur das erste.
- **AVIF:** HDR und besonders kräftige Farben können blass wirken, wenn der Datei ein Farbprofil fehlt. Bilder aus mehreren Ebenen gehen nicht.
- **TIFF:** Du siehst nur die erste Seite. Fax, CMYK, Kommazahlen, JPEG im TIFF und BigTIFF gehen nicht.

## Wo die Daten liegen

Deine Fotos bleiben in ihren Ordnern. Alles andere liegt unter `%LOCALAPPDATA%\NyuOS\Fotos`:

| Datei | Inhalt |
| --- | --- |
| `Mediathek 1.nyu`, `Mediathek 2.nyu` | Alben, Favoriten, Bearbeitungen und die Liste der Fotos, in zwei Ständen |
| `Vorschau` | kleine Vorschaubilder, die lassen sich neu erzeugen |
| `Immich` | nur mit verbundenem Immich: Liste, Vorschaubilder und zuletzt geöffnete Bilder vom Server, dazu Adresse und Schlüssel |

Im Ordner `Immich` sind Vorschaubilder und geöffnete Bilder auf je 500 MB begrenzt, das Älteste fliegt zuerst hinaus. Adresse und Schlüssel verschlüsselt Windows so, dass nur dein Benutzerkonto auf diesem PC sie lesen kann.

Sicherst du deine Fotos, sichere auch diesen Ordner. Sonst fehlen dir Alben, Favoriten und Bearbeitungen.
