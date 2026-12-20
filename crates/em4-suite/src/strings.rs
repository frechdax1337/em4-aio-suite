//! All user-facing texts of the suite (English and German) in one table.
//!
//! Texts may contain `{}` placeholders; fill them with [`tr_args`].

use em4_core::Lang;

macro_rules! strings {
    ($($key:ident => $en:literal, $de:literal;)*) => {
        /// Identifies one translatable text.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key { $($key),* }

        impl Key {
            /// Every key, for completeness checks.
            pub const ALL: &'static [Key] = &[$(Key::$key),*];

            const fn texts(self) -> (&'static str, &'static str) {
                match self { $(Key::$key => ($en, $de)),* }
            }
        }
    };
}

strings! {
    // General
    AppTitle => "EM4 AIO Suite", "EM4 AIO Suite";
    Browse => "Browse...", "Durchsuchen...";
    Detect => "Detect", "Erkennen";
    RestartAdmin => "Restart as administrator", "Als Administrator neu starten";
    AdminHint => "Access was denied. Close the game and restart the suite as administrator (button \"Restart as administrator\").", "Zugriff verweigert. Spiel schließen und die Suite als Administrator neu starten (Schaltfläche \"Als Administrator neu starten\").";
    AdminRestartFailed => "Could not restart as administrator: {}", "Neustart als Administrator fehlgeschlagen: {}";
    ErrorPrefix => "ERROR: ", "FEHLER: ";
    WarningPrefix => "Warning: ", "Warnung: ";
    InternalError => "internal error in background task", "Interner Fehler in der Hintergrundaufgabe";
    NoGame => "No game selected. Use Browse or Detect first.", "Kein Spiel ausgewählt. Zuerst Durchsuchen oder Erkennen verwenden.";
    NoGameFolder => "No game selected.", "Kein Spiel ausgewählt.";
    DetectNone => "No Steam installation of Emergency 4 found. Use Browse to select em4.exe.", "Keine Steam-Installation von Emergency 4 gefunden. Mit Durchsuchen die em4.exe wählen.";
    DetectSeveral => "{} installations found; choose one in the list.", "{} Installationen gefunden; bitte eine in der Liste wählen.";
    GameSelected => "Game folder: {}", "Spielordner: {}";
    PickExeTitle => "Select the game executable", "Spiel-Programmdatei wählen";
    ExeFilter => "Executables(*.exe)|All files(*.*)", "Programme(*.exe)|Alle Dateien(*.*)";
    Yes => "yes", "ja";
    No => "no", "nein";
    Done => "Done.", "Fertig.";
    QuitBusy => "A task is still running. Quit anyway?", "Es läuft noch eine Aufgabe. Trotzdem beenden?";
    Busy => "Another task is still running.", "Es läuft noch eine andere Aufgabe.";
    TabPatches => "Patches", "Patches";
    TabMemory => "Memory patch", "Speicher-Patch";
    TabWidescreen => "Widescreen fix", "Widescreen-Fix";
    MemInfo => "Lets the 32-bit game use 4 GB of memory instead of 2 GB. Needed only once.", "Das 32-Bit-Spiel nutzt 4 statt 2 GB Arbeitsspeicher. Nur einmal nötig.";
    WsInfo => "Resolution, windowed mode and field of view. Set it up once.", "Auflösung, Fenstermodus und Sichtfeld. Einmal einrichten.";
    HeaderNoGame => "No game selected", "Kein Spiel ausgewählt";
    TabMods => "Mods", "Mods";
    CtxMemory => "Memory patch", "Speicher-Patch";
    CtxWidescreen => "Widescreen fix", "Widescreen-Fix";
    CtxMods => "Mods", "Mods";

    // Update
    TabUpdate => "Update", "Update";
    UpdVersion => "Installed version: {} ({})", "Installierte Version: {} ({})";
    UpdInstalledMode => "installed with the setup", "mit dem Setup installiert";
    UpdPortableMode => "portable copy", "portable Kopie";
    UpdCheckNow => "Check now", "Jetzt prüfen";
    UpdInstallNow => "Download and install", "Herunterladen und installieren";
    UpdOpenPage => "Open download page", "Download-Seite öffnen";
    UpdAuto => "Check for updates when the program starts (once a day)", "Beim Start nach Updates suchen (einmal am Tag)";
    UpdChecking => "Checking for updates...", "Suche nach Updates...";
    UpdUpToDate => "You have the latest version ({}).", "Du hast die neueste Version ({}).";
    UpdAvailable => "Version {} is available (you have {}).", "Version {} ist verfügbar (du hast {}).";
    UpdPrerelease => "This is a pre-release.", "Das ist eine Vorabversion.";
    UpdNotes => "Release notes:", "Versionshinweise:";
    UpdCheckFailed => "Update check failed: {}", "Update-Suche fehlgeschlagen: {}";
    UpdAsk => "Version {} of the EM4 AIO Suite is available (you have {}).\n\nDownload and install it now? The suite restarts afterwards.", "Version {} der EM4 AIO Suite ist verfügbar (du hast {}).\n\nJetzt herunterladen und installieren? Die Suite startet danach neu.";
    UpdAskPortable => "Version {} is available (you have {}).\n\nThis copy was not installed with the setup and cannot update itself. Open the download page?", "Version {} ist verfügbar (du hast {}).\n\nDiese Kopie wurde nicht mit dem Setup installiert und kann sich nicht selbst aktualisieren. Download-Seite öffnen?";
    UpdDownloading => "Downloading {} ...", "Lade {} herunter ...";
    UpdProgress => "  {} %", "  {} %";
    UpdVerified => "Download verified (SHA-256). The installer starts now; the suite closes and restarts by itself.", "Download geprüft (SHA-256). Das Setup startet jetzt; die Suite schließt sich und startet von selbst neu.";
    UpdVerifiedCli => "Download verified (SHA-256). The installer starts now and replaces the files as soon as this program has exited.", "Download geprüft (SHA-256). Das Setup startet jetzt und ersetzt die Dateien, sobald dieses Programm beendet ist.";
    UpdDownloadFailed => "Download failed: {}", "Download fehlgeschlagen: {}";
    UpdNoInstaller => "This release has no installer. Opening the download page instead.", "Dieses Release enthält kein Setup. Die Download-Seite wird geöffnet.";
    UpdStartFailed => "Could not start the installer: {}", "Das Setup konnte nicht gestartet werden: {}";
    UpdPageFailed => "Could not open the page: {}", "Die Seite konnte nicht geöffnet werden: {}";
    UpdPortableHint => "This copy was not installed with the setup, so it cannot update itself. Install it with the setup from the release page to get one-click updates.", "Diese Kopie wurde nicht mit dem Setup installiert und kann sich nicht selbst aktualisieren. Mit dem Setup von der Release-Seite installieren, dann geht das Update mit einem Klick.";
    UpdRateLimited => "GitHub allows only a few anonymous requests per hour. Try again later.", "GitHub erlaubt nur wenige anonyme Anfragen pro Stunde. Später erneut versuchen.";
    UpdErrChecksum => "The download is damaged (checksum mismatch) and was discarded.", "Der Download ist beschädigt (Prüfsumme stimmt nicht) und wurde verworfen.";
    UpdErrNoChecksum => "The release has no checksum for the installer, so nothing was downloaded.", "Das Release enthält keine Prüfsumme für das Setup, deshalb wurde nichts geladen.";

    // Workshop (developer tools on the devkit plugin)
    TabWorkshop => "Workshop", "Werkstatt";
    WkMod => "Mod:", "Mod:";
    WkBaseGame => "(base game)", "(Basisspiel)";
    WkDevMode => "Developer mode", "Entwicklermodus";
    WkWindowed => "In a window", "Im Fenster";
    WkPlay => "Play with devkit", "Spielen mit Devkit";
    WkDisconnect => "Disconnect", "Trennen";
    WkTabLive => "Errors and log", "Fehler und Log";
    WkTabConsole => "Console", "Konsole";
    WkTabObjects => "Objects", "Objekte";
    WkTabRuns => "Test runs", "Testläufe";
    WkPluginOn => "Developer mode on", "Entwicklermodus an";
    WkPluginOff => "Developer mode off", "Entwicklermodus aus";
    WkLoaderSuite => "loader: widescreen fix", "Lader: Widescreen-Fix";
    WkLoaderOther => "loader: another ASI loader (not checked)", "Lader: anderer ASI-Lader (nicht geprüft)";
    WkLoaderMissing => "no ASI loader: install the widescreen fix (Patches)", "kein ASI-Lader: Widescreen-Fix installieren (Patches)";
    WkNotConnected => "not connected", "nicht verbunden";
    WkGameRunning => "The game is running. Close it first.", "Das Spiel läuft. Bitte zuerst beenden.";
    WkPluginInstalled => "Developer mode on: devkit plugin installed ({}). It stays inactive when the game is started the normal way.", "Entwicklermodus an: Devkit-Plugin installiert ({}). Bei einem normalen Spielstart bleibt es inaktiv.";
    WkNeedsLoader => "The plugin needs an ASI loader: install the widescreen fix (tab Patches).", "Das Plugin braucht einen ASI-Lader: den Widescreen-Fix installieren (Tab Patches).";
    WkPluginInstallFailed => "Could not install the devkit plugin: {}", "Devkit-Plugin konnte nicht installiert werden: {}";
    WkPluginRemoved => "Developer mode off: devkit plugin removed.", "Entwicklermodus aus: Devkit-Plugin entfernt.";
    WkPluginWasOff => "Developer mode was already off.", "Der Entwicklermodus war schon aus.";
    WkPluginRemoveFailed => "Could not remove the devkit plugin: {}", "Devkit-Plugin konnte nicht entfernt werden: {}";
    WkNoDll => "No built devkit plugin (em4devkit.dll) was found next to the program. Choose the file?", "Neben dem Programm wurde kein gebautes Devkit-Plugin (em4devkit.dll) gefunden. Datei auswählen?";
    WkPickDll => "Choose the devkit plugin (em4devkit.dll, 32 bit)", "Devkit-Plugin wählen (em4devkit.dll, 32 Bit)";
    WkDllFilter => "Plugin(*.dll;*.asi)|All files(*.*)", "Plugin(*.dll;*.asi)|Alle Dateien(*.*)";
    WkNeedDevMode => "Switch on developer mode first (check box above).", "Zuerst den Entwicklermodus einschalten (Kästchen oben).";
    WkStarting => "Play with devkit ({}):", "Spielen mit Devkit ({}):";
    WkStarted => "game started (process {}), waiting for the devkit", "Spiel gestartet (Prozess {}), warte auf das Devkit";
    WkAttaching => "the game is already running: connecting", "das Spiel läuft schon: verbinde";
    WkStartFailed => "the game could not be started: {}", "das Spiel konnte nicht gestartet werden: {}";
    WkWindowedFailed => "windowed mode could not be set: {}", "Fenstermodus konnte nicht gesetzt werden: {}";
    WkConnected => "connected (process {}, {})", "verbunden (Prozess {}, {})";
    WkBoxSuppressed => "error box suppressed", "Fehlerbox unterdrückt";
    WkBoxShown => "error box shown", "Fehlerbox wird gezeigt";
    WkStopped => "disconnected", "getrennt";
    WkGameExited => "the game has ended ({})", "das Spiel wurde beendet ({})";
    WkGameEnded => "the game has ended", "das Spiel wurde beendet";
    WkConnectionLost => "the connection to the game ended", "die Verbindung zum Spiel ist beendet";
    WkNoPipe => "no devkit in the running game (started without it?)", "kein Devkit im laufenden Spiel (ohne Devkit gestartet?)";
    WkNoPipeStarted => "the devkit did not answer (plugin not loaded? see scripts\\em4-devkit.log)", "das Devkit meldet sich nicht (Plugin nicht geladen? siehe scripts\\em4-devkit.log)";
    WkLiveEnded => "Devkit: {}", "Devkit: {}";
    WkKindScript => "Script error", "Skriptfehler";
    WkKindError => "Error", "Fehler";
    WkKindNotice => "Notice", "Hinweis";
    WkKindEngine => "Engine", "Engine";
    WkKindLog => "Log", "Log";
    WkFilterScript => "Script errors only", "Nur Skriptfehler";
    WkFilterErrors => "Errors", "Fehler";
    WkFilterNotices => "Errors and notices (!)", "Fehler und Hinweise (!)";
    WkFilterAll => "Everything", "Alles";
    WkLiveCount => "{} log lines, {} script error(s)", "{} Log-Zeilen, {} Skriptfehler";
    WkClear => "Clear", "Leeren";
    WkColKind => "Kind", "Art";
    WkColFile => "File", "Datei";
    WkColLine => "Line", "Zeile";
    WkColMessage => "Message", "Meldung";
    WkLiveHint => "Double-click a row for all details (in the log below).", "Doppelklick auf eine Zeile zeigt alle Einzelheiten (im Log unten).";
    WkSendCommand => "Run command", "Befehl ausführen";
    WkSendExpr => "Evaluate", "Ausdruck auswerten";
    WkConsoleHint => "Command: a console line as in the game's console (e.g. ps). Expression: C code that CINT evaluates in the game (e.g. 1+2).", "Befehl: eine Zeile wie in der Spielkonsole (z. B. ps). Ausdruck: C-Code, den CINT im Spiel auswertet (z. B. 1+2).";
    WkConsoleAccepted => "accepted", "angenommen";
    WkConsoleRejected => "the console rejected the line", "die Konsole hat die Zeile abgelehnt";
    WkConsoleNoValue => "no value", "kein Wert";
    WkConsoleFailed => "failed: {}", "fehlgeschlagen: {}";
    WkConsoleScriptError => "script error {}: {}", "Skriptfehler {}: {}";
    WkDumpGame => "Load from game", "Aus dem Spiel laden";
    WkDumpOpen => "Open file...", "Datei öffnen...";
    WkCheckCommands => "Check commands:", "Befehle prüfen:";
    WkSearch => "Search:", "Suche:";
    WkColId => "ID", "ID";
    WkColName => "Name", "Name";
    WkColPrototype => "Prototype", "Prototyp";
    WkObjNone => "No object dump loaded yet.", "Noch kein Objekt-Dump geladen.";
    WkObjCount => "{} of {} objects", "{} von {} Objekten";
    WkObjCountLimited => "{} of {} objects (showing the first {})", "{} von {} Objekten (die ersten {} gezeigt)";
    WkBadCommand => "Not a command name: {}", "Kein Befehlsname: {}";
    WkDumping => "Object dump is running in the game...", "Objekt-Dump läuft im Spiel...";
    WkDumpLoaded => "Object dump loaded: {} objects ({})", "Objekt-Dump geladen: {} Objekte ({})";
    WkDumpIncomplete => "The dump is incomplete (the dump script did not finish).", "Der Dump ist unvollständig (das Dump-Skript ist nicht fertig geworden).";
    WkDumpFailed => "Object dump failed: {}", "Objekt-Dump fehlgeschlagen: {}";
    WkPickDump => "Open an object dump", "Objekt-Dump öffnen";
    WkDumpFilter => "Object dump(*.json)|All files(*.*)", "Objekt-Dump(*.json)|Alle Dateien(*.*)";
    WkObjNoName => "(no name)", "(ohne Namen)";
    WkObjId => "ID: {}", "ID: {}";
    WkObjPrototype => "Prototype: {}", "Prototyp: {}";
    WkObjType => "Type: {}, actor: {}", "Typ: {}, Akteur: {}";
    WkObjPosition => "Position: {} / {} / {}", "Position: {} / {} / {}";
    WkObjFlags => "Flags: {}", "Flags: {}";
    WkObjUserData => "UserData: {}", "UserData: {}";
    WkObjState => "selected: {}, hidden: {}", "ausgewählt: {}, versteckt: {}";
    WkObjNoCommandsChecked => "Commands: not checked (enter names above, then load the dump again).", "Befehle: nicht geprüft (oben Namen eintragen und den Dump neu laden).";
    WkObjNoCommands => "Commands: none of {}", "Befehle: keiner von {}";
    WkObjCommands => "Commands:", "Befehle:";
    WkColScenario => "Scenario", "Szenario";
    WkColMod => "Mod", "Mod";
    WkColOrigin => "Source", "Herkunft";
    WkScnBuiltIn => "built in", "eingebaut";
    WkScnFile => "file", "Datei";
    WkScnChosenMod => "(chosen mod)", "(gewählte Mod)";
    WkScnStartName => "Start test", "Starttest";
    WkScnStartText => "Starts the game in a window, starts free play without a menu click, dumps the objects, takes a screenshot and quits. Script errors while loading are listed in the report.", "Startet das Spiel im Fenster, startet das freie Spiel ohne Menüklick, macht einen Objekt-Dump und einen Screenshot und beendet das Spiel. Skriptfehler beim Laden stehen im Bericht.";
    WkScnSelfName => "Devkit self test", "Devkit-Selbsttest";
    WkScnSelfText => "Like the start test, plus a deliberate script error: passes when the devkit reports it with file and line 7 and no error box appears.", "Wie der Starttest, dazu ein absichtlicher Skriptfehler: bestanden, wenn das Devkit ihn mit Datei und Zeile 7 meldet und keine Fehlerbox erscheint.";
    WkRunStart => "Start run", "Lauf starten";
    WkOpenScenarios => "Scenario folder", "Szenario-Ordner";
    WkReport => "Report", "Bericht";
    WkNoReport => "No run yet.", "Noch kein Lauf.";
    WkOpenShot => "Open image", "Bild öffnen";
    WkOpenRun => "Run folder", "Lauf-Ordner";
    WkNoScenario => "Choose a scenario in the list first.", "Zuerst ein Szenario in der Liste wählen.";
    WkRunStarting => "Test run \"{}\" starts the game ({}). Do not use the game until it has finished.", "Testlauf \"{}\" startet das Spiel ({}). Bitte das Spiel bis zum Ende nicht bedienen.";
    WkRunConnecting => "Test run: waiting for the devkit in the game...", "Testlauf: warte auf das Devkit im Spiel...";
    WkRunStep => "Test run: step {} of {} ({})", "Testlauf: Schritt {} von {} ({})";
    WkRunStepFailed => "Test run: step {} failed: {}", "Testlauf: Schritt {} fehlgeschlagen: {}";
    WkRunPassed => "passed", "bestanden";
    WkRunFailed => "FAILED", "FEHLGESCHLAGEN";
    WkRunHeadline => "{}: {} in {} s", "{}: {} in {} s";
    WkRunErrors => "Script errors: {}", "Skriptfehler: {}";
    WkRunDone => "Test run {}: {}", "Testlauf {}: {}";
    WkRunError => "Test run could not run: {}", "Testlauf konnte nicht laufen: {}";
    WkTabBuild => "Check/build", "Prüfen/Bauen";
    WkBuildYes => "{} has a build step: its scripts are kept readable in Scripts\\Source and shipped pre-processed in Scripts\\Game. Check rebuilds them in memory and compares; Build writes what changed.", "{} hat einen Build-Schritt: Die Skripte liegen lesbar in Scripts\\Source und vorverarbeitet in Scripts\\Game. Prüfen baut sie im Speicher neu und vergleicht; Bauen schreibt, was sich geändert hat.";
    WkBuildNo => "{} has no build step (no Scripts\\Source next to pre-processed scripts in Scripts\\Game).", "{} hat keinen Build-Schritt (kein Scripts\\Source neben vorverarbeiteten Skripten in Scripts\\Game).";
    WkBuildNoMod => "Choose a mod above.", "Oben eine Mod wählen.";
    WkBuildCheck => "Check", "Prüfen";
    WkBuildWrite => "Build", "Bauen";
    WkBuildRunning => "Building the scripts of {} in memory...", "Skripte von {} werden im Speicher gebaut...";
    WkBuildSummary => "{} of {} scripts are identical with Scripts\\Game.", "{} von {} Skripten sind gleich mit Scripts\\Game.";
    WkBuildHeaderOnly => "{}: only the header differs (PROCESS_ID {} instead of {})", "{}: nur der Kopf weicht ab (PROCESS_ID {} statt {})";
    WkBuildDiffers => "{}: differs from line {} on", "{}: weicht ab ab Zeile {}";
    WkBuildMissing => "{}: not in Scripts\\Game yet", "{}: noch nicht in Scripts\\Game";
    WkBuildNothing => "Nothing to build: Scripts\\Game is up to date.", "Nichts zu bauen: Scripts\\Game ist aktuell.";
    WkBuildConfirm => "Write {} changed script(s) into {}?\n\nCopies of the replaced files go to {} first.", "{} geänderte(s) Skript(e) nach {} schreiben?\n\nKopien der ersetzten Dateien kommen vorher nach {}.";
    WkBuildWritten => "{} script(s) written into Scripts\\Game. Restart the game to load them.", "{} Skript(e) nach Scripts\\Game geschrieben. Das Spiel neu starten, um sie zu laden.";
    WkBuildBackup => "Copies of the replaced files: {}", "Kopien der ersetzten Dateien: {}";
    WkBuildFailed => "Check/build failed: {}", "Prüfen/Bauen fehlgeschlagen: {}";
    WkNoDataDir => "%APPDATA% is not set; the workshop has no folder for its files.", "%APPDATA% ist nicht gesetzt; die Werkstatt hat keinen Ordner für ihre Dateien.";
    WkOpenFailed => "Could not open: {}", "Konnte nicht geöffnet werden: {}";

    // Memory patch
    MemBackup => "Create backup", "Sicherung erstellen";
    MemPatch => "Patch", "Patchen";
    MemBackupOnly => "Back up exe only", "Nur Exe sichern";
    MemRestore => "Restore from backup", "Aus Sicherung wiederherstellen";
    MemUnpatch => "Remove patch (no backup)", "Patch entfernen (ohne Sicherung)";
    MemNoExe => "No game executables (em4.exe, Em4Deluxe.exe) found in the game folder.", "Keine Spiel-Programmdateien (em4.exe, Em4Deluxe.exe) im Spielordner gefunden.";
    MemStatusLine => "{}: large address aware: {}, backup present: {}", "{}: Large Address Aware: {}, Sicherung vorhanden: {}";
    MemSteamStub => "{}: protected by the Steam wrapper, cannot be patched (header changes stop the game from starting). The widescreen fix still works.", "{}: durch den Steam-Wrapper geschützt, nicht patchbar (Header-Änderungen verhindern den Spielstart). Der Widescreen-Fix funktioniert trotzdem.";
    MemStatusError => "{}: cannot be read ({})", "{}: nicht lesbar ({})";

    // Widescreen fix
    WsInstall => "Install", "Installieren";
    WsUninstall => "Uninstall", "Deinstallieren";
    WsViewLog => "View log", "Log anzeigen";
    WsSettings => "Settings", "Einstellungen";
    WsEnabled => "Enabled", "Aktiviert";
    WsDesktopRes => "Use desktop resolution", "Desktop-Auflösung verwenden";
    WsResX => "Width:", "Breite:";
    WsResY => "Height:", "Höhe:";
    WsWindowed => "Windowed", "Fenstermodus";
    WsKeepUi => "Keep UI aspect ratio", "UI-Seitenverhältnis beibehalten";
    WsFov => "Base FOV (0 = auto):", "Basis-FOV (0 = automatisch):";
    WsSave => "Save settings", "Einstellungen speichern";
    WsStatus => "Installed: {}   Mode: {}   Settings file: {}   Other dinput8.dll present: {}", "Installiert: {}   Modus: {}   Einstellungsdatei: {}   Fremde dinput8.dll vorhanden: {}";
    WsModeProxy => "dinput8.dll", "dinput8.dll";
    WsModeAsi => "ASI plugin", "ASI-Plugin";
    WsStatusNone => "Widescreen fix: no game selected.", "Widescreen-Fix: kein Spiel ausgewählt.";
    WsNotInstalled => "The widescreen fix is not installed.", "Der Widescreen-Fix ist nicht installiert.";
    WsInstalled => "Widescreen fix installed ({} files).", "Widescreen-Fix installiert ({} Dateien).";
    WsUninstalled => "Widescreen fix removed ({} files).", "Widescreen-Fix entfernt ({} Dateien).";
    WsSaved => "Settings saved.", "Einstellungen gespeichert.";
    WsLogHeader => "--- Widescreen fix log (last {} lines) ---", "--- Widescreen-Fix-Log (letzte {} Zeilen) ---";
    WsLogNone => "No widescreen fix log file exists yet.", "Es gibt noch keine Widescreen-Fix-Logdatei.";
    WsBadNumber => "Please enter whole numbers for resolution and FOV.", "Bitte ganze Zahlen für Auflösung und FOV eingeben.";
    WsConfigLoadFailed => "Settings could not be loaded: {}", "Einstellungen konnten nicht geladen werden: {}";

    // Mods
    ModsHeading => "Installed mods", "Installierte Mods";
    ModsHeadingCount => "Installed mods ({})", "Installierte Mods ({})";
    ModsColName => "Mod", "Mod";
    ModsColDate => "Modified", "Geändert";
    ModsNoneTitle => "No mod selected", "Kein Mod ausgewählt";
    ModsNoneHint => "Pick a mod in the list to start the game with it.", "Einen Mod in der Liste wählen, um das Spiel damit zu starten.";
    ModsEmptyTitle => "No mods yet", "Noch keine Mods";
    ModsEmptyHint => "Install one with the buttons below or drag a .zip, .7z or .rar file into this window.", "Mit den Knöpfen unten installieren oder eine .zip-, .7z- oder .rar-Datei in dieses Fenster ziehen.";
    ModsDropHint => "Tip: drag a .zip, .7z or .rar file into this window to install it.", "Tipp: eine .zip-, .7z- oder .rar-Datei in dieses Fenster ziehen, um sie zu installieren.";
    ModsCounting => "Counting files...", "Zähle Dateien...";
    ModsStats => "{} files, {}", "{} Dateien, {}";
    ModsStartSelected => "Start game with this mod", "Spiel mit diesem Mod starten";
    ModsInstall => "Install mod...", "Mod installieren...";
    ModsInstallFolder => "Install folder...", "Ordner installieren...";
    ModsUninstall => "Uninstall", "Deinstallieren";
    ModsLaunchPlain => "Launch game (no mod)", "Spiel starten (ohne Mod)";
    ModsOpen => "Open Mods folder", "Mods-Ordner öffnen";
    ModsRefresh => "Refresh", "Aktualisieren";
    ModsNoSelection => "Select a mod in the list first.", "Zuerst einen Mod in der Liste wählen.";
    ModsConfirmTitle => "Uninstall mod", "Mod deinstallieren";
    ModsConfirmText => "Delete the mod \"{}\" from the Mods folder?", "Den Mod \"{}\" aus dem Mods-Ordner löschen?";
    ModsOverwriteTitle => "Mod already installed", "Mod bereits installiert";
    ModsOverwriteText => "The mod \"{}\" is already installed. Overwrite it?", "Der Mod \"{}\" ist bereits installiert. Überschreiben?";
    ModsPickArchive => "Select a mod archive", "Mod-Archiv wählen";
    ModsArchiveFilter => "Mod archives(*.zip;*.7z;*.rar)|All files(*.*)", "Mod-Archive(*.zip;*.7z;*.rar)|Alle Dateien(*.*)";
    ModsPickFolder => "Select the mod folder", "Mod-Ordner wählen";
    ModsInstalled => "Installed: {} ({} files)", "Installiert: {} ({} Dateien)";
    ModsUninstalled => "Mod \"{}\" removed.", "Mod \"{}\" entfernt.";
    ModsCount => "{} mod(s) in the Mods folder.", "{} Mod(s) im Mods-Ordner.";
    ModsLaunched => "Game started.", "Spiel gestartet.";
    ModsLaunchedWith => "Game started with mod \"{}\".", "Spiel mit Mod \"{}\" gestartet.";
    LaunchedDirect => "Started directly.", "Direkt gestartet.";
    LaunchedSteam => "Started via Steam (steam://run) so the mod argument is kept.", "Über Steam gestartet (steam://run), damit das Mod-Argument erhalten bleibt.";
    SteamNote => "Note: this installation is started through Steam (steam://run) so the mod argument is kept.", "Hinweis: Diese Installation wird über Steam gestartet (steam://run), damit das Mod-Argument erhalten bleibt.";
    ModsShortcut => "Create shortcut", "Verknüpfung erstellen";
    ShortcutCreated => "Shortcut created: {} ({})", "Verknüpfung erstellt: {} ({})";
    ShortcutLnk => ".lnk, direct launch", ".lnk, direkter Start";
    ShortcutUrl => ".url, Steam launch", ".url, Start über Steam";
    ShortcutNoDesktop => "The Desktop folder could not be found; use --dir.", "Der Desktop-Ordner wurde nicht gefunden; --dir verwenden.";
    ModsOpenFailed => "Could not open the folder: {}", "Ordner konnte nicht geöffnet werden: {}";
}

