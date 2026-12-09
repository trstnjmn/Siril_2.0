# Siril Guide

Ein geführter Astro-Stacking-Assistent in Rust. Er nimmt den Anwender Schritt für Schritt
durch den klassischen Siril-Workflow und zeigt bei jedem Schritt:

- **was** passiert,
- **warum** es wichtig ist,
- **was** dafür gebraucht wird,
- und **welcher exakte siril-cli-Befehl** im Hintergrund läuft.

Die Oberfläche läuft mit `egui`/`eframe` auf **Linux, Windows und macOS** aus demselben
Codebase. Die Bildverarbeitung selbst übernimmt `siril-cli` von [siril.org](https://siril.org/).

## Warum ein eigenes Frontend?

Siril ist ein sehr leistungsfähiges, aber komplexes Programm mit über 100 Befehlen.
Der Assistent übersetzt den bewährten Ablauf aus den offiziellen Skripten
(`scripts/OSC_Preprocessing.ssf`, `scripts/Mono_Preprocessing.ssf`) in eine geführte UI.
Der Anwender muss keine Befehle auswendig kennen – kann sie aber jederzeit einsehen
und lernt sie dabei nebenbei.

## Voraussetzungen

- Ein installiertes **Siril** mit `siril-cli` (ab 1.3.4 empfohlen, getestet gegen 1.4.x).
  - Linux: `sudo apt install siril`, Flatpak oder AppImage von siril.org
  - Windows: Installer von siril.org, meist `C:\Program Files\Siril\siril-cli.exe`
  - macOS: `.app` von siril.org oder `brew install siril`
- Rust (stable, Edition 2021) zum Bauen.

Falls `siril-cli` nicht automatisch gefunden wird, kann der Pfad in
**⚙ Projekt / Einstellungen** manuell gesetzt werden. Für einen ersten Eindruck gibt es
den **Demo-Modus** – dann werden nur die Befehle angezeigt und Schritte simuliert.

**Tipp für AppImage-Nutzer:** Das AppImage enthält `siril-cli`, aber `AppRun` muss
mit dem Argument `siril-cli` aufgerufen werden und benötigt `APPDIR`. Ein kleiner
Wrapper genügt:

```bash
#!/bin/bash
export APPDIR=/pfad/zu/squashfs-root
exec "$APPDIR/AppRun" siril-cli "$@"
```

Diesen Wrapper als `siril-cli`-Pfad in den Einstellungen eintragen. Das Extrahieren
geht mit `Siril-1.4.5-x86_64.AppImage --appimage-extract`.

## AppImage lokal bauen

```bash
cargo build --release
bash scripts/build-appimage.sh
```

Das Script lädt `appimagetool`, erstellt ein AppDir und schreibt die Datei nach
`binaries/siril-guide-linux-x86_64.AppImage`.

## Bauen und starten

```bash
cargo build --release
./target/release/siril-guide      # Linux / macOS
target\release\siril-guide.exe    # Windows
```

Hinweise je Plattform:

- **Linux:** benötigt einen C-Compiler/Linker (`build-essential`) und die üblichen
  X11-/Wayland-Laufzeitbibliotheken.
- **Windows:** MSVC-Build-Tools oder GNU-Toolchain; `cargo build --release` reicht.
- **macOS:** Xcode Command Line Tools (`xcode-select --install`).

## Workflow

Der Assistent erwartet einen Projektordner mit dieser Struktur:

```
Projekt/
├── biases/    Bias-Aufnahmen (optional)
├── flats/     Flat-Aufnahmen (optional)
├── darks/     Dark-Aufnahmen (optional)
├── lights/    Light-Aufnahmen ( erforderlich )
├── process/   wird automatisch angelegt
└── masters/   wird automatisch angelegt
```

Fehlende Kalibrier-Serien werden automatisch erkannt und die entsprechenden Schritte
können übersprungen werden. Die erzeugten Befehle passen sich daran an.

| Schritt | Befehl (Kern) |
|---|---|
| Bilder vorbereiten | `convert <base> -out=../process` |
| Master-Bias | `stack bias rej 3 3 -nonorm -out=../masters/bias_stacked` |
| Master-Flat | `calibrate flat -bias=...`, `stack pp_flat ... -norm=mul` |
| Master-Dark | `stack dark rej 3 3 -nonorm -out=../masters/dark_stacked` |
| Lights kalibrieren | `calibrate light -dark=... -flat=... [-cfa -equalize_cfa -debayer]` |
| Registrieren | `register pp_light` |
| Stapeln | `stack r_pp_light rej 3 3 -norm=addscale -output_norm -32b -out=result` |
| Fertigstellen | `mirrorx -bottomup`, `autostretch -linked`, `save ../<Name>_final` |

Bei Farbkameras werden die CFA-Flags automatisch gesetzt, bei Monokameras nicht.

## Features

- **Ein-Klick-Workflow als Standard:** „⚡ Alles mit einem Klick" führt alle acht
  Schritte automatisch nacheinander aus; Einzelschritte bleiben optional
- Schritt-für-Schritt-Assistent mit Statusleiste und Fortschrittsanzeige
- Vollbild-Ergebnisansicht mit PNG-Download und einstellbaren Stretch-/RGB-Parametern
  inklusive „Zurücksetzen"
- Verständliche Erklärungen und Troubleshooting-Hinweise je Schritt
- Jederzeit sichtbarer, exakter Siril-Befehl (Transparenz statt Blackbox)
- Live-Ausgabe von `siril-cli` inkl. Abbrechen-Funktion
- Automatische Erkennung vorhandener Bildserien und Kamera-Typ
- **Klares Design:** neutraler, kontrastreicher Hintergrund (hell als Standard),
  dezente Astro-Akzente in Violett/Cyan, oben rechts explizit zwischen **Hell/Dunkel** umschaltbar
- **Deutsch / Englisch:** Sprachwechsel oben rechts (DE ⇄ EN), inklusive aller
  Schritt-Erklärungen; Auswahl wird gespeichert
- **Integrierter Installations-Guide:** erkennt Linux, Windows oder macOS und zeigt
  die passenden Download-Links und Paketmanager-Befehle für Siril 1.4.5
- **Update-Prüfung:** prüft beim Start automatisch GitHub-Releases (abschaltbar in
  Einstellungen → Updates); bei neuer Version erscheint ein Button „Jetzt installieren".
  Download und Installation laufen über einen kleinen Helper.
- **Auto-Erkennung von siril-cli:** sucht PATH, typische Installationsorte und
  AppImages; ein AppImage-Pfad im Feld `siril-cli` wird automatisch extrahiert
- Integrierter Ordnerwähler (plattformunabhängig, ohne zusätzliche GUI-Abhängigkeit)
- Optionale **Rauschreduktion** im letzten Schritt (Siril NL-Bayes, `-mod=0.85`)
- Vorschau des FITS-Ergebnisses (BITPIX 16/-32/-64, Graustufen/RGB)
- Download als PNG, JPEG oder **16-Bit-TIFF** (für Lightroom/Photoshop)
- Projektstand wird als `siril-guide.json` im Projektordner gespeichert
- Einstellungen unter `~/.siril-guide/config.json` (bzw. `%USERPROFILE%` auf Windows)

## CI und fertige Binaries

.github/workflows/build.yml` baut bei jedem Push und Pull Request zwei Artefakte:

- `siril-guide-linux-x86_64`
- `siril-guide-linux-x86_64.AppImage` (portabel, kein Install nötig)
- `siril-guide-windows-x86_64.exe`

Beim Push eines `v*`-Tags werden diese Dateien automatisch als GitHub-Release
veröffentlicht – dort kannst du auch die Windows-Binary herunterladen:

**Downloads:** [GitHub Releases](https://github.com/trstnjmn/Siril_2.0/releases/latest)

Die Linux-Dateien liegen zusätzlich direkt hier im Repo:

- [`binaries/siril-guide-linux-x86_64`](binaries/siril-guide-linux-x86_64) – einfaches Binary
- [`binaries/siril-guide-linux-x86_64.AppImage`](binaries/siril-guide-linux-x86_64.AppImage) – portables AppImage

Beide sind ausführbar (`chmod +x` nach dem Download nicht nötig). Für das AppImage
wird FUSE benötigt; alternativ funktioniert immer `./SirilGuide.AppImage --appimage-extract`.

Die Update-Prüfung ist bereits auf `trstnjmn/Siril_2.0` voreingestellt;
bei Bedarf kann im Feld **Updates** ein anderes `owner/repo` eingetragen werden.

## Tests

```bash
cargo test
```

Die Tests prüfen die generierten Befehle gegen die offiziellen Beispiel-Skripte sowie
den FITS-Vorschau-Leser mit einer synthetischen Testdatei.

## Aktueller Stand / Grenzen

MVP mit dem kompletten Basis-Stacking-Workflow. Noch nicht enthalten:

- die übrigen ~90 Siril-Befehle und Spezialwerkzeuge (Photometrie, Drizzle, usw.)
- vollständige FITS-Vielfalt in der Vorschau (nur gängige Formate)
- durchsuchbare Befehlsreferenz und Script-Editor
- Installer-Pakete (AppImage, NSIS, `.app`)

Die Generierung der Befehle orientiert sich eng an den offiziellen Skripten von Siril 1.4.
Bei newer Siril-Versionen sollte die Befehlssyntax geprüft werden.
