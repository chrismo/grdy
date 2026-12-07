use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthStr;

#[derive(Parser)]
#[command(name = "Griddy", version, about = "Render JSON data as tables")]
struct Args {
    /// Input file (reads from stdin if not provided)
    file: Option<String>,

    /// Use ASCII instead of Unicode box-drawing
    #[arg(short, long, overrides_with = "no_ascii")]
    ascii: bool,

    /// Dim alternate rows for readability
    #[arg(short, long, overrides_with = "no_stripe")]
    stripe: bool,

    /// Aligned columns only, no borders or lines
    #[arg(short, long, overrides_with = "no_plain")]
    plain: bool,

    /// Hide the header row
    #[arg(short = 'H', long, overrides_with = "header")]
    no_header: bool,

    /// Draw a line between rows (useful with multi-line cells)
    #[arg(short, long, overrides_with = "no_row_lines")]
    row_lines: bool,

    /// Expand nested objects into dotted columns (address.city)
    #[arg(short, long, overrides_with = "no_flatten")]
    flatten: bool,

    /// Turn off --ascii (e.g. when set in config)
    #[arg(long, overrides_with = "ascii")]
    no_ascii: bool,

    /// Turn off --stripe
    #[arg(long, overrides_with = "stripe")]
    no_stripe: bool,

    /// Turn off --plain
    #[arg(long, overrides_with = "plain")]
    no_plain: bool,

    /// Show the header row (turn off --no-header)
    #[arg(long, overrides_with = "no_header")]
    header: bool,

    /// Turn off --row-lines
    #[arg(long, overrides_with = "row_lines")]
    no_row_lines: bool,

    /// Turn off --flatten
    #[arg(long, overrides_with = "flatten")]
    no_flatten: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Config {
    #[serde(default)]
    ascii: bool,
    #[serde(default)]
    stripe: bool,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    no_header: bool,
    #[serde(default)]
    row_lines: bool,
    #[serde(default)]
    flatten: bool,
}

impl Config {
    fn load() -> Self {
        Self::config_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    /// Missing file means defaults; an unreadable or invalid file warns and uses defaults.
    fn load_from(path: &Path) -> Self {
        let result = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => Err(e.to_string()),
            Ok(s) => serde_json::from_str(&s).map_err(|e| e.to_string()),
        };
        result.unwrap_or_else(|e| {
            eprintln!("grdy: ignoring config {}: {}", path.display(), e);
            Self::default()
        })
    }

    fn config_path() -> Option<PathBuf> {
        Self::resolve_path(
            env::var_os("XDG_CONFIG_HOME"),
            dirs::home_dir(),
            dirs::config_dir(),
        )
    }