/// The text for `key` in `lang`.
pub fn tr(lang: Lang, key: Key) -> &'static str {
    let (en, de) = key.texts();
    match lang {
        Lang::En => en,
        Lang::De => de,
    }
}

/// The text for `key` with each `{}` replaced by the next entry of `args`.
pub fn tr_args(lang: Lang, key: Key, args: &[&str]) -> String {
    fill(tr(lang, key), args)
}

fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut args = args.iter();
    let mut rest = template;
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        out.push_str(args.next().copied().unwrap_or(""));
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}

/// `yes` / `no` in the given language.
pub fn yes_no(lang: Lang, value: bool) -> &'static str {
    tr(lang, if value { Key::Yes } else { Key::No })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> usize {
        text.matches("{}").count()
    }

    #[test]
    fn every_key_has_both_languages() {
        for &key in Key::ALL {
            let (en, de) = key.texts();
            assert!(!en.is_empty(), "{key:?}: empty English text");
            assert!(!de.is_empty(), "{key:?}: empty German text");
        }
    }

    #[test]
    fn placeholders_match_between_languages() {
        for &key in Key::ALL {
            let (en, de) = key.texts();
            assert_eq!(placeholders(en), placeholders(de), "{key:?}");
        }
    }

    #[test]
    fn fills_placeholders_in_order() {
        assert_eq!(fill("{} and {}", &["a", "b"]), "a and b");
        assert_eq!(fill("{}!", &[]), "!");
        assert_eq!(fill("no placeholder", &["x"]), "no placeholder");
    }

    #[test]
    fn selects_language() {
        assert_eq!(tr(Lang::En, Key::Yes), "yes");
        assert_eq!(tr(Lang::De, Key::Yes), "ja");
        assert_eq!(
            tr_args(Lang::En, Key::ModsUninstalled, &["Foo"]),
            "Mod \"Foo\" removed."
        );
    }
}
