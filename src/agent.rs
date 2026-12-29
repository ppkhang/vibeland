// Who answers in the Ask tab. Claude has its own file, the others are asked here through their own command line.
use std::env;
use std::ffi::c_void;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Data::Json::{JsonObject, JsonValue};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows::core::h;

use crate::account::{parse, text};
use crate::claude::{self, Answer};
use crate::{cast, settings};

pub const NO_CONSOLE: u32 = 0x0800_0000;
// Without a word from it.
const LONGEST_WAIT: Duration = Duration::from_secs(180);
const LONGEST_ANSWER: usize = 1 << 20;
const LONGEST_COMPLAINT: usize = 1 << 14;
// What it said last can still be on its way when it is gone.
const LAST_WORDS: Duration = Duration::from_millis(500);
const LOOK_AGAIN: Duration = Duration::from_millis(100);
const LONGEST_PROBLEM: usize = 140;
const SIGNED_OUT: [&str; 7] = ["not logged in", "login", "log in", "sign in", "signed out", "unauthorized", "authentication required"];

// The one that is answering now, to stop it when nobody waits for it any more.
static RUNNING: Mutex<Option<Arc<Family>>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
    // A command of their own that gets the question as text and answers in text.
    Other,
}

#[derive(Debug, PartialEq)]
pub enum Heard {
    Piece(String),
    Whole(String),
    // It may still get over this one.
    Problem(String),
    Failed(String),
}

impl Agent {
    pub const ALL: [Agent; 4] = [Agent::Claude, Agent::Codex, Agent::Gemini, Agent::Other];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::Gemini => "Gemini",
            Agent::Other => "Ask",
        }
    }

    // In settings.txt.
    pub fn key(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Gemini => "gemini",
            Agent::Other => "command",
        }
    }

    pub fn invites(self) -> &'static str {
        match self {
            Agent::Claude => "Ask Claude…",
            Agent::Codex => "Ask Codex…",
            Agent::Gemini => "Ask Gemini…",
            Agent::Other => "Ask anything…",
        }
    }

    pub fn install_page(self) -> Option<&'static str> {
        match self {
            Agent::Claude => Some("https://code.claude.com/docs/en/setup"),
            Agent::Codex => Some("https://developers.openai.com/codex/cli"),
            Agent::Gemini => Some("https://antigravity.google/docs/cli/install"),
            Agent::Other => None,
        }
    }

    // Its own app or page, for the button in the corner.
    pub fn home(self) -> Option<(&'static str, &'static str)> {
        match self {
            Agent::Claude => Some(("\\claude.exe", "claude:")),
            Agent::Codex => Some(("", "https://chatgpt.com/codex")),
            Agent::Gemini => Some(("", "https://gemini.google.com")),
            Agent::Other => None,
        }
    }

    // A program that was installed after this one started is not on its path yet, so the usual folders count too.
    pub fn find(self) -> Option<PathBuf> {
        let (name, usual): (&str, &[(&str, &str)]) = match self {
            Agent::Claude => ("claude", &[("USERPROFILE", ".local\\bin"), ("APPDATA", "npm")]),
            Agent::Codex => ("codex", &[("LOCALAPPDATA", "Programs\\OpenAI\\Codex\\bin"), ("APPDATA", "npm")]),
            Agent::Gemini => ("agy", &[("LOCALAPPDATA", "agy\\bin"), ("APPDATA", "npm")]),
            Agent::Other => return None,
        };
        let path = env::var_os("PATH").unwrap_or_default();
        let usual = usual.iter().filter_map(|(base, rest)| Some(PathBuf::from(env::var_os(base)?).join(rest)));
        let folders: Vec<_> = env::split_paths(&path).chain(usual).filter(|folder| folder.is_absolute()).collect();
        ["exe", "cmd"].iter().find_map(|kind| folders.iter().map(|folder| folder.join(format!("{name}.{kind}"))).find(|file| file.is_file()))
    }
}

// shortcut: misses one that is only just starting, it ends by itself or with the next question, count the questions if that ever matters.
pub fn stop() {
    if let Some(family) = RUNNING.lock().unwrap().take() {
        family.stop();
    }
}

pub fn ask(question: &str, tell: impl FnMut(&str)) -> Answer {
    stop();
    let (now, asked) = (settings::now(), format!("{}\n\n{question}", cast::style()));
    match now.agent {
        Agent::Claude => claude::ask(question, tell),
        Agent::Other => ask_command(&now.agent_command, asked, tell),
        agent => match agent.find() {
            Some(program) => ask_program(agent, Command::new(program), asked, LONGEST_WAIT, tell),
            None => Err(format!("{} isn't installed. The settings show where to get it", agent.name())),
        },
    }
}

