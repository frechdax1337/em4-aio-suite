//! "Check/build" for mods with a build step: scripts kept readable in `Scripts/Source` and
//! shipped pre-processed in `Scripts/Game`, as the Auenburg mod does.
//!
//! The pre-processed form is what the engine itself makes of a script before CINT sees it
//! (`object` becomes `class` with a constructor call and an instance, a namespace with
//! `PROCESS_ID` around it), plus a header of filler and null bytes. The rules were worked out
//! from Auenburg 1.1 and are written down in the knowledge base (`formate/vorverarbeitete-
//! skripte.md`, reference implementation `werkzeuge/prototypen/skriptbuild.py`, which rebuilds
//! all 154 Auenburg files byte for byte). This is an independent Rust implementation of those
//! rules, not of the original tool.
//!
//! Positions are counted in characters, like the reference, so line numbers come out the same.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// The first bytes of every pre-processed file.
pub const HEADER_MAGIC: &[u8] = b"\x12\x12\x12\x12\x12\x00\x00\x00";

/// Where a mod keeps what, and how it is built. [`Layout::default`] is Auenburg's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Readable scripts, relative to the mod.
    pub source: String,
    /// Pre-processed scripts the game loads, relative to the mod.
    pub target: String,
    /// Folder with `*.lib` files; each is pasted into every script as a namespace.
    pub library: String,
    /// Sub-folders of `source` in build order (decides the `PROCESS_ID`).
    pub folders: Vec<String>,
    /// `PROCESS_ID` of the first script.
    pub pid_start: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            source: "Scripts/Source".into(),
            target: "Scripts/Game".into(),
            library: "Scripts/Source/Library".into(),
            folders: vec!["Command".into(), "Mission".into()],
            pid_start: 201,
        }
    }
}

/// A script that cannot be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildError(pub String);

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BuildError {}

// ---------------------------------------------------------------- text encoding

/// Windows-1252, with the five unassigned bytes read like Latin-1; CR LF becomes LF.
pub fn decode_source(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let text: String = bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect();
    text.replace("\r\n", "\n")
}

// ---------------------------------------------------------------- comments

