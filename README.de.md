<img src="assets/logo.png" width="96" align="right" alt="EM4 AIO Suite Logo">

# EM4 AIO Suite

Speicher-Patch, Widescreen-Fix und Mod-Verwaltung für **Emergency 4**: eine kleine Windows-App, zur Laufzeit wird nichts heruntergeladen.

[Download](https://github.com/frechdax1337/em4-aio-suite/releases) · [English](README.md)

<table>
  <tr>
    <td><img src="docs/screenshots/memory-de.png" alt="Speicher-Patch"></td>
    <td><img src="docs/screenshots/widescreen-de.png" alt="Widescreen-Fix"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/mods-de.png" alt="Mod-Verwaltung"></td>
    <td><img src="docs/screenshots/setup-de.png" alt="Einrichtung"></td>
  </tr>
</table>

## Was es kann

- **Speicher-Patch**: das 32-Bit-Spiel nutzt bis zu 4 statt 2 GB (gegen „Out of Memory“-Abstürze). Vorher entsteht eine Sicherung.
- **Widescreen-Fix**: freie oder Desktop-Auflösung, Fenstermodus, korrektes Sichtfeld, zentriertes Menü und HUD.
- **Mod-Verwaltung**: Mods aus `.zip` / `.7z` / `.rar` oder Ordner installieren, Spiel mit Mod starten, Desktop-Verknüpfung pro Mod.
- **Updates**: die App prüft die GitHub-Releases und aktualisiert sich selbst (SHA-256 geprüft).

## Installation

`em4-aio-suite-<Version>-setup.exe` von den [Releases](https://github.com/frechdax1337/em4-aio-suite/releases) laden und starten.
Keine Administratorrechte nötig; es legt einen Startmenü-Eintrag an und lässt sich unter *Installierte Apps* deinstallieren.
Die ZIP daneben ist eine portable Kopie.

Suite starten und die Spiel-`.exe` wählen (oder *Erkennen* für Steam).

## Gut zu wissen

- **Der Speicher-Patch funktioniert nicht mit der Steam-Exe.** Der Steam-Kopierschutz beendet das Spiel nach jeder Änderung an der Datei,
  deshalb lehnt die Suite das dort ab. Widescreen-Fix und Mod-Verwaltung laufen auch mit Steam.
- Beta: der Widescreen-Fix lädt und patcht das Spiel, wie Menü und HUD auf Ultrawide-Bildschirmen aussehen, ist aber noch nicht geprüft.
  Rückmeldungen sind willkommen: [Issue öffnen](https://github.com/frechdax1337/em4-aio-suite/issues).
- Die Programme sind nicht signiert, Windows SmartScreen kann beim Start des Setups warnen.

Eine Kommandozeilen-Variante (`em4-suite-cli`), Bauanleitung und technische Hinweise stehen in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) (englisch).

## Danksagung

Idee und Original des Speicher-Patchers: [Sabrina Annabel Sandford](https://github.com/annabelsandford/em4_mem_patch).
Der Widescreen-Fix folgt dem Vorbild von [Simorss' Emergency 4 Widescreen Fix](https://github.com/Simorss/OldGamesFixes);
das Plugin hier ist eine eigenständige Rust-Implementierung ohne fremden Code.

BSD 3-Clause, siehe [LICENSE](LICENSE).
