// Who stands in the Ask tab when it is not Clawd. All of them are text files like the ones in buddies/,
// guide.md there tells people's own AI agents how to write one.
use std::collections::HashMap;

use crate::canvas::{Canvas, Rect, fade};
use crate::clawd::{CUSHIONS, Critter, GRAPHITE, HEADPHONES, LEFT, Mood, PINK, draw_floating};
use crate::pixels::paint;
use crate::ASK_BOX;

pub const BOX: &str = include_str!("buddies/box.txt");
pub const CODEY: &str = include_str!("buddies/codey.txt");
pub const SPARK: &str = include_str!("buddies/spark.txt");
pub const GUIDE: &str = include_str!("buddies/guide.md");
pub const FILE: &str = "buddy.txt";

const MOODS: [&str; 6] = ["happy", "thinking", "typing", "talking", "asleep", "music"];
const WIDEST: usize = 16;
const TALLEST: usize = 20;
const MIDDLE: f32 = LEFT + 24.0;
const NOTHING: u8 = b'.';
const EYE: u8 = b'E';
// Nobody can use these in a file of their own, the colors follow the island.
const BAND: u8 = b'1';
const CUSHION: u8 = b'2';

type Rows = Vec<Vec<u8>>;

#[derive(Clone, Copy, PartialEq)]
enum Eyes {
    Open(i32, i32),
    Closed,
    Happy,
}

pub struct Buddy {
    pub name: String,
    pub hello: String,
    pub thinking: String,
    pub asleep: String,
    pub talks_like: String,
    floats: bool,
    pixel: f32,
    colors: HashMap<u8, u32>,
    picture: Rows,
    moods: HashMap<String, Rows>,
    // One wider on both sides and one taller than the picture.
    headphones: Rows,
    // Made for every picture, not only for the first one.
    has_own_headphones: bool,
}

fn color(value: &str) -> Option<u32> {
    let digits = value.strip_prefix('#').filter(|digits| digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()))?;
    u32::from_str_radix(digits, 16).ok()
}

fn ends(row: &[u8]) -> Option<(usize, usize)> {
    Some((row.iter().position(|key| *key != NOTHING)?, row.iter().rposition(|key| *key != NOTHING)?))
}

// The upper half of every eye.
fn eyes(rows: &Rows) -> Vec<(usize, usize)> {
    let is_eye = |x: usize, y: usize| rows[y][x] == EYE;
    let spots = (0..rows.len()).flat_map(|y| (0..rows[y].len()).map(move |x| (x, y)));
    spots.filter(|(x, y)| is_eye(*x, *y) && (*y == 0 || !is_eye(*x, *y - 1))).collect()
}

// On top of the row the head starts in, down its sides and over the ears.
fn headphones(rows: &Rows, head: usize) -> Rows {
    let (wide, tall) = (rows[0].len(), rows.len());
    let mut worn = vec![vec![NOTHING; wide + 2]; tall + 1];
    let ear = eyes(rows).first().map_or(head + 3, |(_, y)| *y).min(tall - 1);
    let Some((mut left, mut right)) = ends(&rows[head]) else {
        return worn;
    };
    worn[head][left + 1..=right + 1].fill(BAND);
    for y in head..ear.saturating_sub(1) {
        let Some((first, last)) = ends(&rows[y]) else {
            continue;
        };
        for x in (first..left + 2).chain(right + 1..last + 3) {
            if x == 0 || rows[y].get(x - 1).is_none_or(|key| *key == NOTHING) {
                worn[y + 1][x] = BAND;
            }
        }
        (left, right) = (first, last);
    }
    if let Some((first, last)) = ends(&rows[ear]) {
        for y in ear..(ear + 4).min(tall + 1) {
            for (outer, inner) in [(first, first + 1), (last + 2, last + 1)] {
                worn[y][outer] = if (ear + 1..ear + 3).contains(&y) { CUSHION } else { BAND };
                worn[y][inner] = BAND;
            }
        }
    }
    worn
}