/// Removes `//` comments (the line break stays; a file ending in one gets a line break) and
/// replaces `/* ... */` by the line breaks inside it. String and character literals stay.
pub fn strip_comments(text: &str) -> String {
    let t: Vec<char> = text.chars().collect();
    let n = t.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < n {
        let c = t[i];
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            while j < n && t[j] != c && t[j] != '\n' {
                if t[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            out.extend(&t[i..(j + 1).min(n)]);
            i = j + 1;
        } else if c == '/' && t.get(i + 1) == Some(&'/') {
            match t[i..].iter().position(|&x| x == '\n') {
                Some(off) => i += off,
                None => {
                    out.push('\n');
                    i = n;
                }
            }
        } else if c == '/' && t.get(i + 1) == Some(&'*') {
            let end = (i + 2..n.saturating_sub(1))
                .find(|&k| t[k] == '*' && t[k + 1] == '/')
                .unwrap_or(n);
            let breaks = t[i..end].iter().filter(|&&x| x == '\n').count();
            out.extend(std::iter::repeat_n('\n', breaks));
            i = end + 2;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------- object -> class

/// Whitespace as the reference (Python's `str.isspace`) sees it.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// One token: its first character position and length.
#[derive(Debug, Clone, Copy)]
struct Token {
    pos: usize,
    len: usize,
}

/// Splits into string literals, character literals, identifiers, runs of whitespace and single
/// characters (an unterminated quote is a single character).
fn tokenize(t: &[char]) -> Vec<Token> {
    let n = t.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = t[i];
        let len = if c == '"' || c == '\'' {
            let mut j = i + 1;
            let mut closed = None;
            while j < n && t[j] != '\n' {
                if t[j] == '\\' {
                    if j + 1 < n {
                        j += 2;
                        continue;
                    }
                    break;
                }
                if t[j] == c {
                    closed = Some(j);
                    break;
                }
                j += 1;
            }
            closed.map_or(1, |end| end + 1 - i)
        } else if is_ident_start(c) {
            t[i..].iter().take_while(|&&x| is_ident(x)).count()
        } else if is_space(c) {
            t[i..].iter().take_while(|&&x| is_space(x)).count()
        } else {
            1
        };
        out.push(Token { pos: i, len });
        i += len;
    }
    out
}

/// Rewrites every top-level `object NAME : BASE { ... };` the way the engine would: `t` is free
/// of comments and has LF line ends; `rel` is the path written into `#line`.
pub fn convert_objects(text: &str, rel: &str, file: &str) -> Result<String, BuildError> {
    let t: Vec<char> = text.chars().collect();
    let toks = tokenize(&t);
    let n = toks.len();
    let s = |a: usize, b: usize| -> String { t[a..b].iter().collect() };
    let tok = |k: usize| -> String {
        toks.get(k)
            .map(|x| s(x.pos, x.pos + x.len))
            .unwrap_or_default()
    };
    let pos_of = |k: usize| toks.get(k).map_or(t.len(), |x| x.pos);
    let line = |pos: usize| t[..pos].iter().filter(|&&c| c == '\n').count() + 1;
    let skip_space = |mut k: usize| {
        while k < n
            && t[toks[k].pos..toks[k].pos + toks[k].len]
                .iter()
                .all(|&c| is_space(c))
        {
            k += 1;
        }
        k
    };

    let mut out = String::with_capacity(text.len() + 1024);
    let mut last = 0usize;
    let mut depth = 0i64;
    let mut i = 0;
    while i < n {
        let word = tok(i);
        let pos = toks[i].pos;
        if word == "{" {
            depth += 1;
        } else if word == "}" {
            depth -= 1;
        }
        if !(word == "object" && depth == 0) {
            i += 1;
            continue;
        }
        // head: object NAME : BASE ... {
        let j = skip_space(i + 1);
        let name = tok(j);
        if !name.chars().next().is_some_and(is_ident_start) || !name.chars().all(is_ident) {
            return Err(BuildError(format!(
                "{file}:{}: 'object' without a name",
                line(pos)
            )));
        }
        let name_pos = toks[j].pos;
        let mut k = j + 1;
        while k < n && tok(k) != ":" && tok(k) != "{" {
            k += 1;
        }
        if tok(k) != ":" {
            return Err(BuildError(format!(
                "{file}:{}: object {name} has no base class",
                line(pos)
            )));
        }
        k = skip_space(k + 1);
        let base = tok(k);
        let base_pos = pos_of(k);
        while k < n && tok(k) != "{" {
            k += 1;
        }
        if k >= n {
            return Err(BuildError(format!(
                "{file}:{}: object {name} has no '{{'",
                line(pos)
            )));
        }
        let open = toks[k].pos;
        // the matching closing brace
        let mut d = 0i64;
        let mut m = k;
        while m < n {
            let w = tok(m);
            if w == "{" {
                d += 1;
            } else if w == "}" {
                d -= 1;
                if d == 0 {
                    break;
                }
            }
            m += 1;
        }
        let close = pos_of(m);
        let q = skip_space(m + 1);
        let with_semicolon = q < n && tok(q) == ";";

        out.push_str(&s(last, pos));
        out.push_str(&format!("#line {} \"{rel}\"\n", line(pos)));
        out.push_str("class");
        out.push_str(&s(pos + 6, name_pos));
        out.push_str("CLASS_");
        out.push_str(&name);
        out.push_str(&s(name_pos + name.chars().count(), base_pos));
        out.push_str("public ");
        out.push_str(&s(base_pos, open));
        out.push('{');
        let mut body = format!("\npublic:\n#line {} \"{rel}\"\n", line(open) + 1);
        body.push_str(
            &s(open + 1, close.max(open + 1))
                .replace(&format!(" {name} "), &format!(" CLASS_{name} ")),
        );
        let ctor = format!("CLASS_{name}() : {base}(\"CLASS_{name}\", \"{name}\")");
        match find_ctor(&body, &name) {
            Some((start, mut end)) => {
                if body[end..].starts_with("()") {
                    end += 2;
                }
                body.replace_range(start..end, &ctor);
            }
            None => {
                body.push_str(&ctor);
                body.push_str("{}\n");
            }
        }
        out.push_str(&body);
        if with_semicolon {
            let semi = toks[q].pos;
            out.push('}');
            out.push_str(&s((close + 1).min(semi), semi));
            out.push(';');
            out.push_str(&format!(
                "\n\nCLASS_{name} {name};\n#line {} \"{rel}\" ",
                line(semi) + 2
            ));
            last = semi + 1;
            i = q + 1;
        } else {
            let until = pos_of(q);
            out.push('}');
            out.push_str(&s((close + 1).min(until), until));
            out.push(';');
            out.push_str(&format!(
                "\n\nCLASS_{name} {name};\n#line {} \"{rel}\"",
                line(close) + 2
            ));
            last = until;
            i = q;
        }
    }
    out.push_str(&s(last.min(t.len()), t.len()));
    Ok(out)
}

/// The first place (byte range) in `body` where `name` follows whitespace, ignoring ASCII case
/// (also inside a longer word, as the reference does).
fn find_ctor(body: &str, name: &str) -> Option<(usize, usize)> {
    let mut prev: Option<char> = None;
    for (at, c) in body.char_indices() {
        if prev.is_some_and(is_space) {
            let rest = &body[at..];
            if rest.len() >= name.len()
                && rest.is_char_boundary(name.len())
                && rest[..name.len()].eq_ignore_ascii_case(name)
            {
                return Some((at, at + name.len()));
            }
        }
        prev = Some(c);
    }
    None
}

// ---------------------------------------------------------------- one file

/// `d16` and `PROCESS_ID - 1`: Auenburg's key.
pub fn key(pid: u32) -> String {
    format!("d16{}", pid.saturating_sub(1))
}

/// The header up to and including the namespace line.
pub fn header(stem: &str, pid: u32) -> Vec<u8> {
    let key = key(pid);
    let stem_bytes: Vec<u8> = stem
        .chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect();
    let mut out = HEADER_MAGIC.to_vec();
    out.extend_from_slice(b"[longpath]");
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(b"\x00\x00\x00_");
    out.extend_from_slice(&stem_bytes);
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(b"\x12\x00\x00namespace ");
    out.extend_from_slice(&stem_bytes);
    out.extend_from_slice(format!(" {{ const int PROCESS_ID={pid};\n").as_bytes());
    out
}

/// What the header of a pre-processed file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderInfo {
    pub key: String,
    pub name: String,
    pub namespace: String,
    pub pid: u32,
}

/// Reads the header of a pre-processed file (`None` if it is not in that format).
pub fn read_header(bytes: &[u8]) -> Option<HeaderInfo> {
    let rest = bytes
        .strip_prefix(HEADER_MAGIC)?
        .strip_prefix(b"[longpath]")?;
    let key_end = rest.iter().position(|&b| b == 0)?;
    let key = String::from_utf8_lossy(&rest[..key_end]).into_owned();
    let rest = rest[key_end..].strip_prefix(b"\x00\x00\x00_")?;
    let name_end = rest.windows(3).position(|w| w == b"\x12\x00\x00")?;
    let name = String::from_utf8_lossy(&rest[..name_end]).into_owned();
    let rest = rest[name_end + 3..].strip_prefix(b"namespace ")?;
    let line_end = rest.iter().position(|&b| b == b'\n')?;
    let line = String::from_utf8_lossy(&rest[..line_end]).into_owned();
    let (namespace, tail) = line.split_once(" { const int PROCESS_ID=")?;
    let pid = tail.strip_suffix(';')?.parse().ok()?;
    Some(HeaderInfo {
        key,
        name,
        namespace: namespace.to_owned(),
        pid,
    })
}

/// A library pasted into every script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub namespace: String,
    /// Path for `#line`, relative like the scripts' paths.
    pub rel: String,
    /// Text without comments.
    pub text: String,
}

fn library_block(rel_source: &str, libraries: &[Library]) -> String {
    let mut out = String::from("\n");
    for lib in libraries {
        out.push_str(&format!(
            "#line 1 \"{rel_source}\"\nnamespace {}{{\n#line 1 \"{}\"\n{}\n}};\n\n\n",
            lib.namespace, lib.rel, lib.text
        ));
    }
    out.push_str(&format!("#line 1 \"{rel_source}\"\n"));
    out
}

/// Builds one file from its source bytes.
pub fn build_file(
    source: &[u8],
    stem: &str,
    rel_source: &str,
    pid: u32,
    libraries: &[Library],
) -> Result<Vec<u8>, BuildError> {
    let text = strip_comments(&decode_source(source));
    let mut body = library_block(rel_source, libraries);
    body.push_str(&convert_objects(&text, rel_source, stem)?);
    body.push_str("\n};");
    let mut out = header(stem, pid);
    out.extend_from_slice(body.as_bytes());
    Ok(out)
}

// ---------------------------------------------------------------- a whole mod

/// One built script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// Sub-folder (`Command`, `Mission`).
    pub folder: String,
    pub file: String,
    pub pid: u32,
    pub bytes: Vec<u8>,
}

