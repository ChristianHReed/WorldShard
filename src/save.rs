//! The save file: a small JSON object the player can keep anywhere
//! (for example Google Drive). Same format as the web prototype, so saves
//! move between the two:
//!
//! `{"game":"WorldShard","v":1,"x":..,"z":..,"yaw":..,"pitch":..,"hours":..,
//!   "day":..,"visited":["Southwest",..],"playSec":..,"savedAt":..}`
//!
//! Since the voxel engine came in it may also hold `"edits":[..]`: every blow that broke or dug something,
//! eight numbers each (see [`Edit`]), so the world is put back the same way when the save is opened. Older
//! builds ignore the field.
//!
//! Version 4 is the quarter-size world (2026-12-13; version 3 was the half-size one, 2026-12-08). Older saves
//! still open: the player is moved to the same spot on the quarter-size island (and to the same share of the
//! height when flying); their breakage is dropped, because the things it was done to are different sizes now.
//! What they gathered is kept.
//!
//! Hand-written (no serde) so the library stays dependency-free.

/// One blow that broke something or dug the ground: which thing, the middle of the ball knocked out (in the
/// thing's own space, to the millimetre) and its radius. Replaying a thing's blows in order rebuilds exactly
/// what it looked like (the engine is deterministic).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    /// 0: a tree, rock, bush or house (a = its cell's i, b = j, c = which thing in the cell);
    /// 1: a patch of ground (a = patch i, b = j, c = 0);
    /// 2: a cell of lava hardened to rock (p its middle, r the cell's size; a, b, c = 0);
    /// 3: a tree that toppled when its foot was dug out (a, b, c as for 0; p its foot, r 1)
    pub kind: u8,
    pub a: i64,
    pub b: i64,
    pub c: i64,
    pub p: [f64; 3],
    pub r: f64,
}

impl Edit {
    /// To the millimetre, as saved (blows are made this way too, so a replay matches).
    pub fn snap(v: f64) -> f64 {
        (v * 1000.0).round() / 1000.0
    }
}

/// Edits kept at most (a few megabytes of save at worst).
pub const MAX_EDITS: usize = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub struct SaveData {
    pub x: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// Time of day, 0..24.
    pub hours: f64,
    pub day: u32,
    /// Names of the places the player has visited.
    pub visited: Vec<String>,
    pub play_sec: f64,
    /// Milliseconds since 1970, when known.
    pub saved_at: f64,
    /// Fly-through mode (testing) and the height flown at.
    pub fly: bool,
    pub y: f64,
    /// What has been broken and dug, in order.
    pub edits: Vec<Edit>,
    /// What has been gathered: wood, stone and soil, in litres.
    pub inv: [u64; 3],
}

/// Browser-storage key shared with the web prototype.
pub const STORAGE_KEY: &str = "worldshard-save-v1";

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

impl SaveData {
    pub fn to_json(&self) -> String {
        let visited: Vec<String> = self.visited.iter().map(|v| format!("\"{}\"", esc(v))).collect();
        let num = |v: f64| {
            let t = format!("{:.3}", Edit::snap(v));
            let t = t.trim_end_matches('0').trim_end_matches('.');
            if t == "-0" { "0".to_string() } else { t.to_string() }
        };
        let edits: Vec<String> = self
            .edits
            .iter()
            .map(|e| format!("{},{},{},{},{},{},{},{}", e.kind, e.a, e.b, e.c, num(e.p[0]), num(e.p[1]), num(e.p[2]), num(e.r)))
            .collect();
        format!(
            "{{\"game\":\"WorldShard\",\"v\":4,\"fly\":{},\"y\":{:.1},\"x\":{:.2},\"z\":{:.2},\"yaw\":{:.4},\"pitch\":{:.4},\"hours\":{:.3},\"day\":{},\"visited\":[{}],\"playSec\":{:.0},\"savedAt\":{:.0},\"inv\":[{},{},{}],\"edits\":[{}]}}",
            self.fly,
            if self.fly { self.y } else { 0.0 },
            self.x,
            self.z,
            self.yaw,
            self.pitch,
            self.hours,
            self.day,
            visited.join(","),
            self.play_sec,
            self.saved_at,
            self.inv[0],
            self.inv[1],
            self.inv[2],
            edits.join(",")
        )
    }

