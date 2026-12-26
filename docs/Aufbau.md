# Aufbau

Diese Seite ist für alle, die den Quelltext lesen oder ändern wollen. NyuPhotos ist in Rust geschrieben und besteht aus zwei eigenen Crates, so heißen in Rust die Pakete. Dazu kommen ein fremder Entpacker für AVIF und ein gemeinsamer Unterbau aus einem anderen Repo.

| Teil | Aufgabe |
| --- | --- |
| [`mediathek`](https://github.com/MinifyX/NyuPhotos/tree/main/mediathek) | alles, was kein Betriebssystem braucht: Verzeichnis, Zeitleiste, Bearbeitung, Zeichnen der Ansicht |
| [`fotos`](https://github.com/MinifyX/NyuPhotos/tree/main/fotos) | das Programm: Fenster, Dateien, Threads, Papierkorb |
| [`installer`](https://github.com/MinifyX/NyuPhotos/tree/main/installer) | Setup mit NSIS und seine Prüfung |
| [`fremd/heifer-av1-dec`](https://github.com/MinifyX/NyuPhotos/tree/main/fremd/heifer-av1-dec) | entpackt AV1, den Inhalt von AVIF. Der einzige Quelltext aus fremder Hand, siehe [Herkunft](https://github.com/MinifyX/NyuPhotos/blob/main/fremd/heifer-av1-dec/HERKUNFT.md) |
| [NyuKit](https://github.com/MinifyX/NyuKit) | gemeinsamer Unterbau der Apps |

## mediathek

Dieses Crate kennt weder Fenster noch Dateien. Es bekommt Eingaben, Zeit und Bilder herein und zeichnet die Ansicht in einen Speicher. Dadurch lässt es sich ohne Windows testen.

| Datei | Inhalt |
| --- | --- |
| `state.rs` | Zustand der Oberfläche, Maus und Tasten |
| `view.rs`, `paint.rs` | zeichnet die Ansicht und ihre Bausteine |
| `line.rs` | Gruppen und Reihen der Zeitleiste |
| `library.rs` | Fotos, Alben, Ordner und der Abgleich mit der Festplatte |
| `store.rs` | das Verzeichnis als Datei |
| `recipe.rs` | eine Bearbeitung als Rezept |
| `head.rs` | Maße, Aufnahmezeit und Farbprofil aus dem Anfang einer Datei |
| `avif.rs` | liest den Aufbau von AVIF-Dateien und setzt das Bild zusammen |
| `color.rs` | rechnet Farbprofile wie Display P3 nach sRGB um |
| `write.rs` | schreibt JPEG |
| `immich.rs` | Adresse, Schlüssel, alle erlaubten Anfragen an Immich und das Lesen der Antworten |
| `remote.rs` | was bei Immich liegt: Verzeichnis, Abgleich und das Erkennen gleicher Bilder |
| `connect.rs`, `people.rs`, `albums.rs` | die Fenster zum Verbinden und die Seiten „Personen“ und „Alle Alben“ |
| `json.rs`, `sha1.rs` | JSON lesen und Prüfsummen rechnen |
| `time.rs`, `field.rs` | Kalender und Textfeld |

`state.rs` führt nichts selbst aus. Soll etwas mit Dateien passieren, legt es einen Auftrag (`Job`) in eine Liste. `fotos` arbeitet sie ab und meldet das Ergebnis zurück.

## fotos

| Datei | Inhalt |
| --- | --- |
| `main.rs` | Start, Fenster, Nachrichten von Windows, Aufträge |
| `work.rs` | alles, was dauern kann, in eigenen Threads: Durchsehen, Vorschaubilder, Import, Kopien |
| `cell.rs` | der abgeschottete Prozess: entpackt Bilder und liest Maße und Aufnahmezeit |
| `remote.rs` | Immich in eigenen Threads: verbinden, abgleichen, suchen, Bilder holen und behalten |
| `net.rs` | die einzige Stelle mit Netz, über WinHTTP |
| `secret.rs` | Adresse und Schlüssel, verschlüsselt mit DPAPI |
| `late.rs` | lädt WinHTTP und DPAPI erst, wenn jemand sie braucht |
| `probe.rs` | prüft die Abschottung von innen, nur im Prüfbau |
| `build.rs` | erzeugt beim Bauen Symbol, Angaben zur Fassung und Manifest |

Das Programm benutzt weder die Standardbibliothek von Rust noch die Laufzeitbibliothek von C. Es ruft Windows direkt auf. Es läuft nur einmal: Ein zweiter Start holt das offene Fenster nach vorn und reicht den Pfad weiter.

### Vorschaubilder

Vor jedem Zeichnen sagt `state.rs`, welche Vorschaubilder fehlen, das dringendste zuerst: was zu sehen ist, von oben nach unten, dann eine Seite darunter und eine darüber. Diese Liste ersetzt die vorige. Was schon vorbeigerollt ist, hält deshalb nichts mehr auf.

In `work.rs` arbeiten zwei Gruppen von Threads daran:

- Die einen holen Fertiges aus dem Ordner `Vorschau`. Das dauert je Bild nur wenige Millisekunden.
- Die anderen lassen neue entstehen, jedes in einem eigenen Prozess. Ist für das Fenster nichts zu tun, füllt höchstens die Hälfte von ihnen den Vorrat für alle übrigen Fotos auf.

Jede Gruppe hat so viele Threads, wie der Prozessor Kerne hat, mindestens 2 und höchstens 8. Zusammen entstehen nie Bilder mit mehr als 200 Millionen Punkten gleichzeitig, sonst reicht der Speicher nicht. Ein noch größeres Bild entsteht allein.

Damit beim Rollen keine grauen Flächen aufblitzen, wartet das Zeichnen bis zu 50 Millisekunden auf Bilder, die schon im Vorrat liegen, beim Start bis zu 200. Auf neue wartet es nie. Kommen mehrere kurz nacheinander an, zeichnet das Fenster sie zusammen. Solange noch Maße gelesen werden, fehlen Fotos ohne bekannte Maße in der Zeitleiste, sonst würden die Reihen ständig umbrechen.

JPEG entpackt der Prozess für Vorschaubilder gleich verkleinert (`jpeg::read_at_least` in NyuKit). Das braucht nur etwa ein Viertel der Zeit.

Vorschaubilder von Immich holen höchstens vier weitere Threads. Sie nehmen denen für Fotos auf dem PC keinen Platz weg. Hängt der Server, warten nur sie.

### Dateien, die nur in der Cloud liegen

Gibt OneDrive den Platz einer Datei frei, steht sie weiter im Ordner. Wer sie liest, lädt sie herunter. Deshalb liest die App solche Dateien im Hintergrund nie, weder für Aufnahmedaten noch für Vorschaubilder oder die Suche nach gleichen Bildern:

- Beim Durchsehen nennt der Ordner die Merkmale jeder Datei. `is_elsewhere` erkennt daran, was nur in der Cloud liegt, und `Photo::away` merkt es sich bis zum nächsten Mal.
- Solche Fotos stehen mit dem Datum der Datei in der Zeitleiste. Ein vorhandenes Vorschaubild gilt weiter, sonst ist nur das Zeichen für ein Bild zu sehen.
- Jedes Lesen im Hintergrund geht durch `open_quiet` in `work.rs`. Das sieht direkt vorher noch einmal nach, denn Platz freigeben kann jemand jederzeit.
- Geladen wird, wenn jemand das Foto öffnet, eine Kopie speichert oder die Datei importiert. Beim Öffnen holt das Fensterprogramm den Inhalt in einem Thread, ohne ihn auszuwerten. Danach entstehen Vorschaubild und Aufnahmedaten. Blättert jemand weiter, bricht es ab.
- Beim Import vergleicht die App neue Bilder mit gleich großen aus der Mediathek. Liegen die nur in der Cloud, zählt statt des Inhalts die Zeit der letzten Änderung.

### Bilder in einem eigenen Prozess

Bilder kommen von überall her und können kaputt oder böswillig sein. Deshalb wertet das Fenster fremde Bilddateien nie selbst aus, auch nicht ihre Maße und die Aufnahmezeit. Dafür startet die App sich noch einmal:

- mit `/entpacken` für jedes Bild einzeln
- mit `/kopf` für Maße und Aufnahmezeit. Dieser Prozess liest bis zu 50 Dateien nacheinander, dann löst ihn ein neuer ab. Das Fenster schickt ihm nur die Bytes: meist die ersten 256 KB, bei WebP, AVIF und TIFF manchmal die ganze Datei bis 64 MB.

Beide sind gleich abgeschottet:

- Sie bekommen genau zwei Handles: eines zum Lesen und eines für die Antwort.
- Ihr Zugang verbietet nur noch. Benutzer und Gruppen erlauben nichts mehr, und jeder Zugriff müsste zusätzlich `S-1-0-0` („Niemand“) erlaubt sein. Das ist er nirgends. Der Prozess öffnet damit keine Datei, keinen Schlüssel der Registrierung und keinen anderen Prozess.
- Sie laufen auf der niedrigen Stufe von Windows, ohne Sonderrechte und in einem AppContainer ohne Fähigkeiten. Der sperrt auch das Netz, denn dort zählt der Zugang allein nicht.
- Sie entstehen gleich in einem Job. Er begrenzt Speicher und Zeit, verbietet weitere Prozesse und beendet sie zusammen mit der App.

Mit einem solchen Zugang ließe sich nicht einmal eine Bibliothek von Windows laden. Deshalb startet der Prozess angehalten, und sein erster Thread trägt beim Laden einen etwas stärkeren Zugang. Den legt er ab, bevor er das erste Byte einer Datei liest, prüft das Ergebnis und meldet sich erst dann bereit. Klappt etwas davon nicht, gibt es kein Bild. Einen schwächeren Ersatzweg gibt es nicht. Was der Prozess danach braucht, muss also schon beim Start geladen sein. Umgekehrt darf das Programm nur Bibliotheken fest einbinden, die Windows für alle Prozesse bereithält, sonst startet dieser nicht und kein Bild entsteht. Alles andere lädt `late.rs`, ein Test achtet darauf.

Stürzt er ab, hängt er oder antwortet er Unsinn, fehlt nur dieses eine Bild oder seine Angaben. Seine Antwort prüft die App, bevor sie sie benutzt. Im Fenster selbst werden nur die Vorschaubilder entpackt, die die App geschrieben hat.

## Die Dateien der Mediathek

Alles liegt unter `%LOCALAPPDATA%\NyuOS\Fotos`.

**`Mediathek 1.nyu` und `Mediathek 2.nyu`** enthalten dasselbe Verzeichnis in zwei Ständen. Geschrieben wird immer in die ältere Datei. Bricht das ab, stimmt deren Prüfsumme nicht, und die andere gilt weiter. Vorne stehen das Kennzeichen `NyuFotos`, die Nummer des Formats und ein Zähler. Danach kommen Ordner, Alben und Fotos, am Ende die Prüfsumme (CRC-32).

Sind beide Dateien unlesbar, benennt die App sie um und hängt `.kaputt` an. Ist das Format neuer als die App, startet sie nicht und lässt die Dateien in Ruhe. Änderst du den Aufbau, muss `VERSION` in [`store.rs`](https://github.com/MinifyX/NyuPhotos/blob/main/mediathek/src/store.rs) steigen.

**`Vorschau`** enthält je Foto eine Datei mit der Endung `.bild`: einen kurzen Kopf und ein JPEG mit höchstens 512 Punkten je Seite. Ändert sich das Original, entsteht die Vorschau neu.

**`Immich`** gibt es nur, solange ein Server verbunden ist:

| Datei | Inhalt |
| --- | --- |
| `Zugang.nyu` | Adresse und Schlüssel, mit DPAPI verschlüsselt |
| `Verzeichnis.nyu` | was der Server kennt, mit eigenem Kennzeichen, eigener Nummer des Formats und Prüfsumme |
| `Vorschau`, `Bilder` | Vorschaubilder und geöffnete Bilder, je höchstens 500 MB |

Dieses Verzeichnis steht getrennt vom eigenen. Geht dort etwas schief, trifft das nie Alben und Bearbeitungen, und die App holt es neu.

## Immich

Die App liest bei Immich nur. Alle Anfragen stehen in `Way` in [`immich.rs`](https://github.com/MinifyX/NyuPhotos/blob/main/mediathek/src/immich.rs): GET und die beiden Suchen, die Immich als POST anbietet. Der Test `only_reads` vergleicht sie mit einer festen Liste und prüft, dass nirgends sonst eine Anfrage entsteht.

| Weg unter `/api` | Recht | Wofür |
| --- | --- | --- |
| `GET /server/ping`, `/server/version`, `/server/features` | keins | Ist das Immich, welche Fassung, gibt es die Suche nach Inhalt? |
| `GET /api-keys/me` | keins | gilt der Schlüssel, welche Rechte fehlen? |
| `GET /timeline/buckets` | `asset.read` | hat sich die Anzahl geändert? |
| `POST /search/metadata`, `/search/smart` | `asset.read` | Bilder, Inhalt von Alben, Suche |
| `GET /albums` | `album.read` | Alben |
| `GET /people`, `/people/{id}/thumbnail` | `person.read` | Personen und Gesichter |
| `GET /assets/{id}/thumbnail` | `asset.view` | Vorschaubilder |
| `GET /assets/{id}/original` | `asset.download` | Originale |

Regeln dabei:

- Weiterleitungen nimmt die App nicht mit, sonst bekäme ein anderer Server den Schlüssel. Fehler im Zertifikat beenden die Anfrage.
- Verschlüsselt geht es über den Proxy, den Windows vorgibt. Unverschlüsselt immer geradewegs zum Server, sonst läse ein Proxy den Schlüssel mit.
- Jede Anfrage hat Zeitgrenzen. Kommen nach einer halben Minute im Schnitt weniger als 16 KB in der Sekunde an, bricht die App ab. Beim Trennen enden laufende Anfragen sofort. Dafür läuft WinHTTP asynchron.
- Was der Server schickt, gilt als feindlich. Größe, Tiefe und Anzahl sind begrenzt, Namen werden gesäubert. Dateien im Zwischenspeicher heißen nie so, wie der Server es will. Bilder entpackt nur der abgeschottete Prozess.
- Als gelöscht gilt ein Bild erst, wenn der Server seine ganze Zeitleiste genannt hat und es nicht dabei war.
- Gleiche Bilder erkennt die App an der SHA-1 des Inhalts. Sie rechnet sie nur für Dateien, deren Größe zu einem Bild bei Immich passt. Dateien, die nur in der Cloud liegen, lässt sie dabei aus, sonst lüde sie sie herunter.

Wie andere freie Programme Immich anbinden, stand Pate: [ImmichFrame](https://github.com/immichFrame/ImmichFrame) nennt für den Schlüssel nur die nötigen Rechte und verlangt die in Immich bearbeitete Fassung eines Bildes (`edited=true`). [Immich Kiosk](https://github.com/damongolding/immich-kiosk) bricht Abfragen mit Zeitgrenzen ab. Code stammt aus keinem davon.

## Bearbeitung als Rezept

Ein Rezept besteht aus Vierteldrehungen, Zuschnitt und drei Werten für Helligkeit, Kontrast und Farbe. Es steht beim Foto im Verzeichnis. Die App wendet es beim Anzeigen an und beim Speichern einer Kopie.

## NyuKit

NyuPhotos holt NyuKit über Git in einem festen Stand. Der Commit steht in der [`Cargo.toml`](https://github.com/MinifyX/NyuPhotos/blob/main/Cargo.toml).

| Crate | Wofür |
| --- | --- |
| `grafik` | Zeichnen, Schrift, JPEG und PNG lesen |
| `bilder` | WebP und TIFF lesen |
| `ordner` | Namen und Pfade, Sortierung, Aufnahmezeit, Entpacken von Deflate |
| `papierkorb` | der Papierkorb von Windows |
| `client`, `gui` | Aufrufe von Windows und Hilfen für Fenster |
| `nt`, `base`, `bridge` | Grundtypen und Bindeglieder zu Windows |

Änderungen am Unterbau gehören nicht hierher. Die Dateien in NyuKit kommen aus NyuOS und werden dort gepflegt.

## Setup

[`setup.nsi`](https://github.com/MinifyX/NyuPhotos/blob/main/installer/setup.nsi) beschreibt das Setup, [`probe.ps1`](https://github.com/MinifyX/NyuPhotos/blob/main/installer/probe.ps1) prüft es auf echtem Windows. Was es für Nutzer tut, steht unter [Installieren](Installieren.md).
