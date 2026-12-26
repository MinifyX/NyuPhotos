# Bauen und Testen

Du kannst das Setup unter Linux und unter Windows bauen. Den Linker, der das fertige Programm zusammensetzt, bringt Rust mit. Unter Linux brauchst du deshalb nichts von Microsoft. So baut auch der Ablauf auf GitHub.

Unter Windows läuft beim Bauen zusätzlich ein kleines Hilfsprogramm. Dafür braucht Rust die Build Tools von Visual Studio, auf die `rustup` beim Einrichten hinweist.

## Was du brauchst

- [Git](https://git-scm.com/)
- [Rust](https://rustup.rs/) über `rustup`
- [NSIS](https://nsis.sourceforge.io/) für das Setup, unter Debian und Ubuntu das Paket `nsis`
- beim ersten Bauen Internet, denn [NyuKit](https://github.com/MinifyX/NyuKit) wird automatisch geladen

## Bauen

```sh
git clone https://github.com/MinifyX/NyuPhotos
cd NyuPhotos
rustup target add x86_64-pc-windows-msvc
cargo build --locked --release -p fotos --target x86_64-pc-windows-msvc
```

Das Programm liegt danach unter `target/x86_64-pc-windows-msvc/release/fotos.exe`. Unter Windows kannst du es direkt starten. Es benutzt dann dieselbe Mediathek wie eine installierte Fassung.

Baue `fotos` immer mit `--target`. Die Einstellungen für den Linker stehen in [`.cargo/config.toml`](https://github.com/MinifyX/NyuPhotos/blob/main/.cargo/config.toml) und gelten nur für Windows.

## Setup bauen

```sh
makensis -DFASSUNG=0.1.0 installer/setup.nsi
```

Heraus kommt `ausgabe/NyuPhotos-Setup.exe`. Als `FASSUNG` nimmst du die `version` aus der [`Cargo.toml`](https://github.com/MinifyX/NyuPhotos/blob/main/Cargo.toml). Unter Windows findest du `makensis` im Ordner von NSIS, falls die Eingabezeile es nicht kennt.

## Testen

Die Tests laufen unter Linux:

```sh
cargo test --locked -p mediathek
```

Unter Windows sind sie nicht vorgesehen, denn die Einstellungen für den Linker lassen dort die Bibliotheken weg, die ein Testprogramm braucht. Alle Tests stecken in `mediathek`. Sie prüfen unter anderem:

- den Abgleich mit der Festplatte: verschobene, fehlende und geänderte Dateien
- beschädigte und abgeschnittene Verzeichnisse
- kaputte Bilddateien
- Zeitleiste, Kalender und Rezepte
- Klicks und Tasten auf der gezeichneten Ansicht

`fotos` hat keine eigenen Tests. Was du dort änderst, probierst du unter Windows aus.

## Abschottung prüfen

Bilder entpackt ein [abgeschotteter Prozess](Aufbau.md#bilder-in-einem-eigenen-prozess). Ob er wirklich nichts darf, zeigt unter Windows ein eigener Prüfbau. Die fertige App enthält davon nichts.

```sh
cargo build --locked --release -p fotos --features pruefbau --target x86_64-pc-windows-msvc
```

Sein `fotos.exe` kennt vier weitere Aufrufe. Die Pfade dürfen keine Leerzeichen enthalten:

| Aufruf | Was er macht | Ergebnis |
| --- | --- | --- |
| `/pruefe-zelle ORDNER` | versucht im abgeschotteten Prozess zu lesen, zu schreiben, ins Netz zu gehen und andere Prozesse zu öffnen. Nach dem Umschalten muss alles „verboten“ sein. | `zelle.txt` im Ordner |
| `/pruefe-koepfe ORDNER` | liest Maße und Aufnahmezeit aller Dateien | `koepfe.txt` daneben |
| `/pruefe-bilder ORDNER` | entpackt alle Dateien, klein und in voller Größe | `bilder.txt` daneben |
| `/pruefe-app BILDER ABLAGE` | öffnet das gewöhnliche Fenster mit diesen Ordnern statt „Bilder“ und `%LOCALAPPDATA%`. Die eigene Mediathek bleibt unberührt. | das Fenster |

Misslingt `/pruefe-zelle`, stehen in `zelle.txt` der Schritt, der Fehler von Windows und der Endcode des Prozesses. Bleibt er hängen, ist der letzte Versuch ohne Ergebnis die Stelle. Die Prüfung dauert etwa eine halbe Minute, weil der Versuch einer Verbindung vor dem Umschalten erst nach gut 20 Sekunden aufgibt.

Für `/pruefe-zelle` legst du in den Ordner eine Datei `geheim.txt` und einen Unterordner `niedrig`. Mit `icacls niedrig /setintegritylevel (OI)(CI)L` darf ihn auch die niedrige Stufe beschreiben. Für `/pruefe-koepfe` stellt eine Datei, die mit `PRUEFE ABSTURZ`, `PRUEFE HAENGEN`, `PRUEFE ENDE` oder `PRUEFE LUEGE` beginnt, den Prozess auf die Probe. Fehlen dürfen danach nur ihre eigenen Angaben.

## Ansicht ohne Windows zeichnen

Ein Beispiel zeichnet die Oberfläche in Bilddateien, ebenfalls unter Linux:

```sh
mkdir -p ZIEL
cargo run --locked -p mediathek --example ansicht -- BILDER ZIEL 150
```

In `BILDER` legst du 2 bis 17 JPEG und nichts anderes. Der Ordner `ZIEL` muss schon da sein und füllt sich mit Bildern im einfachen Format PPM. Die Zahl ist die Vergrößerung in Prozent und darf fehlen.

## Immich ohne Windows prüfen

Zwei weitere Beispiele laufen unter Linux:

```sh
cargo run --locked -p mediathek --example abgleich -- http://localhost:2283 DATEI-MIT-SCHLÜSSEL
cargo run --release --locked -p mediathek --example viele -- 50000 10000
```

`abgleich` liest einen Testserver ein und schreibt auf, was es findet. Es spricht nur unverschlüsselt, nimm es deshalb nur auf dem eigenen Rechner. `viele` misst die Oberfläche mit 50.000 erfundenen Bildern bei Immich und 10.000 auf dem PC.

## Setup prüfen

Unter Windows prüft ein Skript für PowerShell den ganzen Weg:

```powershell
./installer/probe.ps1 ausgabe/NyuPhotos-Setup.exe bild.png
```

Es installiert die App, startet sie, macht ein Bild vom Bildschirm, installiert noch einmal darüber und entfernt sie wieder. Hast du NyuPhotos selbst im Einsatz, ist es danach also deinstalliert. Nimm dafür besser eine virtuelle Maschine.

## Was auf GitHub läuft

| Ablauf | Wann | Was |
| --- | --- | --- |
| [Schutz](https://github.com/MinifyX/NyuPhotos/blob/main/.github/workflows/schutz.yml) | bei Pull Requests und Änderungen auf `main` | sucht nach Schlüsseln, Kennwörtern und Mailadressen |
| [Fassung](https://github.com/MinifyX/NyuPhotos/blob/main/.github/workflows/bauen.yml) | nur bei einer Marke wie `v0.1.0` | testet, baut, prüft das Setup und veröffentlicht |

Bei einem Pull Request laufen die Tests nicht von selbst. Starte sie deshalb vorher bei dir. Mehr zu beiden Abläufen steht unter [Mitmachen](Mitmachen.md).