    /// Reads a save. Accepts extra text around the JSON object and saves
    /// written by the prototype's quick save (which has no "game" field).
    pub fn from_json(text: &str) -> Option<SaveData> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if end <= start {
            return None;
        }
        let s = &text[start..=end];
        if let Some(g) = string_field(s, "game") {
            if g != "WorldShard" {
                return None;
            }
        }
        // v1 saves come from the small first version of the world, v2 saves from the full-size island, v3 saves
        // from the half-size one: move them to the same spot on the quarter-size one (their breakage doesn't fit
        // it, so it is dropped)
        let v = number_field(s, "v")? as i64;
        let scale = match v {
            1 => crate::world::METRES_PER_PX / 4.0,
            2 => crate::world::S,
            3 => crate::world::S / 0.5,
            4 => 1.0,
            _ => return None,
        };
        let x = number_field(s, "x")? * scale;
        let z = number_field(s, "z")? * scale;
        if !x.is_finite() || !z.is_finite() {
            return None;
        }
        Some(SaveData {
            x,
            z,
            yaw: number_field(s, "yaw").unwrap_or(0.0),
            pitch: number_field(s, "pitch").unwrap_or(0.0).clamp(-1.3, 1.3),
            hours: number_field(s, "hours").unwrap_or(9.0).rem_euclid(24.0),
            day: number_field(s, "day").unwrap_or(1.0).max(1.0) as u32,
            visited: string_array(s, "visited").into_iter().take(20).collect(),
            play_sec: number_field(s, "playSec").unwrap_or(0.0),
            saved_at: number_field(s, "savedAt").unwrap_or(0.0),
            fly: s.contains("\"fly\":true"),
            y: number_field(s, "y").filter(|y| y.is_finite()).unwrap_or(0.0) * if v == 2 || v == 3 { scale } else { 1.0 },
            edits: if v < 4 { Vec::new() } else { number_array(s, "edits") }
                .chunks_exact(8)
                .filter(|e| e.iter().all(|v| v.is_finite()) && (0.0..=3.0).contains(&e[0]) && e[0].fract() == 0.0 && e[7] > 0.0 && e[7] < 10.0)
                .take(MAX_EDITS)
                .map(|e| Edit { kind: e[0] as u8, a: e[1] as i64, b: e[2] as i64, c: e[3] as i64, p: [e[4], e[5], e[6]], r: e[7] })
                .collect(),
            inv: {
                let v = number_array(s, "inv");
                let g = |k: usize| v.get(k).copied().filter(|x| x.is_finite() && *x >= 0.0).map_or(0, |x| x.min(1e12) as u64);
                [g(0), g(1), g(2)]
            },
        })
    }
}

/// Position just after `"key":` (whitespace skipped).
fn value_start(s: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat) {
        let mut j = from + i + pat.len();
        let b = s.as_bytes();
        while j < b.len() && (b[j] as char).is_whitespace() {
            j += 1;
        }
        if j < b.len() && b[j] == b':' {
            j += 1;
            while j < b.len() && (b[j] as char).is_whitespace() {
                j += 1;
            }
            return Some(j);
        }
        from = from + i + 1;
    }
    None
}

fn number_field(s: &str, key: &str) -> Option<f64> {
    let i = value_start(s, key)?;
    let rest = &s[i..];
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn read_string(rest: &str) -> Option<(String, usize)> {
    let mut chars = rest.char_indices();
    if chars.next()?.1 != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escape = false;
    for (i, c) in chars {
        if escape {
            out.push(match c {
                'n' => '\n',
                't' => '\t',
                other => other,
            });
            escape = false;
        } else if c == '\\' {
            escape = true;
        } else if c == '"' {
            return Some((out, i + 1));
        } else {
            out.push(c);
        }
    }
    None
}

fn string_field(s: &str, key: &str) -> Option<String> {
    let i = value_start(s, key)?;
    read_string(&s[i..]).map(|(v, _)| v)
}

/// A flat array of numbers (`"key":[1,2.5,-3]`); stops at anything else.
fn number_array(s: &str, key: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let Some(i) = value_start(s, key) else { return out };
    let Some(rest) = s[i..].strip_prefix('[') else { return out };
    let Some(end) = rest.find(']') else { return out };
    for part in rest[..end].split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        match p.parse::<f64>() {
            Ok(v) => out.push(v),
            Err(_) => break,
        }
    }
    out
}

