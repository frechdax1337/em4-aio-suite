//! The object inspector: an object dump (`dump_objects` of the devkit, a JSON file) loaded from
//! the running game or from disk, searched by name, prototype or ID, one object in detail.
//!
//! The dump lists every game object with ID, name, prototype, type, flags, position and user
//! data. Which commands an object has is only known for the command names given when the dump
//! is made: the dump script asks `HasCommand` for each of them.

use std::path::{Path, PathBuf};

use em4_core::Lang;
use em4devkit::scripts::{DumpedObject, is_safe_identifier};
use serde_json::Value;

use crate::strings::{Key, tr, tr_args};

/// A loaded dump.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub path: PathBuf,
    pub objects: Vec<DumpedObject>,
    /// The dump script reached its end marker.
    pub complete: bool,
    /// Script errors during the dump.
    pub script_errors: usize,
    /// The command names the dump checked (empty: none).
    pub commands: Vec<String>,
}

/// Reads a dump file as written by `dump_objects`.
pub fn parse(path: &Path, text: &str) -> Result<Loaded, String> {
    let doc: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Some(list) = doc.get("objects") else {
        return Err("no \"objects\" list".into());
    };
    let objects: Vec<DumpedObject> =
        serde_json::from_value(list.clone()).map_err(|e| e.to_string())?;
    let mut commands: Vec<String> = objects
        .iter()
        .flat_map(|o| o.commands.iter().cloned())
        .collect();
    commands.sort();
    commands.dedup();
    Ok(Loaded {
        path: path.to_owned(),
        complete: doc["complete"].as_bool().unwrap_or(true),
        script_errors: doc["script_errors"].as_array().map_or(0, Vec::len),
        objects,
        commands,
    })
}