    /// Prefers `$XDG_CONFIG_HOME` (or `~/.config`), then the platform config dir
    /// (e.g. ~/Library/Application Support on macOS) if a config exists there.
    fn resolve_path(
        xdg: Option<OsString>,
        home: Option<PathBuf>,
        platform: Option<PathBuf>,
    ) -> Option<PathBuf> {
        // XDG spec: empty or relative values are ignored
        let xdg = xdg.map(PathBuf::from).filter(|p| p.is_absolute());
        let preferred = xdg
            .or_else(|| home.map(|h| h.join(".config")))
            .map(|d| d.join("grdy").join("config.json"));
        let fallback = platform.map(|d| d.join("grdy").join("config.json"));

        if preferred.as_ref().is_some_and(|p| p.exists()) {
            return preferred;
        }
        fallback.filter(|p| p.exists()).or(preferred)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Unicode,
    Ascii,
    Plain,
}

struct TableChars {
    top_left: &'static str,
    top_right: &'static str,
    bottom_left: &'static str,
    bottom_right: &'static str,
    horizontal: &'static str,
    vertical: &'static str,
    top_tee: &'static str,
    bottom_tee: &'static str,
    left_tee: &'static str,
    right_tee: &'static str,
    cross: &'static str,
}

const UNICODE_CHARS: TableChars = TableChars {
    top_left: "╭",
    top_right: "╮",
    bottom_left: "╰",
    bottom_right: "╯",
    horizontal: "─",
    vertical: "│",
    top_tee: "┬",
    bottom_tee: "┴",
    left_tee: "├",
    right_tee: "┤",
    cross: "┼",
};

const ASCII_CHARS: TableChars = TableChars {
    top_left: "+",
    top_right: "+",
    bottom_left: "+",
    bottom_right: "+",
    horizontal: "-",
    vertical: "|",
    top_tee: "+",
    bottom_tee: "+",
    left_tee: "+",
    right_tee: "+",
    cross: "+",
};

/// `on` and `off` are a flag and its negation; clap's overrides_with keeps only the last one given.
fn setting(on: bool, off: bool, config: bool) -> bool {
    on || (!off && config)
}

fn no_color(value: Option<&OsStr>) -> bool {
    value.is_some()
}

fn main() {
    if let Err(e) = run() {
        eprintln!("grdy: {}", e);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse();
    let config = Config::load();

    // A style chosen on the command line beats one from config
    let plain = setting(args.plain, args.no_plain, config.plain && !args.ascii);
    let ascii = setting(args.ascii, args.no_ascii, config.ascii && !args.plain);
    let style = if plain {
        Style::Plain
    } else if ascii {
        Style::Ascii
    } else {
        Style::Unicode
    };
    // Suppress ANSI when NO_COLOR is set or stdout is not a tty
    let allow_ansi = !no_color(env::var_os("NO_COLOR").as_deref()) && io::stdout().is_terminal();
    let no_header = setting(args.no_header, args.header, config.no_header);
    let stripe = setting(args.stripe, args.no_stripe, config.stripe) && allow_ansi;
    let row_lines = setting(args.row_lines, args.no_row_lines, config.row_lines);

    let input = match &args.file {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{}: {}", path, e))?,
        None => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .map_err(|e| format!("stdin: {}", e))?;
            buf
        }
    };

    let mut rows = parse_json(&input)?;
    if setting(args.flatten, args.no_flatten, config.flatten) {
        rows = rows.iter().map(flatten_row).collect();
    }
    let output = render_table(&rows, style, stripe, no_header, row_lines);
    match io::stdout().write_all(output.as_bytes()) {
        // Reader went away (e.g. `grdy | head`); not an error worth reporting
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(|e| format!("stdout: {}", e)),
    }
}

fn parse_json(input: &str) -> Result<Vec<Value>, String> {
    // Try parsing as a single JSON value first
    let doc_err = match serde_json::from_str::<Value>(input) {
        Err(e) => e,
        Ok(value) => {
            return match value {
                Value::Array(arr) => match arr.iter().position(|v| !v.is_object()) {
                    Some(i) => Err(format!(
                        "Expected JSON objects in array, found non-object at index {}",
                        i
                    )),
                    None => Ok(arr),
                },
                obj @ Value::Object(_) => Ok(vec![obj]),
                _ => Err("Expected JSON array or object".to_string()),
            };
        }
    };

    // Try parsing as JSONL (newline-delimited JSON)
    let mut rows = Vec::new();
    for (i, line) in input.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(obj @ Value::Object(_)) => rows.push(obj),
            Ok(_) => {
                return Err(format!(
                    "Expected JSON objects in JSONL input at line {}",
                    i + 1
                ));
            }
            // Nothing parsed as JSONL yet: it was likely one (pretty-printed) document, so its error is the useful one
            Err(_) if rows.is_empty() => return Err(format!("Invalid JSON: {}", doc_err)),
            Err(e) => {
                // serde reports positions relative to the single line; rewrite them for the whole input
                let msg = e.to_string();
                let msg = msg
                    .rsplit_once(" at line ")
                    .map_or(msg.as_str(), |(m, _)| m);
                return Err(format!(
                    "Invalid JSON: {} at line {} column {}",
                    msg,
                    i + 1,
                    e.column()
                ));
            }
        }
    }
    Ok(rows)
}

fn flatten_row(row: &Value) -> Value {
    fn walk(
        prefix: &str,
        obj: &serde_json::Map<String, Value>,
        out: &mut serde_json::Map<String, Value>,
    ) {
        for (key, value) in obj {
            let name = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{}.{}", prefix, key)
            };
            match value {
                Value::Object(inner) if !inner.is_empty() => walk(&name, inner, out),
                _ => {
                    out.insert(name, value.clone());
                }
            }
        }
    }
    match row {
        Value::Object(obj) => {
            let mut out = serde_json::Map::new();
            walk("", obj, &mut out);
            Value::Object(out)
        }
        _ => row.clone(),
    }
}

fn render_table(
    rows: &[Value],
    style: Style,
    stripe: bool,
    no_header: bool,
    row_lines: bool,
) -> String {
    if rows.is_empty() {
        return String::new();
    }

    // Extract columns from all objects, preserving insertion order
    let mut seen: HashSet<String> = HashSet::new();
    let mut columns: Vec<String> = Vec::new();
    for row in rows {
        if let Value::Object(obj) = row {
            for key in obj.keys() {
                if seen.insert(key.clone()) {
                    columns.push(key.clone());
                }
            }
        }
    }

    if columns.is_empty() {
        return String::new();
    }

    // Build cells, widths, and numeric detection in one pass. A column is numeric
    // when it has at least one number and every other present value is null.
    let headers: Vec<String> = columns.iter().map(|c| escape_control_chars(c)).collect();
    let mut widths: Vec<usize> = if no_header {
        vec![0; columns.len()]
    } else {
        headers.iter().map(|h| cell_width(h)).collect()
    };
    let mut has_number = vec![false; columns.len()];
    let mut has_non_number = vec![false; columns.len()];
    let mut table_data: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    for row in rows {
        let row_data: Vec<String> = columns
            .iter()
            .enumerate()
            .map(|(i, col)| {
                let value = row.get(col);
                match value {
                    Some(Value::Number(_)) => has_number[i] = true,
                    Some(Value::Null) | None => {}
                    Some(_) => has_non_number[i] = true,
                }
                let cell = value.map(format_value).unwrap_or_default();
                widths[i] = widths[i].max(cell_width(&cell));
                cell
            })
            .collect();
        table_data.push(row_data);
    }
    let numeric: Vec<bool> = has_number
        .iter()
        .zip(&has_non_number)
        .map(|(n, x)| *n && !x)
        .collect();

    let chars = match style {
        Style::Unicode => Some(&UNICODE_CHARS),
        Style::Ascii => Some(&ASCII_CHARS),
        Style::Plain => None,
    };

    let divider = match chars {
        Some(chars) => render_rule(&widths, chars, chars.left_tee, chars.cross, chars.right_tee),
        None => String::new(),
    };

    let mut output = String::new();
    if let Some(chars) = chars {
        output.push_str(&render_rule(
            &widths,
            chars,
            chars.top_left,
            chars.top_tee,
            chars.top_right,
        ));
    }
    if !no_header {
        output.push_str(&render_row(
            &headers, &widths, &numeric, chars, stripe, None,
        ));
        output.push_str(&divider);
    }
    for (i, row) in table_data.iter().enumerate() {
        if row_lines && i > 0 {
            output.push_str(if chars.is_some() { &divider } else { "\n" });
        }
        output.push_str(&render_row(row, &widths, &numeric, chars, stripe, Some(i)));
    }
    if let Some(chars) = chars {
        output.push_str(&render_rule(
            &widths,
            chars,
            chars.bottom_left,
            chars.bottom_tee,
            chars.bottom_right,
        ));
    }
    output
}