impl Buddy {
    // What is wrong is told with the line it is in, so an agent can fix it.
    pub fn read(text: &str, is_own: bool) -> Result<Self, String> {
        let mut words: HashMap<&str, String> = HashMap::new();
        let mut colors = HashMap::new();
        let mut pictures: Vec<(usize, String, Rows)> = Vec::new();
        let (mut is_drawing, mut floats, mut head, mut pixel) = (false, false, None, 3.0);
        let wrong = |line: usize, what: &str| Err(format!("{FILE}, line {line}: {what}"));
        for (line, text) in text.trim_start_matches('\u{feff}').lines().enumerate().map(|(place, text)| (place + 1, text.trim())) {
            if text.is_empty() {
                is_drawing = false;
                continue;
            }
            if let Some((_, _, rows)) = pictures.last_mut().filter(|_| is_drawing) {
                rows.push(text.bytes().collect());
                continue;
            }
            if text.starts_with("//") {
                continue;
            }
            let lower = text.to_lowercase();
            if let Some(mood) = lower.strip_prefix("picture").map(str::trim).filter(|_| !text.contains('=')) {
                if is_own && !mood.is_empty() && !MOODS.contains(&mood) {
                    return wrong(line, &format!("there is no mood called {mood}"));
                }
                if pictures.iter().any(|(_, name, _)| name == mood) {
                    return wrong(line, "this picture is in here twice");
                }
                pictures.push((line, mood.into(), Rows::new()));
                is_drawing = true;
                continue;
            }
            let Some((name, value)) = text.split_once('=').map(|(name, value)| (name.trim(), value.trim())) else {
                return wrong(line, "this should be name = value");
            };
            if let &[letter] = name.as_bytes() {
                match color(value) {
                    _ if letter == EYE => return wrong(line, "E is the eye, its color is called eyes"),
                    _ if !letter.is_ascii_alphabetic() => return wrong(line, "only letters can be colors"),
                    Some(color) => drop(colors.insert(letter, color)),
                    None => return wrong(line, "a color looks like #D9D3C4"),
                }
                continue;
            }
            let name = name.to_lowercase();
            let longest = if name == "talks like" { 200 } else { 60 };
            match name.as_str() {
                "name" | "hello" | "thinking" | "asleep" | "talks like" => {
                    if value.chars().count() > longest {
                        return wrong(line, &format!("this is longer than {longest} letters"));
                    }
                    let name = ["name", "hello", "thinking", "asleep", "talks like"].into_iter().find(|known| *known == name).unwrap_or_default();
                    words.insert(name, value.into());
                }
                "floats" => match value.to_lowercase().as_str() {
                    "yes" => floats = true,
                    "no" => floats = false,
                    _ => return wrong(line, "floats is yes or no"),
                },
                "head" => match value.parse() {
                    Ok(row) if row > 0 => head = Some((line, row)),
                    _ => return wrong(line, "head is the number of a row, from 1"),
                },
                "eyes" => match color(value) {
                    Some(color) => drop(colors.insert(EYE, color)),
                    None => return wrong(line, "a color looks like #8DF0B4"),
                },
                "pixel" if !is_own => pixel = value.parse().unwrap_or(pixel),
                _ => return wrong(line, &format!("there is nothing called {name}")),
            }
        }
        let Some((_, _, first)) = pictures.iter().find(|(_, mood, _)| mood.is_empty()) else {
            return Err(format!("{FILE} has no picture in it"));
        };
        let (wide, tall) = (first.first().map_or(0, Vec::len), first.len());
        for (start, mood, rows) in &pictures {
            let size = if mood == "headphones" { (wide + 2, tall + 1) } else { (wide, tall) };
            if rows.is_empty() {
                return wrong(*start, "there are no rows under this picture");
            }
            if is_own && rows.len() > TALLEST {
                return wrong(start + TALLEST + 1, &format!("a picture has {TALLEST} rows or less"));
            }
            for (y, row) in rows.iter().enumerate() {
                let line = start + 1 + y;
                if is_own && row.len() > WIDEST {
                    return wrong(line, &format!("this row is {} wide, {WIDEST} is the most", row.len()));
                }
                if row.len() != size.0 {
                    return wrong(line, &format!("this row is {} wide, the first one is {}", row.len(), size.0));
                }
                if let Some(key) = row.iter().find(|key| **key != NOTHING && !colors.contains_key(key) && (is_own || !key.is_ascii_digit())) {
                    let name = if *key == EYE { "eyes".into() } else { char::from(*key).to_string() };
                    return wrong(line, &format!("there is no color for {name}"));
                }
            }
            if rows.len() != size.1 {
                return wrong(*start, &format!("this picture has {} rows, the first one has {}", rows.len(), size.1));
            }
        }
        let is_body = |x: Option<usize>, y: usize| x.and_then(|x| first[y].get(x)).is_some_and(|key| *key != NOTHING && *key != EYE);
        let start = pictures.iter().find(|(_, mood, _)| mood.is_empty()).map_or(0, |(start, ..)| *start);
        for (x, y) in eyes(first) {
            let is_two_tall = first.get(y + 1).is_some_and(|row| row[x] == EYE) && first.get(y + 2).is_none_or(|row| row[x] != EYE);
            if !is_two_tall {
                return wrong(start + 1 + y, "an eye is one E with one more E right under it");
            }
            let has_room = (y..y + 2).all(|y| is_body(x.checked_sub(1), y) && is_body(Some(x + 1), y)) && y > 0 && is_body(Some(x), y - 1);
            if !has_room {
                return wrong(start + 1 + y, "an eye needs body left, right and above it");
            }
            if first[y].get(x + 2) == Some(&EYE) {
                return wrong(start + 1 + y, "there should be two pixels between the eyes");
            }
        }
        let Some(top) = first.iter().position(|row| ends(row).is_some()) else {
            return wrong(start, "this picture is empty");
        };
        let (line, head) = head.unwrap_or((start, top + 1));
        if head > tall || ends(&first[head - 1]).is_none() {
            return wrong(line, "head is not a row of the picture with something in it");
        }
        let mut word = |name: &str, usual: &str| words.remove(name).filter(|word| !word.is_empty()).unwrap_or(usual.into());
        let picture = first.clone();
        let mut moods: HashMap<String, Rows> = pictures.into_iter().map(|(_, mood, rows)| (mood, rows)).collect();
        moods.remove("");
        let own_headphones = moods.remove("headphones");
        Ok(Self {
            name: word("name", "Buddy"),
            hello: word("hello", "Hi! Ask me something."),
            thinking: word("thinking", "Hmm…"),
            asleep: word("asleep", "Zzz…"),
            talks_like: word("talks like", ""),
            floats,
            pixel,
            colors,
            has_own_headphones: own_headphones.is_some(),
            headphones: own_headphones.unwrap_or_else(|| headphones(&picture, head - 1)),
            picture,
            moods,
        })
    }

