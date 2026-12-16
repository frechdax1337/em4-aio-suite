# EM4 AIO Suite

[English](README.md)

Alles-in-einem-Werkzeug für **Emergency 4** (Steam, CD, Deluxe, 911: First Responders) mit schlichter
Windows-Oberfläche (Standard-Steuerelemente, ohne Styling) und Kommandozeilen-Variante. Alles in Rust,
zur Laufzeit wird nichts heruntergeladen.

| Funktion | Beschreibung |
|---|---|
| **Speicher-Patch** | Setzt das *Large-Address-Aware*-Flag: das 32-Bit-Spiel nutzt bis zu 4 statt 2 GB (gegen „Out of Memory“-Abstürze). **Nicht für die Steam-Exe** (Kopierschutz-Wrapper, siehe unten); dort wird abgelehnt. Prüfsumme bleibt gültig, vorher entsteht atomar eine nie überschriebene `<name>_backup.exe`; Wiederherstellen und Entfernen möglich. |
| **Widescreen-Fix** | Eigenes Plugin im Spielprozess: freie bzw. Desktop-Auflösung, Fenstermodus, korrektes FOV, Menü/HUD zentriert oder gestreckt inkl. passender Mausabbildung. Installation als `dinput8.dll` (lädt auch andere `scripts\*.asi`) oder als `scripts\em4-widescreen.asi` neben einem fremden ASI-Loader. Einstellungen in der Oberfläche. |
| **Mod-Verwaltung** | Mods aus `.zip` / `.7z` / `.rar` oder Ordner installieren (Layout automatisch erkannt, Zip-Slip-sicher, Rollback bei Fehlern), auflisten, entfernen, das Spiel mit `-mod` starten (bei der Steam-Version über `steam://run`, damit das Argument erhalten bleibt) und pro Mod eine Desktop-Verknüpfung anlegen (`.lnk`, unter Steam `.url`). |

## Benutzung

ZIP von den [Releases](https://github.com/frechdax1337/em4-aio-suite/releases) entpacken und
`em4-suite.exe` starten. Die Spiel-`.exe` wählen (oder *Erkennen* für Steam). Liegt das Spiel in
`Program Files`, hilft *Als Administrator neu starten*.

Kommandozeile: `em4-suite-cli.exe` (`--lang en|de`, `--game <exe oder Ordner>`), Beispiele siehe englisches README.

## Bauen

```powershell
rustup target add i686-pc-windows-msvc
cargo build --release --workspace
cargo test --workspace
```

## Ehrlicher Stand

- Alle Crates sind getestet. Erkennung und Patch-Plan des Widescreen-Plugins wurden gegen eine echte Steam-`Em4.exe`
  geprüft, das Plugin lief im Testordner (lädt, erkennt die Engine, setzt 26 Änderungen, das Spiel meldet die gewünschte
  Auflösung). **Bildausgabe, Menü-/HUD-Zentrierung und Mausposition auf Ultrawide muss ein Mensch mit dem Vollspiel prüfen.**
  Andere Exe-Versionen werden abgelehnt statt geraten.
- 7z/RAR laufen über das in Windows eingebaute `tar.exe`; getestet sind ZIP und defekte Archive.
- **Der Speicher-Patch funktioniert nicht mit der Steam-Exe.** Steam verpackt `Em4.exe` in einen Kopierschutz-Stub, der den Header
  prüft: jede Änderung, auch das Large-Address-Aware-Flag, beendet das Spiel sofort (geprüft: Exit-Code 51). Die Suite erkennt den
  Wrapper und patcht ihn nicht. Der Speicher-Patch ist für Exen ohne Steam-Wrapper gedacht (z. B. CD-Version).
  Das Widescreen-Plugin fasst die Exe nicht an und läuft auch mit der Steam-Version.
- Die Oberfläche wurde gestartet und angesehen, aber nicht jeder Knopf durchgeklickt.

## Danksagung

Idee und Original des Speicher-Patchers: [Sabrina Annabel Sandford](https://github.com/annabelsandford/em4_mem_patch).
Das Vorbild für den Widescreen-Fix ist [Simorss' Emergency 4 Widescreen Fix](https://github.com/Simorss/OldGamesFixes);
unser Plugin ist eine eigenständige Rust-Implementierung ohne fremden Code oder Binärdateien.

## Lizenz

BSD 3-Clause, siehe [LICENSE](LICENSE).