impl Built {
    /// `Command/AUBBoat.script`.
    pub fn label(&self) -> String {
        format!("{}/{}", self.folder, self.file)
    }
}

/// Files of `dir` whose name ends in `ext` (any case), sorted by name ignoring case.
fn files_with(dir: &Path, ext: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(ext))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// `path` relative to `root`, with backslashes (as `#line` expects).
fn rel_path(path: &Path, root: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\\")
}

fn stem_of(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// Does `mod_dir` look like a mod with a build step (a source folder, and pre-processed files in
/// the target folder)?
pub fn has_build_step(mod_dir: &Path, layout: &Layout) -> bool {
    if !mod_dir.join(&layout.source).is_dir() {
        return false;
    }
    layout.folders.iter().any(|folder| {
        let dir = mod_dir.join(&layout.target).join(folder);
        files_with(&dir, ".script").iter().any(|f| {
            fs::File::open(dir.join(f))
                .and_then(|mut file| {
                    let mut head = [0u8; 8];
                    std::io::Read::read_exact(&mut file, &mut head).map(|()| head)
                })
                .is_ok_and(|head| head == HEADER_MAGIC)
        })
    })
}

/// Builds every script of the mod in memory.
pub fn build_all(mod_dir: &Path, layout: &Layout) -> Result<Vec<Built>, BuildError> {
    let source = mod_dir.join(&layout.source);
    // `#line` paths are relative to the folder above the source folder
    let line_root = source.parent().unwrap_or(mod_dir).to_path_buf();
    let lib_dir = mod_dir.join(&layout.library);
    let mut libraries = Vec::new();
    for file in files_with(&lib_dir, ".lib") {
        let path = lib_dir.join(&file);
        let bytes = fs::read(&path).map_err(|e| BuildError(format!("{}: {e}", path.display())))?;
        let stem = stem_of(&file);
        let mut namespace: String = stem.chars().take(1).flat_map(char::to_uppercase).collect();
        namespace.extend(stem.chars().skip(1));
        libraries.push(Library {
            namespace,
            rel: rel_path(&path, &line_root),
            text: strip_comments(&decode_source(&bytes)),
        });
    }
    let mut out = Vec::new();
    let mut pid = layout.pid_start;
    for folder in &layout.folders {
        let dir = source.join(folder);
        for file in files_with(&dir, ".script") {
            let path = dir.join(&file);
            let bytes =
                fs::read(&path).map_err(|e| BuildError(format!("{}: {e}", path.display())))?;
            let built = build_file(
                &bytes,
                stem_of(&file),
                &rel_path(&path, &line_root),
                pid,
                &libraries,
            )
            .map_err(|e| BuildError(format!("{folder}/{e}")))?;
            out.push(Built {
                folder: folder.clone(),
                file,
                pid,
                bytes: built,
            });
            pid += 1;
        }
    }
    if out.is_empty() {
        return Err(BuildError(format!("no scripts in {}", source.display())));
    }
    Ok(out)
}

/// How a built script compares with the file in the target folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compare {
    Same,
    /// Only the header differs (another `PROCESS_ID`): (built, present).
    HeaderOnly(u32, u32),
    /// The text differs; the first differing line (1-based) of the files.
    Differs(usize),
    /// No such file in the target folder.
    Missing,
}