    pub fn tall(&self) -> f32 {
        self.picture.len() as f32 * self.pixel
    }

    pub fn area(&self) -> Rect {
        let above = if self.floats { 3.0 * self.pixel } else { 0.0 };
        Rect::new(LEFT - 4.0, ASK_BOX.y - self.tall() - above - 2.0, 56.0, self.tall() + above + 2.0)
    }

    // The picture for this moment, with one empty column on both sides and one empty row on top.
    fn blocks(&self, mood: &str, eyes_now: Eyes, has_music: bool) -> Vec<String> {
        let blink = self.moods.get("blink").filter(|_| mood.is_empty() && eyes_now == Eyes::Closed);
        let drawn = self.moods.get(mood).or(blink);
        let rows = drawn.unwrap_or(&self.picture);
        let mut blocks = vec![vec![NOTHING; rows[0].len() + 2]];
        blocks.extend(rows.iter().map(|row| [&[NOTHING], row.as_slice(), &[NOTHING]].concat()));
        let spots = if drawn.is_none() { eyes(rows) } else { Vec::new() };
        for (x, y) in &spots {
            for y in [y + 1, y + 2] {
                blocks[y][x + 1] = blocks[y][*x];
            }
        }
        if has_music && (drawn.is_none() || self.has_own_headphones) {
            for (row, worn) in blocks.iter_mut().zip(&self.headphones) {
                row.iter_mut().zip(worn).filter(|(_, worn)| **worn != NOTHING).for_each(|(key, worn)| *key = *worn);
            }
        }
        // Asleep it sinks a little: the row under the eyes goes away.
        let mut sunk = 0;
        if mood == "asleep" && let Some((_, y)) = spots.first().filter(|(_, y)| y + 3 < rows.len()) {
            blocks.remove(y + 3);
            blocks.insert(0, vec![NOTHING; rows[0].len() + 2]);
            sunk = 1;
        }
        let middle = rows[0].len() / 2;
        for (x, y) in spots {
            let (left, top) = (x as i32 + 1, y as i32 + 1 + sunk);
            let dots: &[(i32, i32)] = match eyes_now {
                Eyes::Open(across, down) => &[(across, down), (across, down + 1)],
                Eyes::Closed if x < middle => &[(-1, 1), (0, 1)],
                Eyes::Closed => &[(0, 1), (1, 1)],
                Eyes::Happy => &[(0, 0), (-1, 1), (1, 1)],
            };
            for (across, down) in dots {
                let spot = blocks.get_mut((top + down) as usize).and_then(|row| row.get_mut((left + across) as usize));
                if let Some(key) = spot.filter(|key| **key != NOTHING) {
                    *key = EYE;
                }
            }
        }
        blocks.into_iter().map(|row| row.into_iter().map(char::from).collect()).collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, canvas: &Canvas, left: f32, critter: &Critter, mood: Mood, pointer: (f32, f32), has_music: bool, ink: u32, opacity: f32) {
        let time = critter.time();
        // Everything moves in whole pixels.
        let turn = |a_second: f32, of: i32| (time * a_second) as i32 % of;
        let shift = critter.shift();
        let toward = |distance: f32| if distance.abs() < 30.0 { 0 } else { distance.signum() as i32 };
        let look = (toward(pointer.0 - MIDDLE), toward(pointer.1 - ASK_BOX.y + self.tall() / 2.0).min(0));
        let open = if time % 3.7 < 0.13 { Eyes::Closed } else { Eyes::Open(look.0, look.1) };
        let (picture, eyes, lean, lift, floating) = match mood {
            _ if critter.is_held() => ("", Eyes::Open(0, -1), 0, 0, None),
            Mood::Calm => ("", open, 0, 0, None),
            Mood::Asleep => ("asleep", Eyes::Closed, 0, 0, Some(("z", ink))),
            Mood::Dancing => ("music", open, [0, 1, 0, -1][turn(4.0, 4) as usize], turn(4.0, 2), Some(("♪", ink))),
            Mood::Typing => ("typing", Eyes::Open(0, 1), 0, if critter.is_tapping() { turn(14.0, 2) } else { 0 }, None),
            Mood::Thinking => ("thinking", Eyes::Open(turn(0.8, 2), -1), 0, turn(2.5, 2), None),
            Mood::Talking => ("talking", open, 0, turn(6.0, 2), None),
            Mood::Jumping => ("happy", Eyes::Happy, 0, (critter.jump() * 3.0).round() as i32, None),
            Mood::Loved => ("happy", Eyes::Happy, turn(3.0, 2), 0, Some(("♥", PINK))),
            Mood::Dizzy => ("", Eyes::Open(turn(8.0, 3) - 1, 0), turn(5.0, 3) - 1, 0, None),
        };
        let blocks = self.blocks(picture, eyes, has_music);
        let lift = lift + if self.floats && !critter.is_held() { 2 + turn(0.8, 2) } else { 0 };
        let (wide, tall) = (blocks[0].len() as f32 * self.pixel, blocks.len() as f32 * self.pixel);
        let x = (left + MIDDLE - wide / 2.0 + shift.0).round() + lean as f32 * self.pixel;
        let top = ASK_BOX.y - tall + shift.1 - lift as f32 * self.pixel;
        // Black ones don't show on a dark island.
        let (band, cushion) = if ink & 0xFF > 0x7F { (GRAPHITE, HEADPHONES) } else { (HEADPHONES, CUSHIONS) };
        canvas.turned((x + wide / 2.0, top + tall / 2.0), critter.turned(), || {
            let rows: Vec<&str> = blocks.iter().map(String::as_str).collect();
            paint(canvas, &rows, x, top, self.pixel, opacity, |key| match key {
                BAND => Some(band),
                CUSHION => Some(cushion),
                key => self.colors.get(&key).copied(),
            });
        });
        let above = top + tall - self.tall();
        if mood == Mood::Thinking && !critter.is_held() {
            for dot in 0..turn(2.0, 4) {
                let spot = Rect::new(left + MIDDLE + 8.0 + 7.0 * dot as f32, above - 9.0, 3.0, 3.0);
                canvas.fill(spot, 0.0, fade(ink, 0.8 * opacity));
            }
        }
        if let Some((symbol, color)) = floating {
            draw_floating(canvas, symbol, (left + LEFT + shift.0, above), 4.0, time, fade(color, opacity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: &str = "eyes = #000000\ng = #00FF00\n\npicture\n.gggg.\ngEggEg\ngEggEg\ngggggg\n";

    fn trouble(text: &str) -> String {
        Buddy::read(text, true).err().unwrap_or_default()
    }

    #[test]
    fn everyone_who_comes_along_can_be_read() {
        for text in [CODEY, SPARK] {
            assert!(Buddy::read(text, false).is_ok(), "{:?}", Buddy::read(text, false).err());
        }
        assert_eq!(trouble(BOX), "");
        assert!(GUIDE.replace("\r\n", "\n").contains(&BOX.replace("\r\n", "\n")), "the guide shows another Box");
        // The way Notepad saves it.
        assert_eq!(trouble(&format!("\u{feff}{}", BOX.replace("\r\n", "\n").replace('\n', "\r\n"))), "");
    }

    #[test]
    fn a_mistake_is_told_with_its_line() {
        let with = |from: &str, to: &str| trouble(&SMALL.replacen(from, to, 1));
        assert_eq!(trouble(SMALL), "");
        assert_eq!(with("gggggg", "ggggg"), "buddy.txt, line 8: this row is 5 wide, the first one is 6");
        assert_eq!(with(".gggg.", ".gxgg."), "buddy.txt, line 5: there is no color for x");
        assert_eq!(with("#00FF00", "green"), "buddy.txt, line 2: a color looks like #D9D3C4");
        assert_eq!(with("eyes = #000000", "// none"), "buddy.txt, line 6: there is no color for eyes");
        assert_eq!(with("gEggEg\ngEggEg", "gEggEg\ngggggg"), "buddy.txt, line 6: an eye is one E with one more E right under it");
        assert_eq!(with(".gggg.\n", ""), "buddy.txt, line 5: an eye needs body left, right and above it");
        assert_eq!(with("picture", "picture angry"), "buddy.txt, line 4: there is no mood called angry");
        assert_eq!(with("eyes", "hello there"), "buddy.txt, line 1: there is nothing called hello there");
        assert_eq!(with("eyes", "head = 5\neyes"), "buddy.txt, line 1: head is not a row of the picture with something in it");
        assert_eq!(trouble(&format!("{SMALL}\npicture asleep\ngggggg\n")), "buddy.txt, line 10: this picture has 1 rows, the first one has 4");
        assert_eq!(with(".gggg.", "......\n.gggg."), "");
        assert!(trouble("picture\n...\n...").contains("line 1: this picture is empty"));
        assert!(trouble("").contains("no picture") && trouble("picture").contains("no rows"));
        assert!(trouble(&SMALL.replace("gggggg", "é")).contains("line 8"));
        assert!(with("eyes", &format!("hello = {}\neyes", "é".repeat(61))).contains("line 1"));
        assert_eq!(with("eyes", &format!("hello = {}\neyes", "é".repeat(60))), "");
    }

    #[test]
    fn eyes_and_headphones_stay_on_the_body() {
        let buddy = Buddy::read(SMALL, true).ok().unwrap();
        assert_eq!(buddy.blocks("", Eyes::Open(0, 0), false), ["........", "..gggg..", ".gEggEg.", ".gEggEg.", ".gggggg."]);
        assert_eq!(buddy.blocks("", Eyes::Open(-1, -1), false)[1..4], ["..ggEg..", ".EggEgg.", ".gggggg."]);
        assert_eq!(buddy.blocks("", Eyes::Closed, false)[2..4], [".gggggg.", ".EEggEE."]);
        for text in [BOX, CODEY, SPARK, SMALL] {
            let buddy = Buddy::read(text, false).ok().unwrap();
            for mood in ["", "asleep", "happy", "music", "thinking"] {
                for eyes in [Eyes::Open(1, -1), Eyes::Closed, Eyes::Happy] {
                    let blocks = buddy.blocks(mood, eyes, true);
                    assert!(blocks.len() == buddy.picture.len() + 1 && blocks.iter().all(|row| row.len() == buddy.picture[0].len() + 2));
                }
            }
        }
    }
}
