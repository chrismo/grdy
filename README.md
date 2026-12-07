# Griddy

A CLI tool to render JSON data as tables.

Binary name: `grdy`

## Installation

### Homebrew (macOS)

```bash
brew install chrismo/grdy/grdy
```

### Shell installer

```bash
curl -fsSL https://raw.githubusercontent.com/chrismo/grdy/main/install.sh | bash
```

This installs to `~/.local/bin`. Make sure it's in your PATH:
```bash
export PATH="$HOME/.local/bin:$PATH"
```

To install a specific version:

```bash
curl -fsSL https://raw.githubusercontent.com/chrismo/grdy/main/install.sh | bash -s v0.8.0
```

## Usage

```bash
# From stdin
echo '[{"name": "Alice", "age": 30}, {"name": "Bob", "age": 25}]' | grdy

# From file
grdy data.json
```

Example output:
```
╭───────┬─────╮
│ name  │ age │
├───────┼─────┤
│ Alice │  30 │
│ Bob   │  25 │
╰───────┴─────╯
```

With `--ascii`:
```
+-------+-----+
| name  | age |
+-------+-----+
| Alice |  30 |
| Bob   |  25 |
+-------+-----+
```

With `--plain`:
```
name   age
Alice   30
Bob     25
```

Handles sparse keys, nested structures, and mixed types:
```bash
echo '[
  {"name": "Alice", "role": "admin", "active": true, "tags": ["go", "rust"]},
  {"name": "Bob", "role": "user", "active": false, "meta": {"level": 5}},
  {"name": "Charlie", "active": true, "score": 92.5}
]' | grdy
```
```
╭─────────┬───────┬────────┬───────────┬─────────┬───────╮
│  name   │ role  │ active │   tags    │  meta   │ score │
├─────────┼───────┼────────┼───────────┼─────────┼───────┤
│ Alice   │ admin │ true   │ [2 items] │         │       │
│ Bob     │ user  │ false  │           │ {1 key} │       │
│ Charlie │       │ true   │           │         │  92.5 │
╰─────────┴───────┴────────┴───────────┴─────────┴───────╯
```

### Options

- `-a, --ascii` - Use ASCII instead of Unicode box-drawing
- `-s, --stripe` - Dim alternate rows for readability
- `-p, --plain` - Aligned columns only, no borders or lines
- `-H, --no-header` - Hide the header row
- `-r, --row-lines` - Draw a line between rows (a blank line with `--plain`); useful with multi-line cells
- `-f, --flatten` - Expand nested objects into dotted columns (`address.city`); arrays still show as `[N items]`

### Input formats

- JSON array of objects
- Single JSON object
- JSONL (newline-delimited JSON)

Arrays must contain only objects. Nested arrays display as `[N items]` and nested objects as `{N keys}` (singular for 1).
Numeric columns are right-aligned. Newlines in strings and keys render as multi-line cells. Other control characters (e.g. tabs) are shown escaped (`\t`).

### Configuration

Create `~/.config/grdy/config.json` (or `$XDG_CONFIG_HOME/grdy/config.json`) to set defaults:

```json
{
  "ascii": false,
  "stripe": false,
  "plain": false,
  "no_header": false,
  "row_lines": false,
  "flatten": false
}
```

CLI flags override config file settings. Each option has a negating flag to turn it off for one run: `--no-ascii`, `--no-stripe`, `--no-plain`, `--header`, `--no-row-lines`, `--no-flatten`. When a flag and its negation are both given, the last one wins. A style flag (`--ascii`, `--plain`) also beats the other style set in config.

## License

BSD 3-Clause
