use std::collections::HashMap;

/// First `"name"` value in an app manifest. Empty names are ignored.
pub(crate) fn manifest_name(text: &str) -> Option<String> {
    manifest_value(text, "name")
}

/// First `"installdir"` value in an app manifest. Empty values are ignored.
pub(crate) fn manifest_installdir(text: &str) -> Option<String> {
    manifest_value(text, "installdir")
}

fn manifest_value(text: &str, key: &str) -> Option<String> {
    let prefix = format!("\"{key}\"");
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r').trim_start();
        let Some(rest) = line.strip_prefix(&prefix) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let value = &rest[..end];
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

/// `"path"` values from `libraryfolders.vdf`, with `\\` turned into `\`.
pub(crate) fn library_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let Some(idx) = line.find("\"path\"") else {
            continue;
        };
        let rest = line[idx + 6..].trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let path = rest[..end].replace("\\\\", "\\").replace('\r', "");
        if !path.is_empty() {
            paths.push(path);
        }
    }
    paths
}

/// Binary `shortcuts.vdf`: `(appid, AppName)` for each shortcut object.
pub(crate) fn parse_shortcuts(bytes: &[u8]) -> Vec<(u32, String)> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut parser = Parser { bytes, i: 0 };
    let mut out = Vec::new();
    let _ = parser.parse_obj(&mut out);
    out
}

struct Parser<'a> {
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn parse_obj(&mut self, out: &mut Vec<(u32, String)>) -> Result<(), ()> {
        let mut has_id = false;
        let mut has_name = false;
        let mut appid = 0u32;
        let mut appname = String::new();
        loop {
            if self.i >= self.bytes.len() {
                return Err(());
            }
            let kind = self.bytes[self.i];
            self.i += 1;
            if kind == 8 {
                if has_id && has_name && !appname.is_empty() {
                    let name = appname
                        .replace('\t', " ")
                        .replace('\r', "")
                        .replace('\n', " ");
                    if !name.is_empty() {
                        out.push((appid, name));
                    }
                }
                return Ok(());
            }
            let key = self.read_str()?;
            match kind {
                0 => self.parse_obj(out)?,
                1 => {
                    let value = self.read_str()?;
                    if key == "AppName" {
                        appname = value;
                        has_name = true;
                    }
                }
                2 => {
                    let value = self.read_u32()?;
                    if key == "appid" {
                        appid = value;
                        has_id = true;
                    }
                }
                3 | 4 | 6 => self.skip(4)?,
                7 | 10 => self.skip(8)?,
                5 => self.skip_wide()?,
                _ => return Err(()),
            }
        }
    }

    fn read_str(&mut self) -> Result<String, ()> {
        let start = self.i;
        while self.i < self.bytes.len() {
            if self.bytes[self.i] == 0 {
                let text = String::from_utf8_lossy(&self.bytes[start..self.i]).into_owned();
                self.i += 1;
                return Ok(text);
            }
            self.i += 1;
        }
        Ok(String::from_utf8_lossy(&self.bytes[start..]).into_owned())
    }

    fn read_u32(&mut self) -> Result<u32, ()> {
        if self.i + 4 > self.bytes.len() {
            return Err(());
        }
        let bytes: [u8; 4] = self.bytes[self.i..self.i + 4].try_into().map_err(|_| ())?;
        self.i += 4;
        Ok(u32::from_le_bytes(bytes))
    }

    fn skip(&mut self, n: usize) -> Result<(), ()> {
        if self.i + n > self.bytes.len() {
            return Err(());
        }
        self.i += n;
        Ok(())
    }

    fn skip_wide(&mut self) -> Result<(), ()> {
        while self.i + 1 < self.bytes.len() {
            let b0 = self.bytes[self.i];
            let b1 = self.bytes[self.i + 1];
            self.i += 2;
            if b0 == 0 && b1 == 0 {
                return Ok(());
            }
        }
        Err(())
    }
}

/// `(appid, LastPlayed)` pairs using the same line-oriented scan as the shell tool.
pub(crate) fn parse_last_played(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut pending = String::new();
    let mut in_app = false;
    let mut depth = 0i32;
    let mut app = String::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if !in_app {
            if let Some(id) = numeric_key_line(line) {
                pending = id;
                continue;
            }
            if !pending.is_empty() && line.trim() == "{" {
                in_app = true;
                app = std::mem::take(&mut pending);
                depth = 1;
                continue;
            }
            pending.clear();
            continue;
        }
        if depth == 1 {
            if let Some(ts) = last_played_line(line) {
                out.push((app.clone(), ts));
            }
        }
        depth += brace_delta(line);
        if depth <= 0 {
            in_app = false;
            depth = 0;
            app.clear();
        }
    }
    out
}

pub(crate) fn note_last_played(map: &mut HashMap<String, u64>, id: String, ts: u64) {
    match map.get(&id).copied() {
        Some(old) if old >= ts => {}
        _ => {
            map.insert(id, ts);
        }
    }
}

fn numeric_key_line(line: &str) -> Option<String> {
    let line = line.trim();
    let rest = line.strip_prefix('"')?;
    let end = rest.find('"')?;
    let id = &rest[..end];
    if !rest[end + 1..].trim().is_empty() {
        return None;
    }
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(id.to_string())
}

fn last_played_line(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("\"LastPlayed\"")?;
    let rest = rest.trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    let ts = &rest[..end];
    if ts.is_empty() || !ts.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(ts.to_string())
}

fn brace_delta(line: &str) -> i32 {
    let mut n = 0i32;
    for ch in line.chars() {
        if ch == '{' {
            n += 1;
        } else if ch == '}' {
            n -= 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcut_fixture() {
        let bytes = b"\x00shortcuts\x00\x000\x00\x02appid\x00\x01\x56\x21\x83\x01AppName\x00Shortcut Game\x00\x08\x08";
        let parsed = parse_shortcuts(bytes);
        assert_eq!(parsed, vec![(2_200_000_001, "Shortcut Game".to_string())]);
    }

    #[test]
    fn last_played_keeps_the_newer_account() {
        let newer = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"12345"
					{
						"LastPlayed"		"1700000000"
					}
					"424242"
					{
						"LastPlayed"		"1800000000"
					}
				}
			}
		}
	}
}
"#;
        let older = r#""UserLocalConfigStore"
{
	"apps"
	{
		"12345"
		{
			"LastPlayed"		"1600000000"
		}
	}
}
"#;
        let mut map = HashMap::new();
        for (id, ts) in parse_last_played(older) {
            note_last_played(&mut map, id, ts.parse().unwrap());
        }
        for (id, ts) in parse_last_played(newer) {
            note_last_played(&mut map, id, ts.parse().unwrap());
        }
        assert_eq!(map.get("12345"), Some(&1_700_000_000));
        assert_eq!(map.get("424242"), Some(&1_800_000_000));
    }

    #[test]
    fn manifest_value_skips_empty_and_reads_installdir() {
        let text = "\"name\"\t\t\"\"\n\"name\"\t\t\"Hades\"\n\"installdir\"\t\t\"Hades\"\n";
        assert_eq!(manifest_name(text).as_deref(), Some("Hades"));
        assert_eq!(manifest_installdir(text).as_deref(), Some("Hades"));
    }

    #[test]
    fn library_path_unescapes_backslashes() {
        let text = "\"path\" \"C:\\\\Games\"\n\"path\" \"/extra\"\n";
        assert_eq!(
            library_paths(text),
            vec!["C:\\Games".to_string(), "/extra".to_string()]
        );
    }
}