/// The bytes after the first line (the header).
fn after_header(bytes: &[u8]) -> Option<&[u8]> {
    bytes
        .iter()
        .position(|&x| x == b'\n')
        .map(|i| &bytes[i + 1..])
}

/// Compares a built script with the present file.
pub fn compare(built: &[u8], present: Option<&[u8]>) -> Compare {
    let Some(present) = present else {
        return Compare::Missing;
    };
    if built == present {
        return Compare::Same;
    }
    if let (Some(a), Some(b), Some(ha), Some(hb)) = (
        after_header(built),
        after_header(present),
        read_header(built),
        read_header(present),
    ) {
        if a == b {
            return Compare::HeaderOnly(ha.pid, hb.pid);
        }
    }
    let first = built
        .split(|&b| b == b'\n')
        .zip(present.split(|&b| b == b'\n'))
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| {
            built
                .split(|&b| b == b'\n')
                .count()
                .min(present.split(|&b| b == b'\n').count())
        });
    Compare::Differs(first + 1)
}

/// The result of checking a mod.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckReport {
    pub total: usize,
    pub same: usize,
    /// (label, result) for every script that is not the same.
    pub changes: Vec<(String, Compare)>,
}

/// Builds in memory and compares with the target folder.
pub fn check(mod_dir: &Path, layout: &Layout) -> Result<(CheckReport, Vec<Built>), BuildError> {
    let built = build_all(mod_dir, layout)?;
    let target = mod_dir.join(&layout.target);
    let mut report = CheckReport {
        total: built.len(),
        ..CheckReport::default()
    };
    for b in &built {
        let present = fs::read(target.join(&b.folder).join(&b.file)).ok();
        match compare(&b.bytes, present.as_deref()) {
            Compare::Same => report.same += 1,
            other => report.changes.push((b.label(), other)),
        }
    }
    Ok((report, built))
}

