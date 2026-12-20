# em4-devkit

Developer bridge into a running **Emergency 4** (`Em4.exe` 1.3f, unencrypted) for the "EM4 Modkit":
an x86 ASI plugin plus a command-line client. It lets a person or an AI session see what the game
logs, see every script error with file and line, run console commands and CINT expressions, dump
objects and the script API, take screenshots and run unattended test scenarios.

It is a **developer tool**. It is not embedded in the suite or its installer, and the plugin does
nothing unless it is switched on explicitly.

## Parts

| artefact | built from | role |
|---|---|---|
| `em4devkit.dll`, installed as `<game>\scripts\em4-devkit.asi` | `cargo build -p em4-devkit --lib --release --target i686-pc-windows-msvc` | in-game plugin, loaded by the suite's `dinput8.dll` proxy (which calls `InitializeASI`) |
| `em4-devkit.exe` | `cargo build -p em4-devkit --release` | client: pipe commands, plugin install, game launch, test runs |

## Switching it on

| environment | `scripts\em4-devkit.ini`, `[MAIN]` | meaning |
|---|---|---|
| `EM4_DEVKIT=1` | `Enabled = 1` | plugin active (default: off, the plugin returns at once and writes nothing) |
| `EM4_DEVKIT_NOBOX=1` | `SuppressErrorBox = 1` | test mode: the engine's blocking "Script Error" box is skipped |
| `EM4_DEVKIT_RUNPREFIX=<url>` | `RunPrefix = <url>` | engine URL of `scripts\em4-devkit\run\` (default: found by a probe) |

`em4-devkit launch` and `em4-devkit test` set the environment for the game process they start, so
an installed plugin stays inactive when the game is started any other way.

## What it does in the game

* **D1 ears**: copies every engine log line (the output method at vtable slot `0x28` of all four
  logger classes; the game swaps the logger object during start-up) and every CINT error (the `G__set_errmsgcallback` callback, chained to the engine's own
  handler) into memory and `scripts\em4-devkit\events.jsonl`. Errors are assembled from CINT's
  fragments into one record with process, file, line and message. The engine wraps a process
  script in `namespace <name> { const int PROCESS_ID=<n>;` and loads it under a suffixed name, so
  CINT's line is one too high; the plugin maps file and line back and keeps CINT's values in
  `raw_file`/`raw_line`. Test mode sets the engine's
  "Ignore" flag so the message box never appears; logging and process status are unchanged.
* **D2 mouth**: local named pipe `\\.\pipe\em4-devkit` (remote clients rejected), JSON lines.
  Requests that touch the engine are queued and run on the **main thread** from the game loop's
  pump call (one redirected `call` at `0x477C10`), like a console line the player types.
* **D3 eyes**: object dump (a generated script run with `run`, output via `System::Log`; scripts
  are staged in `scripts\em4-devkit\run\`, or `%TEMP%\em4-devkit-run\` if the console cannot
  reach the first, and passed to `run` as an absolute Windows path, the only form the engine hands
  to the operating system unchanged; both folders are cleared when the plugin starts), API dump
  (CINT reflection: classes, bases, methods with prototypes, global functions), screenshot
  (`VisGame_cl::SaveScreenShot`, JPG or BMP).
* **D4 test runs**: start the game (optionally windowed), start free play without a menu click
  (map byte `0xB89704` + console `freeplay`), run a scenario, check, screenshot, quit, report.

Every engine address is checked against the expected bytes before use (`src/engine.rs`); a
failed check switches off only the feature that needs it and is reported by `ping` and in
`scripts\em4-devkit.log`. Nothing is written to the executable on disk.

## Protocol

One JSON object per line, answered by one line with the same `id`:

```text
{"id":1,"cmd":"ping"}
{"id":2,"cmd":"exec","line":"freeplay"}
{"id":3,"cmd":"eval","expr":"1+2"}
{"id":4,"cmd":"run_script","path":"C:\\work\\test.script"}
{"id":5,"cmd":"log","since":0,"max":100}
{"id":6,"cmd":"wait_log","pattern":"STARTSCRIPT: Status 6 abgeschlossen","timeout_ms":600000}
{"id":7,"cmd":"errors","since":0}
{"id":8,"cmd":"screenshot","path":"C:\\work\\shot.jpg","jpg":true}
{"id":9,"cmd":"api_dump","path":"C:\\work\\api.json"}
{"id":10,"cmd":"dump_objects","path":"C:\\work\\objects.json","commands":["Extinguish"]}
{"id":11,"cmd":"freeplay","map":"main"}
{"id":12,"cmd":"quit"}
```

Answers: `{"id":n,"ok":true,"data":{...}}` or `{"id":n,"ok":false,"error":"..."}`. Log lines and
script errors share one sequence number (`seq`), so "everything after `seq`" works across both.

## Command line

```powershell
em4-devkit install-plugin                     # copies the built DLL to <game>\scripts\em4-devkit.asi
em4-devkit launch --mod "Fuchsburg Modifikation" --windowed
em4-devkit ping
em4-devkit wait-log "Loading gamma ramp" --timeout-ms 600000
em4-devkit freeplay
em4-devkit dump-objects objects.json --command Extinguish
em4-devkit run-script my-test.script
em4-devkit errors
em4-devkit eval "1+2"
em4-devkit screenshot shot.jpg
em4-devkit api-dump api.json
em4-devkit quit
em4-devkit test crates\em4-devkit\scenarios\abnahme-fuchsburg.json
```

The game folder comes from `--game`, `EM4_GAME_DIR` or the Steam detection of `em4-core`.
`--windowed` (and scenarios with `"windowed": true`) set `Windowed = 1` in
`scripts\em4-widescreen.ini` only until the plugin's pipe is up, then put the user's file back
(a backup file guards against an interrupted run). `launch` and `test` refuse to start a second
game while `Em4.exe` is running.

## Scenarios

See `src/testrun.rs` for all steps and `scenarios/abnahme-fuchsburg.json` for the acceptance
test (endless game without a menu click, object dump, API dump, deliberate script error with
file and line and no box, screenshot, quit). A run writes `report.json`, `report.md`, the
plugin's `events.jsonl` and `em4-devkit.log` to its output folder.

## Validation

* `cargo test -p em4-devkit` (host and `--target i686-pc-windows-msvc`): protocol, error assembly,
  log store and waiting, `G__value` decoding, generated scripts and their parser, INI handling,
  scenario parsing, the temporary widescreen INI override.
* `EM4_DEVKIT_TEST_EXE=<path to Em4.exe> cargo test -p em4-devkit anchors` checks every address
  against a real executable (skipped without the variable).
* In-game: `scenarios/abnahme-fuchsburg.json` passed on 2026-12-20 against `Em4.exe` 1.3f with
  the Fuchsburg mod (132 s). Details are recorded in the knowledge base (`em4-wissen`).

## Limits

* Only `Em4.exe` 1.3f is supported; other builds fail the byte checks and the plugin stays off.
* CINT is not thread-safe. The plugin calls it only from the main loop, between frames; a CINT
  error raised by `eval` is handled by the engine like one from its own console.
* Every `run` (also those of `dump_objects`) loads one more file into CINT. Whether long sessions
  reach a CINT limit this way has not been tested.
