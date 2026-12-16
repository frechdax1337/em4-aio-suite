# EM4 Memory Patcher (Rust)

[English](README.md)

Saubere, schlanke Neuimplementierung von [annabelsandford/em4_mem_patch](https://github.com/annabelsandford/em4_mem_patch)
als einzelnes Kommandozeilenprogramm. Es hebt die 2-GB-Adressraumgrenze auf, die **Emergency 4**
(`em4.exe`, `Em4Deluxe.exe`) bei großen Karten und Mods mit „Out of Memory“ abstürzen lässt.

## Funktionsweise

Emergency 4 ist ein 32-Bit-Programm. Ohne das Flag `IMAGE_FILE_LARGE_ADDRESS_AWARE` im PE-Header
bekommt es von Windows 2 GB Adressraum, mit dem Flag bis zu 4 GB unter 64-Bit-Windows.
`em4p` setzt genau dieses eine Bit und berechnet die PE-Prüfsumme neu, falls die Datei eine hat.
Sonst wird nichts verändert (per Test Byte für Byte abgesichert).

- Vorher entsteht `<name>_backup.exe`; sie wird **nie überschrieben**.
- Schreiben ist atomar (Temp-Datei + Umbenennen).
- Mehrfaches Patchen ist harmlos; ungültige oder nicht-32-Bit-Dateien werden abgelehnt.
- `--dry-run` zeigt nur an, was passieren würde.

## Benutzung

```powershell
em4p detect                                     # Steam-Installationen finden
em4p info    "D:\Games\Emergency 4\em4.exe"     # Status anzeigen
em4p patch   "D:\Games\Emergency 4\em4.exe" "D:\Games\Emergency 4\Em4Deluxe.exe"
em4p restore "D:\Games\Emergency 4\em4.exe"     # Sicherung zurückspielen
em4p unpatch "D:\Games\Emergency 4\em4.exe"     # Flag direkt entfernen, ohne Sicherung
```

Mit `--lang de` bzw. `--lang en` wird die Sprache gewählt (Standard: `EM4P_LANG` / `LANG`).
Liegt das Spiel in `Program Files`, das Programm als Administrator starten und das Spiel beenden.

## Bauen

```powershell
cargo build --release      # target\release\em4p.exe
cargo test
```

## Unterschiede zum Original

- **Anderer Mechanismus:** `mempatch.c` schreibt „3 GB“ an einen festen Offset des Optional Headers.
  Bei PE32 ist `0x34` das reservierte Feld `Win32VersionValue`, kein Speicherlimit. Der dokumentierte
  Weg ist das Large-Address-Aware-Flag, und das setzt dieses Tool.
- **Keine GUI, keine mitgelieferten EXE-Dateien:** Die „Überarbeitung“ der Spiel-EXE
  (`em4.st`/`911.st`) sowie die Steam-/Versionsauswahl des Originals sind nicht enthalten, da dafür
  kein Quellcode im Original-Repo liegt. Dieses Tool patcht die eigene EXE direkt.

Dank für Idee und Originalwerkzeug an Sabrina Annabel Sandford.

## Lizenz

BSD 3-Clause wie das Original, siehe [LICENSE](LICENSE).
