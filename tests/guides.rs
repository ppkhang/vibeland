// The guides for AI agents name files, functions and constants. This fails when one of them is gone, so no guide sends anyone looking for it.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

// Written by the app or the build, so they are not in this folder.
const WRITTEN: [&str; 7] = ["settings.txt", "shelf.txt", "buddy.txt", "BUDDY.md", "target", ".exe", "Cargo.toml"];
// From Windows, Rust or its crates. The code still has to use them.
const ELSEWHERE: [&str; 22] = [
    "HWND", "WM_APP", "WM_TIMER", "WM_HOTKEY", "WM_MOUSEMOVE", "WM_KILLFOCUS", "RegisterHotKey", "UnregisterHotKey", "SetCapture", "MOD_NOREPEAT",
    "MOD_ALT", "VK_F10", "CoInitializeEx", "None", "String", "Option", "windows", "clamp", "windres", "unwrap_or", "println", "VIBELAND_UPDATES",
];
// Made up in the guides, for the examples.
const EXAMPLES: [&str; 5] = ["Water", "water", "src/water.rs", "draw_water", "dots = off"];
// Words of Rust, of the commands and of the text files.
const WORDS: [&str; 21] =
    ["match", "let", "self", "mod", "false", "true", "return", "static", "main", "_", "command", "name", "logo", "clear", "svg", "it", "if", "else", "localhost", "terminal", "dlltool"];

#[derive(Default)]
struct Code {
    // Everything with a name, in each file.
    files: HashMap<String, HashSet<String>>,
    // What belongs to a type: variants, fields and functions.
    members: HashMap<String, HashSet<String>>,
}

fn word(text: &str) -> &str {
    let end = text.find(|letter: char| !letter.is_alphanumeric() && letter != '_').unwrap_or(text.len());
    &text[..end]
}

// shortcut: leans on rustfmt's layout, where a type or impl ends with a brace at the start of a line. Use a real parser if that changes.
fn learn(code: &mut Code, file: &str, text: &str) {
    let mut names = HashSet::new();
    let mut inside: Option<(String, bool)> = None;
    for line in text.lines() {
        let bare = line.trim_start().trim_start_matches("pub ").trim_start_matches("unsafe ");
        for (at, _) in line.match_indices(|letter: char| letter.is_alphabetic()) {
            let is_start = line[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric() && before != '_');
            for kind in ["fn ", "const ", "static ", "struct ", "enum ", "mod ", "type ", "let ", "let mut ", "let Some("] {
                if let Some(rest) = line[at..].strip_prefix(kind).filter(|_| is_start) {
                    let name = word(rest).to_string();
                    if let Some((owner, _)) = inside.as_ref().filter(|_| kind == "fn " || kind == "const ") {
                        code.members.entry(owner.clone()).or_default().insert(name.clone());
                    }
                    names.insert(name);
                }
            }
        }
        if line.starts_with('}') {
            inside = None;
        }
        // A field or a variant, one step in.
        if let Some((owner, true)) = &inside
            && line.starts_with("    ")
            && !line.starts_with("     ")
        {
            code.members.entry(owner.clone()).or_default().insert(word(bare).into());
            names.insert(word(bare).into());
        }
        if !line.starts_with(' ') && line.ends_with('{') {
            let is_type = bare.starts_with("struct ") || bare.starts_with("enum ");
            if is_type {
                inside = Some((word(&bare[bare.find(' ').unwrap() + 1..]).into(), true));
            } else if bare.starts_with("impl") {
                let last = bare.trim_end_matches(" {").rsplit(' ').next().unwrap();
                inside = Some((word(last.trim_end_matches("_Impl")).into(), false));
            }
        }
    }
    code.files.insert(file.into(), names);
}

fn code() -> Code {
    let mut code = Code::default();
    for file in fs::read_dir("src").unwrap().flatten().map(|file| file.path()).filter(|file| file.extension().is_some_and(|kind| kind == "rs")) {
        learn(&mut code, file.file_stem().unwrap().to_str().unwrap(), &fs::read_to_string(&file).unwrap());
    }
    code
}

fn guides() -> Vec<(String, String)> {
    let mut files: Vec<_> = fs::read_dir("guides").unwrap().flatten().map(|file| file.path()).collect();
    files.push("AGENTS.md".into());
    files.sort();
    files.into_iter().filter_map(|file| Some((file.to_str()?.replace('\\', "/"), fs::read_to_string(&file).ok()?))).collect()
}

