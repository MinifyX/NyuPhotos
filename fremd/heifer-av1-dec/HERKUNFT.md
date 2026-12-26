# Herkunft von heifer-av1-dec

AV1-Decoder für AVIF-Bilder, in Rust und ohne `unsafe`.

- **Quelle:** <https://crates.io/crates/heifer-av1-dec/1.10.0>, entwickelt in <https://github.com/HarpeLm/Heifer>, Stand
  `7f4a48650ce0cdcfee7292bff5a6c66964319856` (`crates/heifer-av1-dec`)
- **Fassung:** 1.10.0
- **Prüfsumme des Pakets (SHA-256):** `e6f19059bdd48324c63106267ed821d236c7c7d0414b852a7095d31978336760`
- **Lizenz:** MIT oder Apache-2.0. Hier gilt MIT, der Text steht daneben in `LICENSE-MIT` und fürs Setup noch einmal in
  `installer/MIT-heifer-av1-dec.txt`.

## Was geändert ist

Der erste Commit enthält das Paket unverändert, jede Änderung steht danach in einem eigenen: `git log -- fremd/heifer-av1-dec`.

- Es lässt sich ohne Standardbibliothek übersetzen. Dann fehlen nur die Threads, und die Filter laufen der Reihe nach.
- Bilder mit dem Fehler unten lehnt es ab.
- Diese Datei ist dazugekommen.

## Bekannter Fehler

AV1 kann ein Bild schmaler speichern und beim Entpacken wieder verbreitern (Superres). Schmaler als 16 Bildpunkte darf es dabei nicht
werden, außer das Bild ist selbst schmaler. Diese Untergrenze fehlt in `FrameHeader::parse`, das Bild käme mit falschen Bildpunkten
heraus. Aufgefallen ist das im Vergleich mit dav1d an Bildern, die 15 bis 17 Bildpunkte breit sind, libaom gibt dav1d recht. Statt
falscher Bildpunkte kommt jetzt ein Fehler, gerechnet wird weiter wie im Original. Gemeldet ist der Fehler dort noch nicht.

## Prüfung der Herkunft

Stand 26. Dezember 2026. Die Tabellen sind aus der AV1-Spezifikation erzeugt. Übernommene Stellen aus dav1d, rav1d, libaom oder
libgav1 haben wir nicht gefunden.

Ein Rest bleibt unsicher: Die rund 26.000 Zeilen sind in etwa einem Monat entstanden und vermutlich großteils maschinell geschrieben.
Ganz ausschließen lässt sich eine Übernahme deshalb nicht.