fn ask_program(agent: Agent, mut program: Command, asked: String, limit: Duration, mut tell: impl FnMut(&str)) -> Answer {
    let (input, hears): (String, fn(&str) -> Option<Heard>) = match agent {
        Agent::Gemini => {
            // Nothing here needs a file, a command or the web.
            let denied = r#"{"permissions":{"deny":["read_file(*)","write_file(*)","command(*)","mcp(*)","read_url(*)","execute_url(*)"]},"toolPermission":"strict"}"#;
            program.args(["--input-format", "stream-json", "--output-format", "stream-json", "--disable-slash-commands", "--settings", denied]);
            let content = JsonValue::CreateStringValue(&asked.into()).and_then(|text| text.Stringify()).unwrap_or_default();
            (format!("{{\"event\":\"user\",\"message\":{{\"content\":{content}}}}}\n"), hears_gemini)
        }
        _ => {
            program.args(["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--sandbox", "read-only"]);
            let quiet = ["approval_policy=never", "web_search=disabled", "cli_auth_credentials_store=auto", "features.shell_tool=false", "features.apps=false", "features.plugins=false", "features.view_image=false", "features.image_generation=false", "agents.enabled=false"];
            program.args(quiet.iter().flat_map(|setting| ["-c", setting])).arg("-");
            (asked, hears_codex)
        }
    };
    let (mut rest, mut said, mut whole, mut problem) = (Vec::new(), String::new(), String::new(), String::new());
    let mut hear = |line: &[u8]| match hears(&String::from_utf8_lossy(line)) {
        Some(Heard::Piece(piece)) => {
            said.push_str(&piece);
            tell(&said);
        }
        Some(Heard::Whole(answer)) => whole = answer,
        Some(Heard::Problem(what)) => problem = what,
        Some(Heard::Failed(what)) => {
            whole.clear();
            said.clear();
            problem = what;
        }
        None => {}
    };
    let ended = run(program, input, limit, |piece| {
        rest.extend_from_slice(piece);
        while let Some(end) = rest.iter().position(|letter| *letter == b'\n') {
            hear(&rest.drain(..=end).collect::<Vec<_>>());
        }
    });
    hear(&rest);
    let answer = if whole.trim().is_empty() { said } else { whole };
    settle(agent.name(), if agent == Agent::Gemini { "agy login" } else { "codex login" }, ended, answer, problem)
}

fn ask_command(command: &str, asked: String, tell: impl FnMut(&str)) -> Answer {
    if command.is_empty() {
        return Err("Type the command to ask in the settings first".into());
    }
    ask_shell(command, asked, LONGEST_WAIT, tell)
}

