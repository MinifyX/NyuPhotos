# Mitmachen

Pull Requests, also fertige Änderungen am Code, nimmt NyuPhotos noch nicht an. Ideen und Fehlerberichte helfen aber jetzt schon.

Der Code entsteht mit KI: Fast alles schreibt Claude. Mini entscheidet, was gebaut wird und wie es aussieht.

## Fehler und Ideen

Schreib an [ideas@nyuos.de](mailto:ideas@nyuos.de). Bei einem Fehler hilft:

- welche Fassung von Windows du hast
- aus welchem Stand du das Setup gebaut hast
- was du gemacht hast und was stattdessen passiert ist
- der Text der Meldung, falls es eine gab

Schick keine privaten Fotos und keine Dateien aus der Mediathek mit. Darin stehen Namen und Pfade deiner Bilder.

## Sicherheitslücken

Melde sie bitte nicht öffentlich, sondern an [security@nyuos.de](mailto:security@nyuos.de). Beschreibe, was betroffen ist und wie man es nachstellt.

## Eigene Änderungen

Du darfst das Repo kopieren und deine eigene Fassung bauen. Wie das geht, steht unter [Bauen und Testen](Bauen-und-Testen.md), der Überblick über den Code unter [Aufbau](Aufbau.md).

Diese Dinge gelten im Code überall:

- Die Originale bleiben unverändert. Eine Bearbeitung steht nur im Verzeichnis.
- Überschrieben wird nie ein fremdes Bild. Gibt es einen Namen schon, bekommt die neue Datei einen anderen.
- Eine fehlende Datei gilt nicht als gelöscht.
- Fremde Bilder wertet nur der abgeschottete Prozess dafür aus, nie das Fenster. Das gilt auch für Maße und Aufnahmezeit.
- Was ohne Windows geht, gehört nach `mediathek` und bekommt dort einen Test.

## Schutz-Prüfung

Bei jedem Pull Request und jeder Änderung auf `main` sucht ein Ablauf mit [gitleaks](https://github.com/gitleaks/gitleaks) nach Dingen, die nicht öffentlich werden dürfen: Schlüssel, Kennwörter und private Mailadressen. Er prüft den Inhalt neuer Commits, dazu Texte und Autoren.

Damit er bei dir nicht anschlägt:

- Nimm in Beispielen nur Adressen wie `name@example.com`.
- Trag in Git die `noreply`-Adresse von GitHub ein, nicht deine private. Du findest sie in deinen GitHub-Einstellungen unter „Emails“.

Der Ablauf nennt nur Ort und Art eines Fundes, nie den Wert. Ein gefundener Schlüssel gilt trotzdem als verbrannt. Zieh ihn zuerst zurück und erzeuge einen neuen, danach entfernst du ihn aus den Commits. Die Regeln stehen in [`.gitleaks.toml`](https://github.com/MinifyX/NyuPhotos/blob/main/.gitleaks.toml).

## Eine Fassung veröffentlichen

Das kann nur, wer in dieses Repo schreiben darf.

1. Setz die neue `version` in der [`Cargo.toml`](https://github.com/MinifyX/NyuPhotos/blob/main/Cargo.toml). Danach zieht `cargo check -p mediathek` ohne `--locked` die `Cargo.lock` nach.
2. Lass die Tests laufen und bring die Änderung auf `main`.
3. Setz eine Marke mit einem `v` davor und lade sie hoch, zum Beispiel `git tag v0.1.0` und `git push origin v0.1.0`.

Den Rest macht der Ablauf [Fassung](https://github.com/MinifyX/NyuPhotos/blob/main/.github/workflows/bauen.yml):

1. Er testet und baut das Setup. Passt die Marke nicht zur `version`, bricht er ab.
2. Er installiert, startet und entfernt die App auf echtem Windows.
3. Erst wenn das klappt, veröffentlicht er `NyuPhotos-Setup.exe` und `SHA256SUMS.txt` mit der Prüfsumme.

Unterschrieben wird das Setup dabei noch nicht.

## Lizenz

NyuPhotos steht unter der [GPL-3.0-or-later](https://github.com/MinifyX/NyuPhotos/blob/main/LICENSE). Du darfst die App nutzen, ändern und weitergeben. Gibst du eine geänderte Fassung oder eine eigene App daraus weiter, musst du auch deren Quelltext offenlegen.

NyuKit steht unter `GPL-2.0-or-later`. Der Entpacker für AVIF steht unter der MIT-Lizenz. Die mitgelieferten Schriften haben eine eigene Lizenz, die OFL. Ihre Texte liegen im Ordner [`installer`](https://github.com/MinifyX/NyuPhotos/tree/main/installer) und kommen mit auf den PC.
