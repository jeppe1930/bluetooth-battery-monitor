//! Windows-sökvägar som text, med samma regler som Pythons `ntpath`/`PureWindowsPath`.

/// En normaliserad sökväg: snedstreck vända, tomma led och `.` borttagna. `..` behålls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinPath {
    /// `C:`, `\\server\share` eller tom.
    pub drive: String,
    pub rooted: bool,
    parts: Vec<String>,
}

impl WinPath {
    pub fn parse(text: &str) -> Self {
        let text = text.replace('/', "\\");
        let (drive, rest) = split_drive(&text);
        let is_unc = drive.starts_with("\\\\");
        Self {
            drive: drive.to_owned(),
            rooted: is_unc || rest.starts_with('\\'),
            parts: rest
                .split('\\')
                .filter(|p| !p.is_empty() && *p != ".")
                .map(str::to_owned)
                .collect(),
        }
    }

    pub fn is_absolute(&self) -> bool {
        self.rooted && !self.drive.is_empty()
    }
}

impl std::fmt::Display for WinPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.drive.is_empty() && !self.rooted && self.parts.is_empty() {
            return f.write_str(".");
        }
        f.write_str(&self.drive)?;
        if self.rooted {
            f.write_str("\\")?;
        }
        f.write_str(&self.parts.join("\\"))
    }
}

fn split_drive(text: &str) -> (&str, &str) {
    if let Some(unc) = text.strip_prefix("\\\\") {
        let mut separators = unc.match_indices('\\').map(|(i, _)| i + 2);
        let end = match (separators.next(), separators.next()) {
            (Some(_), Some(second)) => second,
            _ => text.len(),
        };
        return text.split_at(end);
    }
    if text.as_bytes().get(1) == Some(&b':') {
        return text.split_at(2);
    }
    ("", text)
}

/// Texten från installationsfältet eller `--dir` som sökväg. `env` slår upp en miljövariabel.
pub fn normalize_dir(text: &str, env: impl Fn(&str) -> Option<String>) -> WinPath {
    WinPath::parse(&expand_vars(text.trim().trim_matches('"'), env))
}

/// `%VAR%`, `$VAR` och `${VAR}`. Okända variabler lämnas orörda, och text i '...' expanderas inte.
fn expand_vars(text: &str, env: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let tail = &rest[c.len_utf8()..];
        rest = match c {
            '\'' => {
                let end = tail.find('\'').map_or(rest.len(), |i| i + 2);
                out.push_str(&rest[..end]);
                &rest[end..]
            }
            '%' | '$' if tail.starts_with(c) => {
                out.push(c);
                &tail[1..]
            }
            '%' => expand_delimited(&mut out, rest, 1, '%', &env),
            '$' if tail.starts_with('{') => expand_delimited(&mut out, rest, 2, '}', &env),
            '$' => {
                let end = tail
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                    .unwrap_or(tail.len());
                match env(&tail[..end]) {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&rest[..end + 1]),
                }
                &tail[end..]
            }
            _ => {
                out.push(c);
                tail
            }
        };
    }
    out
}

/// Expanderar variabeln först i `text`, som öppnas med `open` byte och stängs med `close`. Returnerar resten.
fn expand_delimited<'a>(
    out: &mut String,
    text: &'a str,
    open: usize,
    close: char,
    env: &impl Fn(&str) -> Option<String>,
) -> &'a str {
    let Some(len) = text[open..].find(close) else {
        out.push_str(text);
        return "";
    };
    let end = open + len + 1;
    match env(&text[open..open + len]) {
        Some(value) => out.push_str(&value),
        None => out.push_str(&text[..end]),
    }
    &text[end..]
}
