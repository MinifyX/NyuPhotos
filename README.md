# NyuPhotos

Eine App von [NyuOS](https://nyuos.de/), auch einzeln für Windows 10 und 11. Kostenlos, ohne Konto bei uns und ohne Tracking. Öffnet JPEG, PNG, WebP, AVIF und TIFF und zeigt auf Wunsch auch die Bilder von deinem [Immich](https://immich.app/)-Server.

**[Zur Doku im Wiki](https://github.com/MinifyX/NyuPhotos/wiki):** installieren, benutzen, Fragen und der Aufbau des Codes. Geändert wird sie in [`docs`](docs/Home.md).

> **Noch ganz am Anfang.** Die Windows-Fassung ist kaum getestet.

## Installieren

`NyuPhotos-Setup.exe` von der [Seite mit den Fassungen](../../releases) laden und starten, sobald es dort eine gibt. Bis dahin hilft nur selbst bauen. Administratorrechte sind nicht nötig. Windows warnt, solange das Setup nicht unterschrieben ist. `SHA256SUMS.txt` nennt die Prüfsumme.

Entfernen geht in den Einstellungen von Windows unter „Installierte Apps“. Eigene Dateien und die Daten der App bleiben dabei liegen.

## Selbst bauen

Gebraucht werden Rust und [NSIS](https://nsis.sourceforge.io/), unter Windows wie unter Linux:

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release -p fotos --target x86_64-pc-windows-msvc
makensis -DFASSUNG=0.1.0 installer/setup.nsi
```

Das Setup liegt danach in `ausgabe`. Der gemeinsame Unterbau kommt aus [NyuKit](https://github.com/MinifyX/NyuKit). AVIF entpackt [heifer-av1-dec](fremd/heifer-av1-dec/HERKUNFT.md), der einzige Quelltext aus fremder Hand.

## Mitmachen

Pull Requests nehme ich noch nicht an. Ideen und Fehler gerne an [ideas@nyuos.de](mailto:ideas@nyuos.de), Sicherheitslücken bitte nicht öffentlich, sondern an [security@nyuos.de](mailto:security@nyuos.de). Der Code entsteht mit KI: Fast alles schreibt Claude, ich entscheide, was gebaut wird und wie es aussieht.

Lizenz: `GPL-3.0-or-later`. Jeder darf die App nutzen, ändern und weitergeben. Wer eine geänderte Fassung oder eine eigene App daraus weitergibt, muss auch deren Quelltext offenlegen.
