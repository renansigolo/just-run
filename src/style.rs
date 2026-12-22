//! Terminal colours and path display.

use std::io::IsTerminal;
use std::path::{Component, Path};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum Stream {
    Out,
    Err,
}

/// Colour goes to a terminal only. NO_COLOR turns it off; FORCE_COLOR
/// (1, 2, 3, true or empty) keeps it when piping. Stdout and stderr are
/// checked separately.
pub fn enabled(stream: Stream) -> bool {
    static OUT: OnceLock<bool> = OnceLock::new();
    static ERR: OnceLock<bool> = OnceLock::new();
    let cell = match stream {
        Stream::Out => &OUT,
        Stream::Err => &ERR,
    };
    *cell.get_or_init(|| {
        if let Some(v) = std::env::var_os("FORCE_COLOR") {
            return matches!(v.to_str(), Some("" | "1" | "2" | "3" | "true"));
        }
        if std::env::var_os("NO_COLOR").is_some()
            || std::env::var_os("TERM").is_some_and(|t| t == "dumb")
        {
            return false;
        }
        match stream {
            Stream::Out => std::io::stdout().is_terminal(),
            Stream::Err => std::io::stderr().is_terminal(),
        }
    })
}

fn paint(codes: &[(u8, u8)], s: &str, stream: Stream) -> String {
    if !enabled(stream) {
        return s.to_string();
    }
    let open: String = codes.iter().map(|(on, _)| format!("\x1b[{on}m")).collect();
    let close: String = codes
        .iter()
        .rev()
        .map(|(_, off)| format!("\x1b[{off}m"))
        .collect();
    format!("{open}{s}{close}")
}

const BOLD: (u8, u8) = (1, 22);
const DIM: (u8, u8) = (2, 22);
const RED: (u8, u8) = (31, 39);
const GREEN: (u8, u8) = (32, 39);
const YELLOW: (u8, u8) = (33, 39);
const CYAN: (u8, u8) = (36, 39);
const MAGENTA: (u8, u8) = (35, 39);
const BLUE: (u8, u8) = (34, 39);

pub fn bold(s: &str) -> String {
    paint(&[BOLD], s, Stream::Out)
}
pub fn dim(s: &str) -> String {
    paint(&[DIM], s, Stream::Out)
}
pub fn green(s: &str) -> String {
    paint(&[GREEN], s, Stream::Out)
}
pub fn yellow(s: &str) -> String {
    paint(&[YELLOW], s, Stream::Out)
}
pub fn bold_cyan(s: &str) -> String {
    paint(&[BOLD, CYAN], s, Stream::Out)
}
pub fn err_dim(s: &str) -> String {
    paint(&[DIM], s, Stream::Err)
}
pub fn err_red(s: &str) -> String {
    paint(&[RED], s, Stream::Err)
}

/// The label of the nth parallel task, each in its own colour (not red, which
/// is for errors).
pub fn label(n: usize, s: &str, stream: Stream) -> String {
    const COLOURS: [(u8, u8); 5] = [CYAN, MAGENTA, YELLOW, GREEN, BLUE];
    paint(&[COLOURS[n % COLOURS.len()]], s, stream)
}

pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(Into::into)
}

/// The path with the home folder shown as ~.
pub fn tilde(p: &Path) -> String {
    let s = p.to_string_lossy();
    if let Some(home) = home_dir() {
        if let Ok(rest) = p.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~/{}", rest.to_string_lossy())
            };
        }
    }
    s.into_owned()
}

/// The path from `from` to `to`, both absolute ("" when they are the same).
pub fn relative(from: &Path, to: &Path) -> String {
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".into(); a.len() - common];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join(std::path::MAIN_SEPARATOR_STR)
}

/// Columns of the terminal stdout goes to, or 100 when it isn't one.
pub fn width() -> usize {
    if !std::io::stdout().is_terminal() {
        return 100;
    }
    terminal_size::terminal_size_of(std::io::stdout())
        .map(|(w, _)| w.0 as usize)
        .filter(|&w| w > 0)
        .unwrap_or(100)
}