/// Reads a dump file from disk.
pub fn load(path: &Path) -> Result<Loaded, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(path, &text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Command names from the tab's input field: separated by commas, semicolons or line breaks.
/// Returns the names, or the first one the dump script cannot take.
pub fn parse_commands(text: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for name in text.split([',', ';', '\n']).map(str::trim) {
        if name.is_empty() {
            continue;
        }
        if !is_safe_identifier(name) {
            return Err(name.to_owned());
        }
        if !names.iter().any(|n: &String| n == name) {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// Does `object` match the search text (already lower case)? Name, prototype file and ID count;
/// an empty search matches everything.
pub fn matches(object: &DumpedObject, query: &str) -> bool {
    query.is_empty()
        || object.name.to_lowercase().contains(query)
        || object.prototype.to_lowercase().contains(query)
        || object.id.to_string() == query
        || object
            .commands
            .iter()
            .any(|c| c.to_lowercase().contains(query))
}

/// Indexes of the objects that match `query`, at most `limit`, and how many match in total.
pub fn search(objects: &[DumpedObject], query: &str, limit: usize) -> (Vec<usize>, usize) {
    let query = query.trim().to_lowercase();
    let mut shown = Vec::new();
    let mut total = 0;
    for (index, object) in objects.iter().enumerate() {
        if matches(object, &query) {
            total += 1;
            if shown.len() < limit {
                shown.push(index);
            }
        }
    }
    (shown, total)
}

/// `GameObjectType` by value (values from the executable, see the knowledge base's API pages).
pub fn object_type_name(value: i32) -> &'static str {
    match value {
        0 => "TYPE_UNKNOWN",
        1 => "TYPE_OBJECT",
        2 => "TYPE_PERSON",
        3 => "TYPE_HOUSE",
        4 => "TYPE_VEHICLE",
        5 => "TYPE_OPEN_HOUSE",
        _ => "?",
    }
}

/// `ActorType` by value. 1 is both `ACTOR_UNKNOWN` and `ACTOR_FLOOR` in the executable.
pub fn actor_type_name(value: i32) -> &'static str {
    match value {
        1 => "ACTOR_FLOOR / ACTOR_UNKNOWN",
        2 => "ACTOR_OBJECT",
        4 => "ACTOR_HOUSE",
        8 => "ACTOR_VEHICLE",
        16 => "ACTOR_PERSON",
        32 => "ACTOR_LIQUID",
        64 => "ACTOR_VIRTUAL",
        128 => "ACTOR_FIREOBJECT",
        256 => "ACTOR_PATH",
        512 => "ACTOR_FORCEFIELD",
        1024 => "ACTOR_FORCEVOLUME",
        2048 => "ACTOR_TRIGGER",
        4096 => "ACTOR_STREET",
        8192 => "ACTOR_OPEN_HOUSE",
        16384 => "ACTOR_SPAWNPOINT",
        32768 => "ACTOR_DETAILPOLYGON",
        65536 => "ACTOR_WAITINGPOINT",
        131_072 => "ACTOR_AMBIENTPOLYGON",
        262_144 => "ACTOR_BRIDGEINSTALLPOINT",
        524_288 => "ACTOR_STOPPINGPOINT",
        _ => "?",
    }
}

/// The detail text for one object.
pub fn details(lang: Lang, object: &DumpedObject, checked: &[String]) -> String {
    let yes_no = |b| crate::strings::yes_no(lang, b);
    let name = if object.name.is_empty() {
        tr(lang, Key::WkObjNoName).to_owned()
    } else {
        object.name.clone()
    };
    let [x, y, z] = object.position;
    let mut lines = vec![
        name,
        String::new(),
        tr_args(lang, Key::WkObjId, &[&object.id.to_string()]),
        tr_args(lang, Key::WkObjPrototype, &[&object.prototype]),
        tr_args(
            lang,
            Key::WkObjType,
            &[
                &format!(
                    "{} ({})",
                    object_type_name(object.object_type),
                    object.object_type
                ),
                &format!(
                    "{} ({})",
                    actor_type_name(object.actor_type),
                    object.actor_type
                ),
            ],
        ),
        tr_args(
            lang,
            Key::WkObjPosition,
            &[&format!("{x:.1}"), &format!("{y:.1}"), &format!("{z:.1}")],
        ),
        tr_args(lang, Key::WkObjFlags, &[&format!("0x{:08X}", object.flags)]),
        tr_args(lang, Key::WkObjUserData, &[&object.user_data.to_string()]),
        tr_args(
            lang,
            Key::WkObjState,
            &[yes_no(object.selected), yes_no(object.hidden)],
        ),
        String::new(),
    ];
    if checked.is_empty() {
        lines.push(tr(lang, Key::WkObjNoCommandsChecked).to_owned());
    } else if object.commands.is_empty() {
        lines.push(tr_args(lang, Key::WkObjNoCommands, &[&checked.join(", ")]));
    } else {
        lines.push(tr(lang, Key::WkObjCommands).to_owned());
        lines.extend(object.commands.iter().map(|c| format!("  {c}")));
    }
    lines.join("\n")
}

/// Has the dump that produced `loaded` checked any commands? (Only those that at least one
/// object has are known from the file; the tab passes what it asked for when it made the dump.)
pub fn checked_commands<'a>(loaded: &'a Loaded, asked: &'a [String]) -> &'a [String] {
    if asked.is_empty() {
        &loaded.commands
    } else {
        asked
    }
}

/// Makes a dump in the running game, writes it to `out` and loads it. Blocks for up to two
/// minutes; call it from a worker thread.
#[cfg(windows)]
pub fn dump_from_game(lang: Lang, out: &Path, commands: &[String]) -> Result<Loaded, String> {
    use em4devkit::client::Client;
    use em4devkit::protocol::Command;
    use std::time::Duration;

    let mut client =
        Client::connect(Duration::from_secs(2)).map_err(|_| tr(lang, Key::WkNotConnected))?;
    let answer = client
        .ok(Command::DumpObjects {
            path: out.to_string_lossy().into_owned(),
            commands: commands.to_vec(),
            timeout_ms: 120_000,
        })
        .map_err(|e| e.to_string())?;
    let mut loaded = load(out)?;
    loaded.complete &= answer["complete"].as_bool().unwrap_or(false);
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(id: i32, name: &str, prototype: &str, commands: &[&str]) -> DumpedObject {
        DumpedObject {
            id,
            name: name.into(),
            prototype: prototype.into(),
            object_type: 4,
            actor_type: 8,
            position: [1.0, 2.25, -3.0],
            commands: commands.iter().map(|c| (*c).to_owned()).collect(),
            ..DumpedObject::default()
        }
    }

    #[test]
    fn parses_a_dump_file() {
        let text = r#"{"source":"em4-devkit dump_objects","complete":true,"count":2,
            "objects":[{"index":0,"id":5,"actor_type":8,"object_type":4,"flags":0,"user_data":0,
              "selected":false,"hidden":false,"position":[1,2,3],"prototype":"mod:Prototypes/a.e4p",
              "name":"10_40_01","commands":["Extinguish"]},
              {"index":1,"id":6,"actor_type":16,"object_type":2,"flags":0,"user_data":7,
              "selected":false,"hidden":true,"position":[0,0,0],"prototype":"","name":""}],
            "script_errors":[]}"#;
        let loaded = parse(Path::new("d.json"), text).unwrap();
        assert_eq!(loaded.objects.len(), 2);
        assert!(loaded.complete);
        assert_eq!(loaded.commands, ["Extinguish"]);
        assert!(parse(Path::new("x"), "{}").is_err());
        assert!(parse(Path::new("x"), "not json").is_err());
    }

    #[test]
    fn searches_name_prototype_id_and_commands() {
        let objects = [
            object(1, "10_40_01", "mod:Prototypes/Vehicles/LF.e4p", &[]),
            object(
                22,
                "Person",
                "mod:Prototypes/Persons/FF.e4p",
                &["Extinguish"],
            ),
        ];
        assert_eq!(search(&objects, "", 10), (vec![0, 1], 2));
        assert_eq!(search(&objects, "10_40", 10), (vec![0], 1));
        assert_eq!(search(&objects, "persons", 10), (vec![1], 1));
        assert_eq!(search(&objects, "22", 10), (vec![1], 1));
        assert_eq!(search(&objects, "extinguish", 10), (vec![1], 1));
        assert_eq!(
            search(&objects, "", 1),
            (vec![0], 2),
            "limit keeps the total"
        );
    }

    #[test]
    fn command_names() {
        assert_eq!(
            parse_commands("Extinguish, VcmdHose;Extinguish\n").unwrap(),
            ["Extinguish", "VcmdHose"]
        );
        assert!(parse_commands("").unwrap().is_empty());
        assert_eq!(parse_commands("ok, \"bad\"").unwrap_err(), "\"bad\"");
    }

    #[test]
    fn detail_text() {
        let o = object(5, "10_40_01", "mod:Prototypes/a.e4p", &["Extinguish"]);
        let text = details(Lang::En, &o, &["Extinguish".into()]);
        assert!(text.starts_with("10_40_01\n"));
        assert!(text.contains("TYPE_VEHICLE (4)"));
        assert!(text.contains("ACTOR_VEHICLE (8)"));
        assert!(text.contains("1.0 / 2.2 / -3.0") || text.contains("1.0 / 2.3 / -3.0"));
        assert!(text.contains("  Extinguish"));
        let none = details(Lang::En, &object(6, "", "", &[]), &[]);
        assert!(none.contains(tr(Lang::En, Key::WkObjNoName)));
        assert!(none.contains(tr(Lang::En, Key::WkObjNoCommandsChecked)));
    }

    /// `EM4_WORKSHOP_TEST_DUMP=<objects.json from a real game>` reads a real dump (skipped
    /// without the variable).
    #[test]
    fn real_dump() {
        let Some(path) = std::env::var_os("EM4_WORKSHOP_TEST_DUMP") else {
            return;
        };
        let loaded = load(Path::new(&path)).unwrap();
        assert!(!loaded.objects.is_empty());
        let (shown, total) = search(&loaded.objects, "e4p", 3000);
        assert!(total > 0 && shown.len() <= 3000);
        let text = details(Lang::De, &loaded.objects[shown[0]], &loaded.commands);
        assert!(text.contains("Prototyp: "));
        eprintln!(
            "{} objects, complete {}, {} match 'e4p'; first:\n{text}",
            loaded.objects.len(),
            loaded.complete,
            total
        );
    }

    #[test]
    fn type_names() {
        assert_eq!(object_type_name(5), "TYPE_OPEN_HOUSE");
        assert_eq!(object_type_name(99), "?");
        assert_eq!(actor_type_name(16), "ACTOR_PERSON");
        assert_eq!(actor_type_name(3), "?");
    }
}