fn ask_shell(command: &str, asked: String, limit: Duration, mut tell: impl FnMut(&str)) -> Answer {
    let mut shell = Command::new(PathBuf::from(env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\cmd.exe"));
    // The question never becomes part of the command, it is only sent to it.
    shell.raw_arg(format!("/d /s /c \"{command}\""));
    // Python writes in the letters of this Windows otherwise, and stops at the first one it doesn't have.
    shell.envs([("PYTHONUTF8", "1"), ("PYTHONIOENCODING", "utf-8")]);
    let mut said = Vec::new();
    let ended = run(shell, asked, limit, |piece| {
        said.extend_from_slice(piece);
        tell(plain(&said).trim());
    });
    settle("Your command", "", ended, plain(&said), String::new())
}

// What a program said on its way out, and whether it had to be stopped.
struct Ended {
    is_late: bool,
    complaint: String,
}

fn settle(name: &str, login: &str, ended: io::Result<Ended>, answer: String, problem: String) -> Answer {
    let ended = ended.map_err(|problem| match problem.kind() {
        ErrorKind::NotFound => format!("{name} isn't there any more"),
        _ => format!("Couldn't start {name}"),
    })?;
    // Late or not, what was said is worth more than nothing.
    if !answer.trim().is_empty() {
        return Ok(answer.trim().into());
    }
    let what = if problem.trim().is_empty() { &ended.complaint } else { &problem };
    let lower = what.to_lowercase();
    if !login.is_empty() && SIGNED_OUT.iter().any(|sign| lower.contains(sign)) {
        return Err(format!("{name} is signed out. Open a terminal, run: {login}"));
    }
    if ended.is_late && problem.trim().is_empty() {
        return Err(format!("{name} took too long"));
    }
    let words: Vec<char> = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect();
    // A message starts with the reason, a program's complaints end with it.
    let start = if problem.trim().is_empty() { words.len().saturating_sub(LONGEST_PROBLEM) } else { 0 };
    let short: String = words[start..].iter().take(LONGEST_PROBLEM).collect();
    Err(if short.is_empty() { format!("{name} didn't answer") } else { short })
}

// A program and everything it starts, so nothing of it is left when it hangs.
struct Family(HANDLE);

unsafe impl Send for Family {}
unsafe impl Sync for Family {}

impl Family {
    fn of(child: &Child) -> windows::core::Result<Self> {
        unsafe {
            let family = Self(CreateJobObjectW(None, None)?);
            AssignProcessToJobObject(family.0, HANDLE(child.as_raw_handle() as *mut c_void))?;
            Ok(family)
        }
    }

    fn stop(&self) {
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Family {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// An empty folder, so there is nothing in it to read or to follow.
fn folder() -> PathBuf {
    let folder = env::temp_dir().join("Vibeland ask");
    let _ = fs::create_dir_all(&folder);
    folder
}

// Hears it out until it is gone, or silent for too long. Something it started may stay, like the server of ollama.
fn run(mut program: Command, input: String, limit: Duration, mut hear: impl FnMut(&[u8])) -> io::Result<Ended> {
    program.current_dir(folder()).creation_flags(NO_CONSOLE);
    let mut child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let family = match Family::of(&child) {
        Ok(family) => Arc::new(family),
        Err(problem) => {
            let _ = child.kill();
            return Err(problem.into());
        }
    };
    *RUNNING.lock().unwrap() = Some(family.clone());
    let (Some(mut stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        return Err(ErrorKind::BrokenPipe.into());
    };
    // Some answer without reading all of it, that is fine.
    thread::spawn(move || drop(stdin.write_all(input.as_bytes())));
    let (send, pieces) = sync_channel(16);
    thread::spawn(move || pump(stdout, |piece| send.send(piece.to_vec()).is_ok()));
    let complaint = Arc::new(Mutex::new((Instant::now(), Vec::new())));
    let complaints = complaint.clone();
    let complaining = thread::spawn(move || {
        pump(stderr, |piece| {
            let (last, said) = &mut *complaints.lock().unwrap();
            *last = Instant::now();
            said.extend_from_slice(piece);
            let old = said.len().saturating_sub(LONGEST_COMPLAINT);
            said.drain(..old);
            true
        })
    });
    let (mut last, mut heard, mut gone, mut is_open) = (Instant::now(), 0, None, true);
    let is_late = loop {
        if is_open {
            match pieces.recv_timeout(LOOK_AGAIN) {
                Ok(piece) => {
                    (last, heard) = (Instant::now(), heard + piece.len());
                    hear(&piece);
                }
                Err(problem) => is_open = problem == RecvTimeoutError::Timeout,
            }
        } else {
            thread::sleep(LOOK_AGAIN / 5);
        }
        if child.try_wait()?.is_some() && (!is_open || last.max(*gone.get_or_insert_with(Instant::now)).elapsed() > LAST_WORDS) {
            break false;
        }
        // Some only tell how far they are where others complain.
        if last.max(complaint.lock().unwrap().0).elapsed() > limit || heard > LONGEST_ANSWER {
            family.stop();
            break true;
        }
    };
    RUNNING.lock().unwrap().take_if(|running| Arc::ptr_eq(running, &family));
    let since = Instant::now();
    while !complaining.is_finished() && since.elapsed() < LAST_WORDS {
        thread::sleep(LOOK_AGAIN / 5);
    }
    let complaint = plain(&complaint.lock().unwrap().1);
    Ok(Ended { is_late, complaint })
}

fn pump(mut from: impl Read, mut take: impl FnMut(&[u8]) -> bool) {
    let mut piece = [0; 4096];
    while let Ok(length @ 1..) = from.read(&mut piece) {
        if !take(&piece[..length]) {
            return;
        }
    }
}

fn hears_codex(line: &str) -> Option<Heard> {
    let line = parse(line).ok()?;
    match text(&line, "type")?.as_str() {
        "item.completed" => {
            let item = line.GetNamedObject(h!("item")).ok()?;
            (text(&item, "type")? == "agent_message").then(|| text(&item, "text").map(Heard::Whole))?
        }
        "turn.failed" => failure(&line),
        // It goes on after these, but the last one may be the reason it gave up.
        "error" => text(&line, "message").map(Heard::Problem),
        _ => None,
    }
}

fn hears_gemini(line: &str) -> Option<Heard> {
    let line = parse(line).ok()?;
    let kind = text(&line, "event")?;
    let inside = line.GetNamedObject(&kind.as_str().into()).ok()?;
    match kind.as_str() {
        "step_update" if text(&inside, "step_type")? == "agent_response" => text(&inside, "text_delta").map(Heard::Piece),
        "result" => failure(&inside).or_else(|| text(&inside, "response").map(Heard::Whole)),
        _ => None,
    }
}

// An error is an object with a message, or only the message.
fn failure(holder: &JsonObject) -> Option<Heard> {
    let inside = holder.GetNamedObject(h!("error")).ok().and_then(|error| text(&error, "message"));
    inside.or_else(|| text(holder, "error")).filter(|what| !what.is_empty()).map(Heard::Failed)
}

// Older programs write in the code page of this Windows.
fn letters(said: &[u8]) -> String {
    match std::str::from_utf8(said) {
        Ok(said) => said.into(),
        Err(cut) if cut.error_len().is_none() => String::from_utf8_lossy(&said[..cut.valid_up_to()]).into(),
        // One wrong byte between letters that are fine, or a cut one at the start.
        Err(_) if String::from_utf8_lossy(said).chars().any(|letter| !letter.is_ascii() && letter != '\u{fffd}') => String::from_utf8_lossy(said).into(),
        Err(_) => {
            let mut wide = vec![0; said.len()];
            let length = unsafe { MultiByteToWideChar(CP_OEMCP, Default::default(), said, Some(&mut wide)) };
            String::from_utf16_lossy(&wide[..length.max(0) as usize])
        }
    }
}

// Without the colors and moving dots meant for a terminal, and without half a letter at the end.
fn plain(said: &[u8]) -> String {
    let (said, mut clean) = (letters(said), String::new());
    let mut letters = said.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '\u{1b}' if letters.next_if_eq(&'[').is_some() => drop(letters.by_ref().find(|letter| ('@'..='~').contains(letter))),
            '\n' | '\t' => clean.push(letter),
            letter if !letter.is_control() => clean.push(letter),
            _ => {}
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_secs(20);

    fn shell(command: &str, question: &str) -> Answer {
        ask_shell(command, question.into(), SOON, |_| {})
    }

    // A program that only prints what the real one would, whatever it is asked to do.
    fn acts(agent: Agent, name: &str, lines: &[&str], end: &str, limit: Duration) -> (Answer, Vec<String>) {
        let folder = env::temp_dir().join(format!("vibeland-{}-{}-{name}", std::process::id(), agent.key()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("lines.txt"), lines.join("\r\n")).unwrap();
        let script = format!("@echo off\r\nfindstr \"^\" > \"%~dp0asked.txt\"\r\ntype \"%~dp0lines.txt\"\r\n{end}\r\n");
        fs::write(folder.join("act.cmd"), script).unwrap();
        let mut pieces = Vec::new();
        let answer = ask_program(agent, Command::new(folder.join("act.cmd")), "why \"is\" it & <blue> é?".into(), limit, |said| pieces.push(said.into()));
        let asked = fs::read_to_string(folder.join("asked.txt")).unwrap_or_default();
        assert!(limit < SOON || asked.contains("& <blue>"), "asked {asked}");
        let _ = fs::remove_dir_all(folder);
        (answer, pieces)
    }

    #[test]
    fn codex_tells_its_last_message_or_why_not() {
        let said = [
            r#"{"type":"thread.started","thread_id":"1"}"#,
            "not json",
            r#"{"type":"item.completed","item":{"type":"reasoning","text":"hm"}}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Let me see."}}"#,
            r#"{"type":"error","message":"Reconnecting"}"#,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Light \u00e9 scatters."}}"#,
        ];
        assert_eq!(acts(Agent::Codex, "whole", &said, "", SOON).0, Ok("Light é scatters.".into()));
        let failed = [r#"{"type":"turn.failed","error":{"message":"The usage limit was reached"}}"#];
        assert_eq!(acts(Agent::Codex, "failed", &failed, "exit /b 1", SOON).0, Err("The usage limit was reached".into()));
        let both = [said[3], failed[0]];
        assert_eq!(acts(Agent::Codex, "both", &both, "exit /b 1", SOON).0, Err("The usage limit was reached".into()));
        let long = format!(r#"{{"type":"turn.failed","error":{{"message":"unexpected status 503: overloaded, cf-ray: 9a4401bc {}"}}}}"#, "x".repeat(200));
        assert!(acts(Agent::Codex, "long", &[&long], "", SOON).0.unwrap_err().starts_with("unexpected status 503: overloaded"));
        let out = acts(Agent::Codex, "out", &[""], "echo Not logged in 1>&2 & exit /b 1", SOON).0;
        assert_eq!(out, Err("Codex is signed out. Open a terminal, run: codex login".into()));
        assert_eq!(acts(Agent::Codex, "silent", &[""], "", SOON).0, Err("Codex didn't answer".into()));
    }

    #[test]
    fn gemini_answers_piece_by_piece() {
        let said = [
            r#"{"event":"step_update","step_update":{"step_type":"tool_call","text_delta":"no"}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"Blue "}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"light."}}"#,
        ];
        let whole = r#"{"event":"result","result":{"status":"success","response":"Blue light."}}"#;
        let (answer, pieces) = acts(Agent::Gemini, "whole", &[&said[..], &[whole]].concat(), "", SOON);
        assert_eq!((answer, pieces), (Ok("Blue light.".into()), vec!["Blue ".into(), "Blue light.".into()]));
        assert_eq!(acts(Agent::Gemini, "cut", &said, "", SOON).0, Ok("Blue light.".into()));
        let failed = r#"{"event":"result","result":{"status":"error","response":"","error":"Please sign in"}}"#;
        assert_eq!(acts(Agent::Gemini, "out", &[failed], "", SOON).0, Err("Gemini is signed out. Open a terminal, run: agy login".into()));
    }

    #[test]
    fn a_program_that_hangs_is_stopped_with_all_it_started() {
        let start = Instant::now();
        let answer = acts(Agent::Codex, "hangs", &[""], "ping -n 60 127.0.0.1 >nul", Duration::from_secs(2)).0;
        assert_eq!(answer, Err("Codex took too long".into()));
        assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
        assert_eq!(ask_shell("ping -n 60 127.0.0.1 >nul", String::new(), Duration::from_secs(1), |_| {}), Err("Your command took too long".into()));
    }

    #[test]
    fn an_answer_counts_even_when_something_stays_behind() {
        let start = Instant::now();
        // The ping keeps the output open, like the server ollama starts.
        let answer = ask_shell("echo Blue light&& start /b cmd /c \"ping -n 8 127.0.0.1 >nul\"", String::new(), SOON, |_| {});
        assert_eq!((answer, start.elapsed() < Duration::from_secs(5)), (Ok("Blue light".into()), true));
        // Talks where others complain, for longer than it may be silent.
        let slow = "(ping -n 5 127.0.0.1 1>&2)&& echo Blue";
        assert_eq!(ask_shell(slow, String::new(), Duration::from_secs(3), |_| {}), Ok("Blue".into()));
        assert_eq!(ask_shell("echo Blue&& ping -n 60 127.0.0.1 >nul", String::new(), Duration::from_secs(1), |_| {}), Ok("Blue".into()));
    }

    #[test]
    fn an_own_command_gets_the_question_and_only_that() {
        assert_eq!(shell("findstr /n \"^\"", "why & how | \"so\"?\nsecond"), Ok("1:why & how | \"so\"?\r\n2:second".replace('\r', "")));
        assert_eq!(shell("echo one&& echo \"two  words\"", ""), Ok("one\n\"two  words\"".into()));
        assert!(shell("no-such-program-here", "x").unwrap_err().contains("no-such-program-here"));
        assert_eq!(shell("echo Error: model not found 1>&2", ""), Err("Error: model not found".into()));
        assert_eq!(shell("exit 3", ""), Err("Your command didn't answer".into()));
        // More than fits into the pipe, to a program that never reads it.
        assert_eq!(shell("echo fine", &"long ".repeat(40_000)), Ok("fine".into()));
        assert!(ask_command("", String::new(), |_| {}).is_err());
    }

    #[test]
    fn nothing_meant_for_a_terminal_is_shown() {
        assert_eq!(plain("\u{1b}[?25l\u{1b}[2K⠙ Blue\r\n\u{1b}[1mlight\u{1b}[0m".as_bytes()), "⠙ Blue\nlight");
        assert_eq!(plain(&"é".as_bytes()[..1]), "");
        assert_eq!(plain(b"\x1b["), "");
        assert!(plain(&"\u{2819} L\u{1ed7}i".as_bytes()[1..]).ends_with(" L\u{1ed7}i"));
        assert!(plain(b"Caf\x82 is fine").ends_with(" is fine") && !plain(b"Caf\x82 is fine").contains('\u{fffd}'));
    }

    #[test]
    #[ignore = "looks for the real ones"]
    fn finds_what_is_installed() {
        Agent::ALL.into_iter().for_each(|agent| println!("{} {:?}", agent.name(), agent.find()));
    }
}