// Without the blocks of code: those hold what the reader is about to write.
fn prose(text: &str) -> String {
    let mut is_code = false;
    let lines = text.lines().filter(|line| {
        let is_fence = line.starts_with("```");
        is_code ^= is_fence;
        !is_code && !is_fence
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn is_known(code: &Code, all: &str, span: &str) -> bool {
    if EXAMPLES.contains(&span) || Path::new(span).exists() {
        return true;
    }
    if let Some((name, _)) = span.split_once(" = ") {
        return code.files["settings"].contains(name) || all.contains(&format!("\"{}\"", name.to_lowercase()));
    }
    if span.contains([' ', '"', '\\', '#', '%', '-', '<', '[', '|', '=']) {
        return true;
    }
    if span.contains('/') || [".rs", ".md", ".txt", ".toml", ".ico", ".exe", ".py"].iter().any(|ending| span.ends_with(ending)) {
        let is_buddy = Path::new("src/buddies").join(span).exists();
        return span.starts_with("http") || span.starts_with('.') || is_buddy || WRITTEN.iter().any(|written| span.contains(written));
    }
    let name = span.trim_start_matches('&').trim_start_matches("self.").trim_end_matches('!');
    let name = name.split(['(', '{', '.']).next().unwrap();
    if name.is_empty() || name.starts_with(|letter: char| letter.is_ascii_digit() || letter == '.') || WORDS.contains(&name) {
        return true;
    }
    if let Some((owner, member)) = name.rsplit_once("::") {
        let owner = owner.rsplit("::").next().unwrap();
        let file = if owner == "cast" { "bare" } else { owner };
        let has = |names: Option<&HashSet<String>>| names.is_some_and(|names| names.contains(member));
        let is_default = member == "default" && code.members.contains_key(owner);
        return is_default || has(code.members.get(owner)) || has(code.files.get(file));
    }
    let is_used = ELSEWHERE.contains(&name) && all.contains(name);
    is_used || code.files.contains_key(name) || code.files.values().any(|names| names.contains(name))
}

// The way GitHub makes a link out of a heading.
fn anchors(text: &str) -> HashSet<String> {
    let headings = prose(text);
    let headings = headings.lines().filter(|line| line.starts_with('#')).map(|line| line.trim_start_matches('#').trim().to_lowercase());
    headings.map(|line| line.chars().filter(|letter| letter.is_alphanumeric() || " -_".contains(*letter)).collect::<String>().replace(' ', "-")).collect()
}

#[test]
fn everything_the_guides_name_is_there() {
    let code = code();
    let mut all: String = fs::read_to_string("build.rs").unwrap();
    for file in code.files.keys() {
        all += &fs::read_to_string(format!("src/{file}.rs")).unwrap();
    }
    let mut missing = Vec::new();
    for (guide, text) in guides() {
        for span in prose(&text).split('`').skip(1).step_by(2).filter(|span| !is_known(&code, &all, span)) {
            missing.push(format!("{guide}: {span}"));
        }
    }
    assert!(missing.is_empty(), "These are not in the code any more. Change the guide:\n{}", missing.join("\n"));
}

#[test]
fn links_lead_somewhere() {
    let mut broken = Vec::new();
    for (guide, text) in guides() {
        for link in prose(&text).split("](").skip(1).filter_map(|rest| rest.split(')').next()).filter(|link| !link.starts_with("http")) {
            let (file, anchor) = link.split_once('#').unwrap_or((link, ""));
            let file = if file.is_empty() { Path::new(&guide).into() } else { Path::new(&guide).parent().unwrap().join(file) };
            let is_there = fs::read_to_string(file).is_ok_and(|text| anchor.is_empty() || anchors(&text).contains(anchor));
            if !is_there {
                broken.push(format!("{guide}: {link}"));
            }
        }
    }
    assert!(broken.is_empty(), "These links lead nowhere:\n{}", broken.join("\n"));
}

#[test]
fn every_file_is_on_the_map() {
    let map = fs::read_to_string("guides/code-map.md").unwrap();
    let mut files: Vec<_> = code().files.into_keys().map(|file| format!("src/{file}.rs")).filter(|file| !map.contains(file)).collect();
    files.sort();
    assert!(files.is_empty(), "guides/code-map.md doesn't say what these are for: {files:?}");
}

#[test]
fn a_wrong_name_is_noticed() {
    let (code, all) = (code(), String::from("HWND"));
    for right in ["src/main.rs", "Tab::Music", "Canvas::fill", "retarget", "settings::file", "HWND"] {
        assert!(is_known(&code, &all, right), "{right}");
    }
    for wrong in ["src/nothing.rs", "Tab::Nothing", "Canvas::nothing", "do_nothing", "settings::nothing", "WM_TIMER"] {
        assert!(!is_known(&code, &all, wrong), "{wrong}");
    }
}