/// What [`write_changed`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteReport {
    pub written: Vec<String>,
    /// Folder with copies of the replaced files.
    pub backup: Option<PathBuf>,
}

/// Writes the scripts that differ from the target folder. Every file that is replaced is
/// copied to `backup_dir` first; files that are not in the pre-processed format are refused.
pub fn write_changed(
    mod_dir: &Path,
    layout: &Layout,
    built: &[Built],
    backup_dir: &Path,
) -> Result<WriteReport, BuildError> {
    let target = mod_dir.join(&layout.target);
    let io = |p: &Path, e: std::io::Error| BuildError(format!("{}: {e}", p.display()));
    let mut todo = Vec::new();
    for b in built {
        let path = target.join(&b.folder).join(&b.file);
        let present = fs::read(&path).ok();
        if present.as_deref() == Some(&b.bytes[..]) {
            continue;
        }
        if let Some(old) = &present {
            if !old.starts_with(HEADER_MAGIC) {
                return Err(BuildError(format!(
                    "{} is not in the pre-processed format; nothing was written",
                    path.display()
                )));
            }
        }
        todo.push((b, path, present));
    }
    let mut report = WriteReport::default();
    for (b, path, present) in todo {
        if let Some(old) = present {
            let copy = backup_dir.join(&b.folder).join(&b.file);
            if let Some(dir) = copy.parent() {
                fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
            }
            fs::write(&copy, old).map_err(|e| io(&copy, e))?;
            report.backup = Some(backup_dir.to_path_buf());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
        }
        em4_core::fsutil::write_atomic(&path, &b.bytes).map_err(|e| io(&path, e))?;
        report.written.push(b.label());
    }
    Ok(report)
}

