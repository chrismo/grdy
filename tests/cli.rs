use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Output, Stdio};

fn grdy() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_grdy"));
    cmd.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
    cmd
}

fn run_with_stdin(args: &[&str], input: &[u8]) -> Output {
    let mut child = grdy()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn renders_stdin() {
    let out = run_with_stdin(&["-p"], br#"[{"a": 1}]"#);
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "a\n1\n");
}

#[test]
fn missing_file_is_an_error_not_a_panic() {
    let out = grdy().arg("no-such-file.json").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("no-such-file.json"),
        "{}",
        stderr(&out)
    );
    assert!(!stderr(&out).contains("panicked"), "{}", stderr(&out));
}

#[test]
fn non_utf8_input_is_an_error_not_a_panic() {
    let out = run_with_stdin(&[], b"[{\"a\": \"\xff\"}]");
    assert_eq!(out.status.code(), Some(1));
    assert!(!stderr(&out).contains("panicked"), "{}", stderr(&out));
}

#[test]
fn closed_stdout_exits_quietly() {
    let input: String = format!(
        "[{}]",
        (0..200_000)
            .map(|i| format!(r#"{{"a":{}}}"#, i))
            .collect::<Vec<_>>()
            .join(",")
    );
    let mut child = grdy()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first)
        .unwrap();
    // stdout reader dropped here, closing the pipe
    let out = child.wait_with_output().unwrap();
    assert!(!stderr(&out).contains("panicked"), "{}", stderr(&out));
}

#[test]
fn invalid_config_warns_and_uses_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("grdy")).unwrap();
    std::fs::write(
        tmp.path().join("grdy").join("config.json"),
        r#"{"plain": tru}"#,
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_grdy"))
        .env("XDG_CONFIG_HOME", tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"[{"a": 1}]"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(stderr(&out).contains("config.json"), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("╭"));
}

#[test]
fn newlines_in_keys_and_values_render_as_lines() {
    let out = run_with_stdin(&[], br#"{"multi\nline":"this\nis\nawesome"}"#);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "\
╭─────────╮
│  multi  │
│  line   │
├─────────┤
│ this    │
│ is      │
│ awesome │
╰─────────╯
"
    );
}

#[test]
fn row_lines_flag() {
    for flag in ["-r", "--row-lines"] {
        let out = run_with_stdin(&["-p", flag], br#"[{"a":1},{"a":2}]"#);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "a\n1\n\n2\n");
    }
}

fn run_with_config(config: &str, args: &[&str]) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("grdy")).unwrap();
    std::fs::write(dir.path().join("grdy/config.json"), config).unwrap();
    let mut child = grdy()
        .env("XDG_CONFIG_HOME", dir.path())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"[{"a":1},{"a":2}]"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn negating_flags_override_config() {
    let all_on = r#"{"plain": true, "no_header": true, "row_lines": true}"#;
    assert_eq!(run_with_config(all_on, &[]), "1\n\n2\n");
    assert_eq!(run_with_config(all_on, &["--no-row-lines"]), "1\n2\n");
    assert_eq!(
        run_with_config(all_on, &["--header", "--no-row-lines"]),
        "a\n1\n2\n"
    );
    assert_eq!(
        run_with_config(r#"{"plain": true}"#, &["--no-plain"]),
        "╭───╮\n│ a │\n├───┤\n│ 1 │\n│ 2 │\n╰───╯\n"
    );
    assert_eq!(
        run_with_config(r#"{"ascii": true}"#, &["--no-ascii", "-H"]),
        "╭───╮\n│ 1 │\n│ 2 │\n╰───╯\n"
    );
}

#[test]
fn last_of_flag_and_negation_wins() {
    assert_eq!(
        run_with_config("{}", &["-p", "-H", "--header"]),
        "a\n1\n2\n"
    );
    assert_eq!(run_with_config("{}", &["-p", "--header", "-H"]), "1\n2\n");
}

#[test]
fn cli_style_beats_config_style() {
    assert_eq!(
        run_with_config(r#"{"plain": true}"#, &["--ascii", "-H"]),
        "+---+\n| 1 |\n| 2 |\n+---+\n"
    );
    assert_eq!(
        run_with_config(r#"{"ascii": true}"#, &["--plain", "-H"]),
        "1\n2\n"
    );
}

#[test]
fn flatten_flag() {
    let input =
        br#"[{"name":"Bob","address":{"city":"LA","state":"CA"}},{"name":"Al","address":null}]"#;
    let expected = "\
name  address.city  address.state  address
Bob   LA            CA
Al                                 null
";
    for flag in ["-f", "--flatten"] {
        let out = run_with_stdin(&["-p", flag], input);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    assert_eq!(
        run_with_config(
            r#"{"flatten": true, "plain": true}"#,
            &["--no-flatten", "-H"]
        ),
        "1\n2\n"
    );
}