/// Returns the display width of a string, ignoring ANSI escape sequences.
/// Width is measured on the whole visible text so emoji sequences (ZWJ, VS16) count correctly.
fn display_width(s: &str) -> usize {
    UnicodeWidthStr::width(strip_ansi(s).as_str())
}

/// Removes CSI (`ESC [ ... final`) and OSC (`ESC ] ... BEL|ESC \`) sequences.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('\x40'..='\x7e').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn format_value(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => escape_control_chars(s),
        Value::Array(arr) => format!("[{}]", plural(arr.len(), "item")),
        Value::Object(obj) => format!("{{{}}}", plural(obj.len(), "key")),
    }
}

fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("{} {}", n, noun)
    } else {
        format!("{} {}s", n, noun)
    }
}

fn cell_width(s: &str) -> usize {
    s.split('\n').map(display_width).max().unwrap_or(0)
}

/// Unicode mandatory line breaks (UAX #14 BK/CR/LF/NL), other than CRLF.
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Normalizes line breaks to `\n` and escapes other control characters except ESC (ANSI styling).
fn escape_control_chars(s: &str) -> String {
    s.replace("\r\n", "\n")
        .chars()
        .map(|c| {
            if is_line_break(c) {
                "\n".to_string()
            } else if c.is_control() && c != '\x1b' {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

const SGR_RESET: &str = "\x1b[0m";
const LINK_CLOSE: &str = "\x1b]8;;\x1b\\";

/// SGR styling and OSC 8 hyperlinks open at a line break are closed at the end of
/// that line and reopened on the next, so they don't bleed into padding and borders.
fn split_cell_lines(s: &str) -> Vec<String> {
    let mut sgr = String::new();
    let mut link: Option<String> = None;
    s.split('\n')
        .map(|line| {
            let mut out = format!("{}{}", sgr, link.as_deref().unwrap_or(""));
            out.push_str(line);
            track_ansi_state(line, &mut sgr, &mut link);
            if link.is_some() {
                out.push_str(LINK_CLOSE);
            }
            if !sgr.is_empty() {
                out.push_str(SGR_RESET);
            }
            out
        })
        .collect()
}

fn track_ansi_state(line: &str, sgr: &mut String, link: &mut Option<String>) {
    let mut rest = line;
    while let Some(pos) = rest.find('\x1b') {
        rest = &rest[pos..];
        let len = ansi_sequence_len(rest);
        let seq = &rest[..len];
        if let Some(params) = seq.strip_prefix("\x1b[").and_then(|p| p.strip_suffix('m')) {
            let first = params.split(';').next().unwrap_or("");
            if first.trim_start_matches('0').is_empty() {
                sgr.clear();
            }
            if params.contains(|c: char| c != '0' && c != ';') {
                sgr.push_str(seq);
            }
        } else if let Some(body) = seq.strip_prefix("\x1b]8;") {
            let uri = body
                .trim_end_matches('\x07')
                .trim_end_matches("\x1b\\")
                .split_once(';')
                .map_or("", |(_, uri)| uri);
            *link = (!uri.is_empty()).then(|| seq.to_string());
        }
        rest = &rest[len..];
    }
}

/// `s` must start with ESC.
fn ansi_sequence_len(s: &str) -> usize {
    let mut chars = s.char_indices().skip(1);
    match chars.next() {
        Some((_, '[')) => chars
            .find(|(_, c)| ('\x40'..='\x7e').contains(c))
            .map_or(s.len(), |(i, c)| i + c.len_utf8()),
        Some((_, ']')) => {
            let mut prev_esc = false;
            for (i, c) in chars {
                if c == '\x07' || (prev_esc && c == '\\') {
                    return i + 1;
                }
                prev_esc = c == '\x1b';
            }
            s.len()
        }
        Some((i, c)) => i + c.len_utf8(),
        None => 1,
    }
}

/// Renders a horizontal rule: `left`, then each column's span joined by `mid`, then `right`.
fn render_rule(widths: &[usize], chars: &TableChars, left: &str, mid: &str, right: &str) -> String {
    let spans: Vec<String> = widths
        .iter()
        .map(|w| chars.horizontal.repeat(w + 2))
        .collect();
    format!("{}{}{}\n", left, spans.join(mid), right)
}

fn render_row(
    cells: &[String],
    widths: &[usize],
    numeric: &[bool],
    chars: Option<&TableChars>,
    stripe: bool,
    row_index: Option<usize>,
) -> String {
    let split: Vec<Vec<String>> = cells.iter().map(|c| split_cell_lines(c)).collect();
    let height = split.iter().map(Vec::len).max().unwrap_or(1);
    (0..height)
        .map(|n| {
            let line: Vec<&str> = split
                .iter()
                .map(|lines| lines.get(n).map_or("", String::as_str))
                .collect();
            render_line(&line, widths, numeric, chars, stripe, row_index)
        })
        .collect()
}

fn render_line(
    cells: &[&str],
    widths: &[usize],
    numeric: &[bool],
    chars: Option<&TableChars>,
    stripe: bool,
    row_index: Option<usize>,
) -> String {
    let is_header = row_index.is_none();
    let dim = stripe && row_index.is_some_and(|i| i % 2 == 1);

    let padded: Vec<String> = cells
        .iter()
        .enumerate()
        .map(|(i, cell)| {
            let pad = widths[i] - display_width(cell);
            if is_header {
                let (left, right) = (" ".repeat(pad / 2), " ".repeat(pad - pad / 2));
                if stripe && !cell.is_empty() {
                    format!("{}\x1b[1m{}\x1b[0m{}", left, cell, right)
                } else {
                    format!("{}{}{}", left, cell, right)
                }
            } else if numeric[i] {
                format!("{}{}", " ".repeat(pad), cell)
            } else {
                format!("{}{}", cell, " ".repeat(pad))
            }
        })
        .collect();

    let mut s = String::new();

    if dim {
        s.push_str("\x1b[2m");
    }

    match chars {
        Some(chars) => {
            s.push_str(chars.vertical);
            for cell in &padded {
                s.push_str(&format!(" {} ", cell));
                s.push_str(chars.vertical);
            }
        }
        // Plain: two-space gutter, no trailing whitespace
        None => s.push_str(padded.join("  ").trim_end()),
    }

    if dim {
        s.push_str("\x1b[0m");
    }
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    mod parse_json {
        use super::*;

        #[test]
        fn array_of_objects() {
            let input = r#"[{"a": 1}, {"a": 2}]"#;
            let rows = parse_json(input).unwrap();
            assert_eq!(rows.len(), 2);
        }

        #[test]
        fn single_object() {
            let input = r#"{"a": 1, "b": 2}"#;
            let rows = parse_json(input).unwrap();
            assert_eq!(rows.len(), 1);
        }

        #[test]
        fn jsonl() {
            let input = "{\"a\": 1}\n{\"a\": 2}\n{\"a\": 3}";
            let rows = parse_json(input).unwrap();
            assert_eq!(rows.len(), 3);
        }

        #[test]
        fn jsonl_with_blank_lines() {
            let input = "{\"a\": 1}\n\n{\"a\": 2}\n";
            let rows = parse_json(input).unwrap();
            assert_eq!(rows.len(), 2);
        }

        #[test]
        fn empty_array() {
            assert_eq!(parse_json("[]").unwrap().len(), 0);
        }

        #[test]
        fn array_with_non_object_is_an_error() {
            let err = parse_json(r#"[{"a": 1}, 5]"#).unwrap_err();
            assert!(err.contains("index 1"), "{}", err);
        }

        #[test]
        fn pretty_printed_syntax_error_reports_real_location() {
            let err = parse_json("[\n  {\"a\": 1},\n]\n").unwrap_err();
            assert!(err.contains("line 3"), "{}", err);
        }

        #[test]
        fn jsonl_syntax_error_reports_line_number() {
            let err = parse_json("{\"a\": 1}\n{\"a\": 2}\n{\"a\": }\n").unwrap_err();
            assert!(err.contains("line 3"), "{}", err);
        }

        #[test]
        fn array_of_scalars_is_an_error() {
            assert!(parse_json("[1, 2, 3]").is_err());
        }
    }

    mod format_value {
        use super::*;

        #[test]
        fn null() {
            assert_eq!(format_value(&Value::Null), "null");
        }

        #[test]
        fn bool_true() {
            assert_eq!(format_value(&Value::Bool(true)), "true");
        }

        #[test]
        fn bool_false() {
            assert_eq!(format_value(&Value::Bool(false)), "false");
        }

        #[test]
        fn number_int() {
            assert_eq!(format_value(&serde_json::json!(42)), "42");
        }

        #[test]
        fn number_float() {
            assert_eq!(format_value(&serde_json::json!(2.5)), "2.5");
        }

        #[test]
        fn number_preserves_input_text() {
            for text in ["1.2000", "1.5e-7", "-0.0", "123456789012345678901234567890"] {
                let v: Value = serde_json::from_str(text).unwrap();
                assert_eq!(format_value(&v), text);
            }
        }

        #[test]
        fn number_exponent_gets_explicit_sign() {
            let v: Value = serde_json::from_str("1E3").unwrap();
            assert_eq!(format_value(&v), "1e+3");
        }

        #[test]
        fn string() {
            assert_eq!(format_value(&serde_json::json!("hello")), "hello");
        }

        #[test]
        fn string_control_chars_escaped_except_newline() {
            assert_eq!(
                format_value(&serde_json::json!("a\nb\tc\u{1}")),
                "a\nb\\tc\\u{1}"
            );
        }

        #[test]
        fn string_crlf_becomes_newline() {
            assert_eq!(format_value(&serde_json::json!("a\r\nb")), "a\nb");
        }

        #[test]
        fn string_unicode_mandatory_breaks_become_newlines() {
            assert_eq!(
                format_value(&serde_json::json!(
                    "a\rb\u{85}c\u{2028}d\u{2029}e\u{b}f\u{c}g"
                )),
                "a\nb\nc\nd\ne\nf\ng"
            );
        }
    }

    mod split_cell_lines {
        use super::*;

        #[test]
        fn plain_text() {
            assert_eq!(split_cell_lines("a\nb"), vec!["a", "b"]);
        }

        #[test]
        fn trailing_newline_keeps_blank_line() {
            assert_eq!(split_cell_lines("a\n"), vec!["a", ""]);
        }

        #[test]
        fn color_spanning_newline_is_closed_and_reopened() {
            assert_eq!(
                split_cell_lines("\x1b[31mred\nblue\x1b[0m"),
                vec!["\x1b[31mred\x1b[0m", "\x1b[31mblue\x1b[0m"]
            );
        }

        #[test]
        fn color_closed_before_newline_is_not_carried() {
            assert_eq!(
                split_cell_lines("\x1b[31mred\x1b[0m\nplain"),
                vec!["\x1b[31mred\x1b[0m", "plain"]
            );
        }

        #[test]
        fn stacked_colors_are_all_carried() {
            assert_eq!(
                split_cell_lines("\x1b[1m\x1b[31mx\ny"),
                vec!["\x1b[1m\x1b[31mx\x1b[0m", "\x1b[1m\x1b[31my\x1b[0m"]
            );
        }

        #[test]
        fn reset_with_params_starts_fresh_state() {
            assert_eq!(
                split_cell_lines("\x1b[31m\x1b[0;32mx\ny"),
                vec!["\x1b[31m\x1b[0;32mx\x1b[0m", "\x1b[0;32my\x1b[0m"]
            );
        }

        #[test]
        fn zero_padded_reset_clears_state() {
            assert_eq!(
                split_cell_lines("\x1b[31mx\x1b[00m\ny"),
                vec!["\x1b[31mx\x1b[00m", "y"]
            );
        }

        #[test]
        fn hyperlink_spanning_newline_is_closed_and_reopened() {
            assert_eq!(
                split_cell_lines("\x1b]8;;http://x.io\x1b\\one\ntwo\x1b]8;;\x1b\\"),
                vec![
                    "\x1b]8;;http://x.io\x1b\\one\x1b]8;;\x1b\\",
                    "\x1b]8;;http://x.io\x1b\\two\x1b]8;;\x1b\\"
                ]
            );
        }

        #[test]
        fn hyperlink_with_bel_terminator() {
            assert_eq!(
                split_cell_lines("\x1b]8;;http://x.io\x07one\ntwo\x1b]8;;\x07"),
                vec![
                    "\x1b]8;;http://x.io\x07one\x1b]8;;\x1b\\",
                    "\x1b]8;;http://x.io\x07two\x1b]8;;\x07"
                ]
            );
        }

        #[test]
        fn string_ansi_escape_preserved() {
            assert_eq!(
                format_value(&serde_json::json!("\x1b[31mred\x1b[0m")),
                "\x1b[31mred\x1b[0m"
            );
        }

        #[test]
        fn array() {
            assert_eq!(format_value(&serde_json::json!([1, 2, 3])), "[3 items]");
        }

        #[test]
        fn object() {
            assert_eq!(
                format_value(&serde_json::json!({"a": 1, "b": 2})),
                "{2 keys}"
            );
        }

        #[test]
        fn singular_counts() {
            assert_eq!(format_value(&serde_json::json!([1])), "[1 item]");
            assert_eq!(format_value(&serde_json::json!({"a": 1})), "{1 key}");
        }
    }

    mod display_width {
        use super::*;

        #[test]
        fn plain_ascii() {
            assert_eq!(display_width("hello"), 5);
        }

        #[test]
        fn ignores_csi_sequences() {
            assert_eq!(display_width("\x1b[31mred\x1b[0m"), 3);
        }

        #[test]
        fn ignores_osc_hyperlinks() {
            assert_eq!(
                display_width("\x1b]8;;http://x.io\x1b\\click\x1b]8;;\x1b\\"),
                5
            );
            assert_eq!(display_width("\x1b]8;;http://x.io\x07click\x1b]8;;\x07"), 5);
        }

        #[test]
        fn emoji_with_variation_selector() {
            assert_eq!(display_width("❤️"), 2);
        }

        #[test]
        fn zwj_emoji_sequence() {
            assert_eq!(display_width("👨‍👩‍👧"), 2);
        }
    }

    mod render_table {
        use super::*;
        use insta::assert_snapshot;

        fn assert_aligned(output: &str) {
            let widths: Vec<usize> = output.lines().map(display_width).collect();
            assert!(
                widths.windows(2).all(|w| w[0] == w[1]),
                "misaligned: {:?}\n{}",
                widths,
                output
            );
        }

        #[test]
        fn all_null_column_is_not_numeric() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"value": null}),
                serde_json::json!({"value": null}),
            ];
            assert_eq!(
                render_table(&rows, Style::Plain, false, false, false),
                "value\nnull\nnull\n"
            );
        }

        #[test]
        fn headers_are_centered() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "widget", "qty": 1200}),
                serde_json::json!({"name": "gadget", "qty": 3}),
            ];
            assert_eq!(
                render_table(&rows, Style::Unicode, false, false, false),
                "\
╭────────┬──────╮
│  name  │ qty  │
├────────┼──────┤
│ widget │ 1200 │
│ gadget │    3 │
╰────────┴──────╯
"
            );
        }

        #[test]
        fn headers_centered_per_line_and_outside_bold() {
            let rows: Vec<Value> = vec![serde_json::json!({"a\nbbb": "xxxxx"})];
            assert_eq!(
                render_table(&rows, Style::Plain, true, false, false),
                "  \x1b[1ma\x1b[0m\n \x1b[1mbbb\x1b[0m\nxxxxx\n"
            );
        }

        #[test]
        fn multiline_value() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": "x\nyy", "b": 1})];
            assert_eq!(
                render_table(&rows, Style::Unicode, false, false, false),
                "\
╭────┬───╮
│ a  │ b │
├────┼───┤
│ x  │ 1 │
│ yy │   │
╰────┴───╯
"
            );
        }

        #[test]
        fn multiline_header() {
            let rows: Vec<Value> = vec![serde_json::json!({"k\ney": 1, "a\tb": 2})];
            assert_eq!(
                render_table(&rows, Style::Unicode, false, false, false),
                "\
╭────┬──────╮
│ k  │ a\\tb │
│ ey │      │
├────┼──────┤
│  1 │    2 │
╰────┴──────╯
"
            );
        }

        #[test]
        fn multiline_value_color_does_not_bleed_into_border() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": "\x1b[31mred\nblue\x1b[0m"})];
            let output = render_table(&rows, Style::Unicode, false, true, false);
            assert_eq!(
                output,
                "\
╭──────╮
│ \x1b[31mred\x1b[0m  │
│ \x1b[31mblue\x1b[0m │
╰──────╯
"
            );
        }

        #[test]
        fn multiline_header_striped_plain_has_no_trailing_whitespace() {
            let rows: Vec<Value> = vec![serde_json::json!({"a\nb": 1, "c": 2})];
            let output = render_table(&rows, Style::Plain, true, false, false);
            assert_eq!(
                output,
                "\x1b[1ma\x1b[0m  \x1b[1mc\x1b[0m\n\x1b[1mb\x1b[0m\n1  2\n"
            );
        }

        #[test]
        fn row_lines_between_rows() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"a": "x\ny", "n": 1}),
                serde_json::json!({"a": "z", "n": 22}),
            ];
            assert_eq!(
                render_table(&rows, Style::Unicode, false, false, true),
                "\
╭───┬────╮
│ a │ n  │
├───┼────┤
│ x │  1 │
│ y │    │
├───┼────┤
│ z │ 22 │
╰───┴────╯
"
            );
        }

        #[test]
        fn row_lines_single_row_has_no_extra_rule() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": 1})];
            assert_eq!(
                render_table(&rows, Style::Ascii, false, false, true),
                "+---+\n| a |\n+---+\n| 1 |\n+---+\n"
            );
        }

        #[test]
        fn row_lines_no_header() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": 1}), serde_json::json!({"a": 2})];
            assert_eq!(
                render_table(&rows, Style::Ascii, false, true, true),
                "+---+\n| 1 |\n+---+\n| 2 |\n+---+\n"
            );
        }

        #[test]
        fn row_lines_plain_uses_blank_line() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"a": "x\ny"}),
                serde_json::json!({"a": "z"}),
            ];
            assert_eq!(
                render_table(&rows, Style::Plain, false, false, true),
                "a\nx\ny\n\nz\n"
            );
        }

        #[test]
        fn multiline_value_plain() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": "x\ny", "b": 1})];
            assert_eq!(
                render_table(&rows, Style::Plain, false, false, false),
                "a  b\nx  1\ny\n"
            );
        }

        #[test]
        fn multiline_value_trailing_newline_keeps_blank_line() {
            let rows: Vec<Value> = vec![serde_json::json!({"a": "x\n"})];
            assert_eq!(
                render_table(&rows, Style::Plain, false, false, false),
                "a\nx\n\n"
            );
        }

        #[test]
        fn multiline_value_striped_dims_each_line() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"a": "1"}),
                serde_json::json!({"a": "x\ny"}),
            ];
            let output = render_table(&rows, Style::Plain, true, true, false);
            assert_eq!(output, "1\n\x1b[2mx\x1b[0m\n\x1b[2my\x1b[0m\n");
        }

        #[test]
        fn zwj_emoji_header() {
            let rows: Vec<Value> = vec![serde_json::json!({"👨‍👩‍👧": 1})];
            assert_aligned(&render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn emoji_cells() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"a": "❤️", "b": 1}),
                serde_json::json!({"a": "xx", "b": 2}),
            ];
            assert_aligned(&render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn empty_input() {
            let rows: Vec<Value> = vec![];
            assert_eq!(render_table(&rows, Style::Unicode, false, false, false), "");
        }

        #[test]
        fn single_row() {
            let rows: Vec<Value> = vec![serde_json::json!({"name": "Alice", "age": 30})];
            assert_snapshot!(render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn single_row_ascii() {
            let rows: Vec<Value> = vec![serde_json::json!({"name": "Alice", "age": 30})];
            assert_snapshot!(render_table(&rows, Style::Ascii, false, false, false));
        }

        #[test]
        fn multiple_rows() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30}),
                serde_json::json!({"name": "Bob", "age": 25}),
                serde_json::json!({"name": "Charlie", "age": 35}),
            ];
            assert_snapshot!(render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn multiple_rows_with_stripe() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30}),
                serde_json::json!({"name": "Bob", "age": 25}),
                serde_json::json!({"name": "Charlie", "age": 35}),
                serde_json::json!({"name": "Diana", "age": 28}),
            ];
            assert_snapshot!(render_table(&rows, Style::Unicode, true, false, false));
        }

        #[test]
        fn sparse_data() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"a": 1}),
                serde_json::json!({"b": 2}),
                serde_json::json!({"a": 3, "b": 4}),
            ];
            assert_snapshot!(render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn preserves_key_order() {
            // Keys are in non-alphabetical order in the JSON; columns should match input order
            let rows = parse_json(r#"[{"zebra": 1, "apple": 2, "mango": 3}]"#).unwrap();
            let output = render_table(&rows, Style::Ascii, false, false, false);
            let header_line = output.lines().nth(1).unwrap();
            let headers: Vec<&str> = header_line
                .split('|')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            assert_eq!(headers, vec!["zebra", "apple", "mango"]);
        }

        #[test]
        fn multiple_rows_plain() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30, "city": "Austin"}),
                serde_json::json!({"name": "Bob", "age": 5, "city": "NYC"}),
            ];
            assert_eq!(
                render_table(&rows, Style::Plain, false, false, false),
                "name   age   city\nAlice   30  Austin\nBob      5  NYC\n"
            );
        }

        #[test]
        fn multiple_rows_plain_with_stripe() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30}),
                serde_json::json!({"name": "Bob", "age": 25}),
            ];
            assert_snapshot!(render_table(&rows, Style::Plain, true, false, false));
        }

        #[test]
        fn no_header() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30}),
                serde_json::json!({"name": "Bob", "age": 5}),
            ];
            assert_eq!(
                render_table(&rows, Style::Unicode, false, true, false),
                "╭───────┬────╮\n│ Alice │ 30 │\n│ Bob   │  5 │\n╰───────┴────╯\n"
            );
        }

        #[test]
        fn no_header_plain() {
            let rows: Vec<Value> = vec![
                serde_json::json!({"name": "Alice", "age": 30}),
                serde_json::json!({"name": "Bob", "age": 5}),
            ];
            assert_eq!(
                render_table(&rows, Style::Plain, false, true, false),
                "Alice  30\nBob     5\n"
            );
        }

        #[test]
        fn nested_values() {
            let rows: Vec<Value> = vec![serde_json::json!({"data": [1, 2, 3], "meta": {"x": 1}})];
            assert_snapshot!(render_table(&rows, Style::Unicode, false, false, false));
        }

        #[test]
        fn ansi_colored_values() {
            let green = "\x1b[32m●\x1b[0m";
            let red = "\x1b[31m●\x1b[0m";
            let rows: Vec<Value> = vec![
                serde_json::json!({"status": green, "name": "api-server"}),
                serde_json::json!({"status": red, "name": "db-worker"}),
            ];
            assert_snapshot!(render_table(&rows, Style::Ascii, false, false, false));
        }
    }

    mod config {
        use super::*;
        use std::fs;

        fn write_config(dir: &std::path::Path, body: &str) -> PathBuf {
            let path = dir.join("grdy").join("config.json");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, body).unwrap();
            path
        }

        #[test]
        fn prefers_xdg_config_home() {
            let xdg = tempfile::tempdir().unwrap();
            let platform = tempfile::tempdir().unwrap();
            let expected = write_config(xdg.path(), "{}");
            write_config(platform.path(), "{}");
            let path =
                Config::resolve_path(Some(xdg.path().into()), None, Some(platform.path().into()));
            assert_eq!(path, Some(expected));
        }

        #[test]
        fn ignores_empty_xdg_config_home() {
            let home = tempfile::tempdir().unwrap();
            let path = Config::resolve_path(Some("".into()), Some(home.path().into()), None);
            assert_eq!(
                path,
                Some(home.path().join(".config").join("grdy").join("config.json"))
            );
        }

        #[test]
        fn ignores_relative_xdg_config_home() {
            let home = tempfile::tempdir().unwrap();
            let path = Config::resolve_path(Some("rel".into()), Some(home.path().into()), None);
            assert_eq!(
                path,
                Some(home.path().join(".config").join("grdy").join("config.json"))
            );
        }

        #[test]
        fn falls_back_to_platform_dir_when_it_exists() {
            let xdg = tempfile::tempdir().unwrap();
            let platform = tempfile::tempdir().unwrap();
            let expected = write_config(platform.path(), "{}");
            let path =
                Config::resolve_path(Some(xdg.path().into()), None, Some(platform.path().into()));
            assert_eq!(path, Some(expected));
        }

        #[test]
        fn defaults_to_xdg_path_when_nothing_exists() {
            let xdg = tempfile::tempdir().unwrap();
            let platform = tempfile::tempdir().unwrap();
            let path =
                Config::resolve_path(Some(xdg.path().into()), None, Some(platform.path().into()));
            assert_eq!(path, Some(xdg.path().join("grdy").join("config.json")));
        }

        #[test]
        fn load_from_reads_settings() {
            let tmp = tempfile::tempdir().unwrap();
            let path = write_config(tmp.path(), r#"{"ascii": true, "stripe": true}"#);
            let config = Config::load_from(&path);
            assert!(config.ascii);
            assert!(config.stripe);
        }

        #[test]
        fn load_from_missing_file_returns_defaults() {
            let tmp = tempfile::tempdir().unwrap();
            let config = Config::load_from(&tmp.path().join("nope.json"));
            assert!(!config.ascii);
            assert!(!config.stripe);
        }

        #[test]
        fn load_from_invalid_file_returns_defaults() {
            let tmp = tempfile::tempdir().unwrap();
            let path = write_config(tmp.path(), r#"{"ascii": tru}"#);
            assert!(!Config::load_from(&path).ascii);
        }

        #[test]
        fn partial_config() {
            let config: Config = serde_json::from_str(r#"{"ascii": true}"#).unwrap();
            assert!(config.ascii);
            assert!(!config.stripe);
            assert!(!config.row_lines);
        }

        #[test]
        fn row_lines_config() {
            let config: Config = serde_json::from_str(r#"{"row_lines": true}"#).unwrap();
            assert!(config.row_lines);
        }
    }

    mod flatten_row {
        use super::*;
        use serde_json::json;

        fn keys(v: &Value) -> Vec<&str> {
            v.as_object().unwrap().keys().map(String::as_str).collect()
        }

        #[test]
        fn nested_objects_become_dotted_columns_in_order() {
            let row = flatten_row(
                &json!({"name": "Bob", "address": {"city": "LA", "state": "CA"}, "z": 1}),
            );
            assert_eq!(
                keys(&row),
                vec!["name", "address.city", "address.state", "z"]
            );
            assert_eq!(row["address.city"], json!("LA"));
        }

        #[test]
        fn deep_nesting() {
            assert_eq!(
                flatten_row(&json!({"a": {"b": {"c": 1}}})),
                json!({"a.b.c": 1})
            );
        }

        #[test]
        fn arrays_are_left_alone() {
            assert_eq!(
                flatten_row(&json!({"a": {"tags": [{"x": 1}]}})),
                json!({"a.tags": [{"x": 1}]})
            );
        }

        #[test]
        fn empty_object_is_kept() {
            assert_eq!(
                flatten_row(&json!({"a": {}, "b": {"c": {}}})),
                json!({"a": {}, "b.c": {}})
            );
        }

        #[test]
        fn later_value_wins_on_collision() {
            assert_eq!(
                flatten_row(&json!({"a.b": 1, "a": {"b": 2}})),
                json!({"a.b": 2})
            );
        }
    }

    mod setting {
        use super::*;

        #[test]
        fn falls_back_to_config() {
            assert!(setting(false, false, true));
            assert!(!setting(false, false, false));
        }

        #[test]
        fn flag_turns_on() {
            assert!(setting(true, false, false));
        }

        #[test]
        fn negation_turns_off() {
            assert!(!setting(false, true, true));
        }
    }

    mod no_color {
        use super::*;
        #[test]
        fn returns_true_when_set() {
            assert!(no_color(Some(OsStr::new("1"))));
        }

        #[test]
        fn returns_true_when_empty() {
            assert!(no_color(Some(OsStr::new(""))));
        }

        #[test]
        fn returns_false_when_unset() {
            assert!(!no_color(None));
        }
    }
}