fn string_array(s: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(i) = value_start(s, key) else { return out };
    let mut rest = &s[i..];
    if !rest.starts_with('[') {
        return out;
    }
    rest = &rest[1..];
    loop {
        rest = rest.trim_start();
        if rest.starts_with(']') || rest.is_empty() {
            break;
        }
        match read_string(rest) {
            Some((v, used)) => {
                out.push(v);
                rest = rest[used..].trim_start();
                if let Some(r) = rest.strip_prefix(',') {
                    rest = r;
                }
            }
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SaveData {
        SaveData {
            x: -803.5,
            z: 464.0,
            yaw: 1.047,
            pitch: -0.05,
            hours: 13.5,
            day: 3,
            visited: vec!["Southwest".into(), "Mount \"Everest\"".into()],
            play_sec: 321.0,
            saved_at: 1_763_400_000_000.0,
            fly: true,
            y: 3200.5,
            edits: vec![
                Edit { kind: 0, a: -4512, b: 13001, c: 7, p: [0.123_4, 1.000_6, -0.5], r: 0.35 },
                Edit { kind: 1, a: 210_000, b: -98_765, c: 0, p: [4.0, 2.9994, 3.2], r: 0.45 },
            ],
            inv: [120, 0, 7],
        }
    }

    #[test]
    fn round_trip() {
        let s = sample();
        let back = SaveData::from_json(&s.to_json()).unwrap();
        assert_eq!(back.day, 3);
        assert_eq!(back.visited, s.visited);
        assert!((back.x - s.x).abs() < 0.01 && (back.hours - 13.5).abs() < 0.001);
        assert!(back.fly && (back.y - 3200.5).abs() < 0.1);
        // edits come back to the millimetre, in order
        assert_eq!(back.edits.len(), 2);
        assert_eq!(back.edits[0], Edit { kind: 0, a: -4512, b: 13001, c: 7, p: [0.123, 1.001, -0.5], r: 0.35 });
        assert_eq!(back.edits[1], Edit { kind: 1, a: 210_000, b: -98_765, c: 0, p: [4.0, 2.999, 3.2], r: 0.45 });
        assert!(s.to_json().contains("\"edits\":[0,-4512,13001,7,0.123,1.001,-0.5,0.35,1,210000,-98765,0,4,2.999,3.2,0.45]"));
        // what was gathered comes back
        assert_eq!(SaveData::from_json(&s.to_json()).unwrap().inv, [120, 0, 7]);
        // hardened lava (kind 2) comes back too
        let rock = SaveData { edits: vec![Edit { kind: 2, a: 0, b: 0, c: 0, p: [1000.25, 3.75, -20.25], r: 0.5 }], ..s.clone() };
        assert_eq!(SaveData::from_json(&rock.to_json()).unwrap().edits, rock.edits);
        // a save without edits (older builds) reads as none
        let old = r#"{"game":"WorldShard","v":4,"x":1,"z":2,"visited":[]}"#;
        assert!(SaveData::from_json(old).unwrap().edits.is_empty());
        // ... and nothing gathered
        assert_eq!(SaveData::from_json(old).unwrap().inv, [0, 0, 0]);
        // a tree that toppled (kind 3) comes back
        let fell = SaveData { edits: vec![Edit { kind: 3, a: 12, b: -40, c: 3, p: [1.5, 0.25, -2.0], r: 1.0 }], ..s.clone() };
        assert_eq!(SaveData::from_json(&fell.to_json()).unwrap().edits, fell.edits);
    }

    /// Saves from the full-size and half-size islands open at the same spot on the quarter-size one, without
    /// their breakage.
    #[test]
    fn moves_full_and_half_size_saves() {
        let v2 = r#"{"game":"WorldShard","v":2,"fly":true,"y":3000.0,"x":-905738,"z":522928,"yaw":0.5,"hours":10,"day":2,"visited":["Southwest"],"playSec":99,"inv":[5,6,7],"edits":[0,1,2,3,0,0,0,0.5,1,4,5,0,1,1,1,0.4]}"#;
        let s = SaveData::from_json(v2).unwrap();
        assert!((s.x - -226_434.5).abs() < 0.01 && (s.z - 130_732.0).abs() < 0.01);
        assert!(s.fly && (s.y - 750.0).abs() < 0.01);
        assert!(s.edits.is_empty());
        assert_eq!((s.inv, s.day, s.visited.len()), ([5, 6, 7], 2, 1));
        let v3 = r#"{"game":"WorldShard","v":3,"fly":true,"y":1500.0,"x":-452869,"z":261464,"yaw":0.5,"hours":10,"day":2,"visited":["Southwest"],"playSec":99,"inv":[5,6,7],"edits":[0,1,2,3,0,0,0,0.5]}"#;
        let h = SaveData::from_json(v3).unwrap();
        assert!((h.x - s.x).abs() < 0.01 && (h.z - s.z).abs() < 0.01 && (h.y - s.y).abs() < 0.01);
        assert!(h.edits.is_empty());
        // and a new save says it is for the quarter-size world
        assert!(s.to_json().contains("\"v\":4"));
        assert_eq!(SaveData::from_json(&s.to_json()).unwrap().x, s.x);
    }

    #[test]
    fn reads_prototype_quick_save() {
        let js = r#"{"v":1,"x":-803.5,"z":464,"yaw":1.0472,"pitch":-0.05,"hours":9.25,"day":1,"visited":["Southwest"],"playSec":12,"savedAt":1763420000000}"#;
        let s = SaveData::from_json(js).unwrap();
        assert_eq!(s.visited, vec!["Southwest".to_string()]);
        assert_eq!(s.day, 1);
        // moved to the same spot on the quarter-size island
        assert!((s.x - -803.5 * crate::world::METRES_PER_PX / 4.0).abs() < 1.0);
        assert!(!s.fly);
    }

    #[test]
    fn rejects_other_files() {
        assert!(SaveData::from_json("hello").is_none());
        assert!(SaveData::from_json(r#"{"game":"Other","v":1,"x":1,"z":2}"#).is_none());
        assert!(SaveData::from_json(r#"{"game":"WorldShard","v":5,"x":1,"z":2}"#).is_none());
    }
}