/// The text for the tab: summary and one line per script that is not the same.
pub fn describe_check(lang: em4_core::Lang, report: &CheckReport) -> String {
    use crate::strings::{Key, tr_args};
    let mut lines = vec![tr_args(
        lang,
        Key::WkBuildSummary,
        &[&report.same.to_string(), &report.total.to_string()],
    )];
    for (label, change) in &report.changes {
        lines.push(match change {
            Compare::Same => continue,
            Compare::HeaderOnly(built, present) => tr_args(
                lang,
                Key::WkBuildHeaderOnly,
                &[label, &built.to_string(), &present.to_string()],
            ),
            Compare::Differs(line) => {
                tr_args(lang, Key::WkBuildDiffers, &[label, &line.to_string()])
            }
            Compare::Missing => tr_args(lang, Key::WkBuildMissing, &[label]),
        });
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_windows_1252() {
        assert_eq!(decode_source(b"a\xe4\x80\x81\r\nb"), "aä€\u{81}\nb");
    }

    #[test]
    fn comments() {
        assert_eq!(strip_comments("a // x\nb"), "a \nb");
        assert_eq!(strip_comments("a // end"), "a \n");
        assert_eq!(strip_comments("a /* x\ny */ b"), "a \n b");
        assert_eq!(strip_comments("s = \"// no\"; // yes"), "s = \"// no\"; \n");
        assert_eq!(strip_comments("c = '/'; /* open"), "c = '/'; ");
        assert_eq!(strip_comments("q = \"a\\\"b\"; x"), "q = \"a\\\"b\"; x");
    }

    #[test]
    fn header_round_trip() {
        let h = header("AUBWeather", 220);
        assert!(h.starts_with(HEADER_MAGIC));
        assert_eq!(
            &h[8..],
            b"[longpath]d16219\x00\x00\x00_AUBWeatherd16219\x12\x00\x00namespace AUBWeather { const int PROCESS_ID=220;\n"
        );
        let info = read_header(&h).unwrap();
        assert_eq!(info.pid, 220);
        assert_eq!(info.key, "d16219");
        assert_eq!(info.name, "AUBWeatherd16219");
        assert_eq!(info.namespace, "AUBWeather");
        assert_eq!(read_header(b"// plain script"), None);
    }

    #[test]
    fn converts_an_object() {
        let src = "object Foo : CommandScript\n{\n\tFoo()\n\t{\n\t}\n};\n";
        let out = convert_objects(src, "Source\\Command\\Foo.script", "Foo").unwrap();
        assert_eq!(
            out,
            "#line 1 \"Source\\Command\\Foo.script\"\nclass CLASS_Foo : public CommandScript\n{\npublic:\n#line 3 \"Source\\Command\\Foo.script\"\n\n\tCLASS_Foo() : CommandScript(\"CLASS_Foo\", \"Foo\")\n\t{\n\t}\n};\n\nCLASS_Foo Foo;\n#line 8 \"Source\\Command\\Foo.script\" \n"
        );
    }

    #[test]
    fn object_without_constructor_gets_one() {
        let out = convert_objects("object Bar : Mission\n{\n};", "r", "Bar").unwrap();
        assert!(out.contains("CLASS_Bar() : Mission(\"CLASS_Bar\", \"Bar\"){}\n};"));
        assert!(convert_objects("object : X {}", "r", "f").is_err());
        assert!(convert_objects("object Y {}", "r", "f").is_err());
    }

    #[test]
    fn compares() {
        let a = header("A", 201);
        let mut a_body = a.clone();
        a_body.extend_from_slice(b"x\ny");
        let mut b_body = header("A", 205);
        b_body.extend_from_slice(b"x\ny");
        assert_eq!(compare(&a_body, Some(&a_body)), Compare::Same);
        assert_eq!(
            compare(&a_body, Some(&b_body)),
            Compare::HeaderOnly(201, 205)
        );
        let mut c_body = a;
        c_body.extend_from_slice(b"x\nz");
        assert_eq!(compare(&a_body, Some(&c_body)), Compare::Differs(3));
        assert_eq!(compare(&a_body, None), Compare::Missing);
    }

    #[test]
    fn check_text() {
        let report = CheckReport {
            total: 3,
            same: 1,
            changes: vec![
                ("Command/A.script".into(), Compare::HeaderOnly(201, 205)),
                ("Command/B.script".into(), Compare::Differs(12)),
            ],
        };
        assert_eq!(
            describe_check(em4_core::Lang::En, &report),
            "1 of 3 scripts are identical with Scripts\\Game.\nCommand/A.script: only the header differs (PROCESS_ID 201 instead of 205)\nCommand/B.script: differs from line 12 on"
        );
    }

    fn sample_mod(dir: &Path) {
        let source = dir.join("Scripts/Source");
        fs::create_dir_all(source.join("Command")).unwrap();
        fs::create_dir_all(source.join("Mission")).unwrap();
        fs::create_dir_all(source.join("Library")).unwrap();
        fs::write(source.join("Library/lang.lib"), "int x = 1; // c\r\n").unwrap();
        fs::write(
            source.join("Command/b.script"),
            "object B : CommandScript\r\n{\r\n\tB() {}\r\n};\r\n",
        )
        .unwrap();
        fs::write(
            source.join("Command/A.script"),
            "object A : CommandScript\r\n{\r\n};\r\n",
        )
        .unwrap();
        fs::write(source.join("Mission/m.script"), "int f();\r\n").unwrap();
    }

    #[test]
    fn builds_checks_and_writes_a_mod() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::default();
        sample_mod(dir.path());
        assert!(!has_build_step(dir.path(), &layout), "no built files yet");
        let built = build_all(dir.path(), &layout).unwrap();
        let labels: Vec<(String, u32)> = built.iter().map(|b| (b.label(), b.pid)).collect();
        assert_eq!(
            labels,
            [
                ("Command/A.script".to_owned(), 201),
                ("Command/b.script".to_owned(), 202),
                ("Mission/m.script".to_owned(), 203)
            ]
        );
        let text = String::from_utf8_lossy(&built[1].bytes).into_owned();
        assert!(
            text.contains(
                "namespace Lang{\n#line 1 \"Source\\Library\\lang.lib\"\nint x = 1; \n\n};"
            )
        );
        assert!(text.contains("#line 1 \"Source\\Command\\b.script\""));

        let (report, built) = check(dir.path(), &layout).unwrap();
        assert_eq!((report.total, report.same), (3, 0));
        assert!(report.changes.iter().all(|(_, c)| *c == Compare::Missing));

        let backup = dir.path().join("backup");
        let written = write_changed(dir.path(), &layout, &built, &backup).unwrap();
        assert_eq!(written.written.len(), 3);
        assert_eq!(written.backup, None, "nothing was replaced");
        assert!(has_build_step(dir.path(), &layout));
        let (report, built) = check(dir.path(), &layout).unwrap();
        assert_eq!(report.same, 3);
        let again = write_changed(dir.path(), &layout, &built, &backup).unwrap();
        assert!(again.written.is_empty());

        // a hand-written target file is never overwritten
        fs::write(dir.path().join("Scripts/Game/Mission/m.script"), "plain").unwrap();
        let (_, built) = check(dir.path(), &layout).unwrap();
        assert!(write_changed(dir.path(), &layout, &built, &backup).is_err());
    }

    /// `EM4_WORKSHOP_TEST_AUBMP=<...\Mods\AUBMP>` checks the real Auenburg mod: every file must
    /// come out byte for byte (skipped without the variable).
    #[test]
    fn real_auenburg() {
        let Some(dir) = std::env::var_os("EM4_WORKSHOP_TEST_AUBMP") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let layout = Layout::default();
        assert!(has_build_step(&dir, &layout));
        let (report, _) = check(&dir, &layout).unwrap();
        eprintln!("{} of {} identical", report.same, report.total);
        assert_eq!(report.changes, Vec::new());
        assert_eq!(report.total, 154);
    }
}
