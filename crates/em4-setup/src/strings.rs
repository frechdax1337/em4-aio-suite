//! Texts of the setup (English and German).

use em4_core::Lang;

macro_rules! strings {
    ($($key:ident => $en:literal, $de:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key { $($key),* }

        impl Key {
            #[cfg(test)]
            pub const ALL: &'static [Key] = &[$(Key::$key),*];

            const fn texts(self) -> (&'static str, &'static str) {
                match self { $(Key::$key => ($en, $de)),* }
            }
        }
    };
}

strings! {
    WindowTitle => "EM4 AIO Suite Setup", "EM4 AIO Suite Einrichtung";
    Product => "EM4 AIO Suite", "EM4 AIO Suite";
    VersionLine => "Version {}", "Version {}";
    Intro => "Memory patch, widescreen fix and mod manager for Emergency 4.", "Speicher-Patch, Widescreen-Fix und Mod-Verwaltung für Emergency 4.";
    FolderLabel => "Install folder:", "Installationsordner:";
    Browse => "Browse...", "Durchsuchen...";
    PickFolderTitle => "Choose the install folder", "Installationsordner wählen";
    DesktopShortcut => "Create a Desktop shortcut", "Verknüpfung auf dem Desktop anlegen";
    StartAfter => "Start the suite when finished", "Suite nach der Installation starten";
    StartMenuNote => "A shortcut is added to the Start menu. No administrator rights needed.", "Eine Verknüpfung wird im Startmenü angelegt. Keine Administratorrechte nötig.";
    Install => "Install", "Installieren";
    Update => "Update", "Aktualisieren";
    Cancel => "Cancel", "Abbrechen";
    Finish => "Finish", "Fertig";
    Installing => "Installing...", "Installiere...";
    Done => "Installed to {}.", "Installiert nach {}.";
    DoneWithWarnings => "Installed, but:\n{}", "Installiert, aber:\n{}";
    BadFolder => "Please enter a full folder path, for example C:\\Users\\you\\Apps\\EM4.", "Bitte einen vollständigen Ordnerpfad angeben, zum Beispiel C:\\Benutzer\\du\\Apps\\EM4.";
    InstallFailed => "Installation failed: {}", "Installation fehlgeschlagen: {}";
    UpdateFailed => "The update failed: {}", "Das Update ist fehlgeschlagen: {}";
    AccessDenied => "Access denied. Choose a folder you may write to, for example one inside your user profile.", "Zugriff verweigert. Bitte einen Ordner wählen, in den du schreiben darfst, zum Beispiel im Benutzerprofil.";
    NoPayload => "This setup does not contain the program files. Please download the setup from the GitHub release page.", "Dieses Setup enthält die Programmdateien nicht. Bitte das Setup von der GitHub-Release-Seite herunterladen.";
    PayloadCorrupt => "The setup file is damaged ({}). Please download it again.", "Die Setup-Datei ist beschädigt ({}). Bitte erneut herunterladen.";
    ConfirmUninstall => "Remove the EM4 AIO Suite from {}?\n\nYour settings, your games and the mods you installed are not touched.", "EM4 AIO Suite aus {} entfernen?\n\nEinstellungen, Spiele und installierte Mods bleiben unberührt.";
    Uninstalled => "The EM4 AIO Suite was removed.", "Die EM4 AIO Suite wurde entfernt.";
    UninstallIncomplete => "Some files could not be removed. Is the suite still running?\n\n{}\n\nClose it and uninstall again from Windows' installed apps.", "Einige Dateien konnten nicht entfernt werden. Läuft die Suite noch?\n\n{}\n\nSchließen und erneut über die Windows-App-Liste deinstallieren.";
    NotInstalled => "The EM4 AIO Suite is not installed for this user.", "Die EM4 AIO Suite ist für diesen Benutzer nicht installiert.";
    BadOption => "Unknown or incomplete command line: {}", "Unbekannte oder unvollständige Befehlszeile: {}";
}

/// The text for `key`.
pub fn tr(lang: Lang, key: Key) -> &'static str {
    let (en, de) = key.texts();
    match lang {
        Lang::En => en,
        Lang::De => de,
    }
}

/// The text for `key` with `{}` replaced by `arg`.
pub fn tr1(lang: Lang, key: Key, arg: &str) -> String {
    tr(lang, key).replacen("{}", arg, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_exists_in_both_languages() {
        for &key in Key::ALL {
            let (en, de) = key.texts();
            assert!(!en.is_empty() && !de.is_empty(), "{key:?}");
            assert_eq!(
                en.matches("{}").count(),
                de.matches("{}").count(),
                "{key:?}"
            );
        }
    }

    #[test]
    fn placeholder_is_filled() {
        assert_eq!(tr1(Lang::En, Key::VersionLine, "1.2"), "Version 1.2");
    }
}
