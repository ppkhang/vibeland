use std::env::temp_dir;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use windows::Data::Json::JsonValue;
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::core::{PCWSTR, h};

use crate::account::{parse, text};
use crate::agent::{Agent, Heard, NO_CONSOLE};
use crate::cast;

const UNICODE_TEXT: u32 = 13;
pub type Answer = Result<String, String>;

pub struct News {
    pub asked: u32,
    pub answer: Answer,
    pub is_whole: bool,
}

pub static ANSWER: Mutex<Option<News>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
static READY: Mutex<Option<Child>> = Mutex::new(None);

pub fn with_past(past: &[(String, String)], question: &str) -> String {
    if past.is_empty() {
        return question.into();
    }
    let past: String = past.iter().map(|(asked, answer)| format!("Me: {asked}\nYou: {answer}\n")).collect();
    format!("Our chat so far:\n{past}\nAnswer only this new message, using the chat if it refers to it:\n{question}")
}

pub fn keep_ready(wanted: bool) {
    if WANTED.swap(wanted, Ordering::Relaxed) != wanted {
        thread::spawn(prepare);
    }
}

fn prepare() {
    let mut ready = READY.lock().unwrap();
    if !WANTED.load(Ordering::Relaxed) {
        if let Some(mut claude) = ready.take() {
            let _ = claude.kill();
            let _ = claude.wait();
        }
    } else if ready.is_none() {
        *ready = start().ok();
    }
}

fn start() -> io::Result<Child> {
    Command::new(Agent::Claude.find().unwrap_or("claude".into()))
        .args(["-p", "--model", "sonnet", "--tools", "", "--safe-mode", "--strict-mcp-config"])
        .args(["--no-session-persistence", "--system-prompt", &cast::style()])
        .args(["--input-format", "stream-json", "--output-format", "stream-json"])
        .args(["--include-partial-messages", "--verbose"])
        .current_dir(temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_CONSOLE)
        .spawn()
}

pub fn ask(question: &str, mut tell: impl FnMut(&str)) -> Answer {
    let ready = READY.lock().unwrap().take();
    let early = ready.and_then(|claude| talk(claude, question, &mut tell).ok().flatten());
    let answer = match early {
        Some(answer) => Ok(Some(answer)),
        None => start().and_then(|claude| talk(claude, question, &mut tell)),
    };
    thread::spawn(prepare);
    match answer {
        Ok(answer) => readable(&answer.unwrap_or_default()),
        Err(problem) if problem.kind() == ErrorKind::NotFound => Err("Claude Code isn't installed".into()),
        Err(_) => Err("Couldn't reach Claude".into()),
    }
}

fn talk(mut claude: Child, question: &str, tell: &mut impl FnMut(&str)) -> io::Result<Option<String>> {
    let question = JsonValue::CreateStringValue(&question.into()).and_then(|text| text.Stringify())?;
    if let Some(mut input) = claude.stdin.take() {
        writeln!(input, r#"{{"type":"user","message":{{"role":"user","content":{question}}}}}"#)?;
    }
    let (mut said, mut answer) = (String::new(), None);
    for line in claude.stdout.take().into_iter().flat_map(|output| BufReader::new(output).lines()) {
        match heard(&line?) {
            Some(Heard::Piece(piece)) => {
                said.push_str(&piece);
                tell(&said);
            }
            Some(Heard::Whole(whole)) => answer = Some(whole),
            _ => {}
        }
    }
    claude.wait()?;
    Ok(answer)
}

fn heard(line: &str) -> Option<Heard> {
    let line = parse(line).ok()?;
    match text(&line, "type")?.as_str() {
        "stream_event" => {
            let delta = line.GetNamedObject(h!("event")).ok()?.GetNamedObject(h!("delta")).ok()?;
            text(&delta, "text").map(Heard::Piece)
        }
        "result" => Some(Heard::Whole(text(&line, "result").unwrap_or_default())),
        _ => None,
    }
}

fn readable(answer: &str) -> Answer {
    match answer.trim() {
        "" => Err("Claude didn't answer".into()),
        problem if problem.starts_with("Failed to authenticate") || problem.starts_with("Not logged in") => {
            Err("Claude is signed out. Open a terminal, run: claude auth login".into())
        }
        answer => Ok(answer.into()),
    }
}

pub fn pasted() -> Vec<u16> {
    let mut text = Vec::new();
    unsafe {
        if OpenClipboard(None).is_err() {
            return text;
        }
        if let Ok(data) = GetClipboardData(UNICODE_TEXT) {
            let data = HGLOBAL(data.0);
            let start = GlobalLock(data) as *const u16;
            if !start.is_null() {
                text = PCWSTR(start).as_wide().to_vec();
                let _ = GlobalUnlock(data);
            }
        }
        let _ = CloseClipboard();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_out_claude_says_what_to_do() {
        let signed_out = readable("Failed to authenticate: this login reached its time limit");
        assert!(signed_out.unwrap_err().contains("claude auth login"));
        assert_eq!(readable("  \n"), Err("Claude didn't answer".into()));
        assert_eq!(readable("Blue light scatters.\n"), Ok("Blue light scatters.".into()));
    }

    #[test]
    fn hears_pieces_and_the_whole_answer() {
        let piece = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Blue \u00e9"}}}"#;
        let thought = r#"{"type":"stream_event","event":{"delta":{"type":"thinking_delta","thinking":"hm"}}}"#;
        assert_eq!(heard(piece), Some(Heard::Piece("Blue é".into())));
        assert_eq!(heard(thought), None);
        assert_eq!(heard(r#"{"type":"result","result":"Blue."}"#), Some(Heard::Whole("Blue.".into())));
        assert_eq!(heard("not json"), None);
    }

    #[test]
    #[ignore = "asks the real Claude"]
    fn a_ready_claude_answers_fast() {
        keep_ready(true);
        for question in ["why is the sky \"blue\"?", "what is rain"] {
            thread::sleep(std::time::Duration::from_secs(5));
            let (start, mut first) = (std::time::Instant::now(), None);
            let answer = ask(question, |_| first = first.or(Some(start.elapsed())));
            println!("first {first:?}, all {:?}: {answer:?}", start.elapsed());
            assert!(answer.is_ok());
        }
        keep_ready(false);
        thread::sleep(std::time::Duration::from_secs(1));
        assert!(READY.lock().unwrap().is_none());
    }

    #[test]
    fn the_past_comes_before_the_question() {
        assert_eq!(with_past(&[], "why"), "why");
        let past = [("sky?".into(), "Blue.".into()), ("sun?".into(), "Hot.".into())];
        let asked = with_past(&past, "why");
        assert!(asked.contains("Me: sky?\nYou: Blue.\nMe: sun?\nYou: Hot.\n") && asked.ends_with("\nwhy"));
    }
}