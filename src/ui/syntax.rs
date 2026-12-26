use crate::appearance::Palette;
use gpui_kit::{FontWeight, HighlightStyle, rgb};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenKind {
    Comment,
    String,
    Keyword,
    Type,
    Function,
    Number,
    Annotation,
    Key,
}

fn style_for(kind: TokenKind, colors: Palette) -> HighlightStyle {
    match kind {
        TokenKind::Comment => HighlightStyle {
            color: Some(rgb(colors.muted).into()),
            ..Default::default()
        },
        TokenKind::String => HighlightStyle {
            color: Some(rgb(colors.green).into()),
            ..Default::default()
        },
        TokenKind::Keyword => HighlightStyle {
            color: Some(rgb(colors.purple).into()),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        },
        TokenKind::Type => HighlightStyle {
            color: Some(rgb(colors.cyan).into()),
            ..Default::default()
        },
        TokenKind::Function => HighlightStyle {
            color: Some(rgb(colors.blue).into()),
            ..Default::default()
        },
        TokenKind::Number => HighlightStyle {
            color: Some(rgb(colors.warning).into()),
            ..Default::default()
        },
        TokenKind::Annotation => HighlightStyle {
            color: Some(rgb(colors.brand).into()),
            ..Default::default()
        },
        TokenKind::Key => HighlightStyle {
            color: Some(rgb(colors.cyan).into()),
            ..Default::default()
        },
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LangStyle {
    CLike,
    Python,
    Shell,
    Sql,
    Config,
    Markup,
    Markdown,
    Plain,
}

fn lang_style(lang: &str) -> LangStyle {
    match lang {
        "rust" | "java" | "kotlin" | "javascript" | "typescript" | "tsx" | "jsx" | "go" | "c"
        | "cpp" | "csharp" | "css" => LangStyle::CLike,
        "python" => LangStyle::Python,
        "bash" | "powershell" => LangStyle::Shell,
        "sql" => LangStyle::Sql,
        "json" | "toml" | "yaml" => LangStyle::Config,
        "xml" | "html" => LangStyle::Markup,
        "markdown" => LangStyle::Markdown,
        _ => LangStyle::Plain,
    }
}

fn is_keyword(lang: &str, word: &str) -> bool {
    let lower;
    let w = if lang == "sql" {
        lower = word.to_ascii_uppercase();
        lower.as_str()
    } else {
        word
    };
    match lang {
        "rust" => matches!(
            w,
            "fn" | "let"
                | "mut"
                | "const"
                | "static"
                | "pub"
                | "crate"
                | "super"
                | "self"
                | "Self"
                | "mod"
                | "use"
                | "struct"
                | "enum"
                | "trait"
                | "impl"
                | "type"
                | "where"
                | "for"
                | "in"
                | "while"
                | "loop"
                | "if"
                | "else"
                | "match"
                | "return"
                | "break"
                | "continue"
                | "as"
                | "ref"
                | "move"
                | "async"
                | "await"
                | "unsafe"
                | "extern"
                | "dyn"
                | "true"
                | "false"
                | "Some"
                | "None"
                | "Ok"
                | "Err"
        ),
        "java" | "kotlin" => matches!(
            w,
            "package"
                | "import"
                | "public"
                | "private"
                | "protected"
                | "internal"
                | "class"
                | "interface"
                | "enum"
                | "record"
                | "object"
                | "extends"
                | "implements"
                | "static"
                | "final"
                | "val"
                | "var"
                | "fun"
                | "void"
                | "abstract"
                | "synchronized"
                | "volatile"
                | "override"
                | "data"
                | "sealed"
                | "companion"
                | "if"
                | "else"
                | "for"
                | "while"
                | "do"
                | "switch"
                | "case"
                | "when"
                | "default"
                | "return"
                | "break"
                | "continue"
                | "new"
                | "this"
                | "super"
                | "throw"
                | "throws"
                | "try"
                | "catch"
                | "finally"
                | "instanceof"
                | "is"
                | "in"
                | "as"
                | "null"
                | "true"
                | "false"
                | "suspend"
                | "boolean"
                | "int"
                | "long"
                | "double"
                | "float"
                | "byte"
                | "short"
                | "char"
        ),
        "javascript" | "typescript" | "tsx" | "jsx" => matches!(
            w,
            "import"
                | "export"
                | "from"
                | "default"
                | "const"
                | "let"
                | "var"
                | "function"
                | "class"
                | "extends"
                | "implements"
                | "interface"
                | "type"
                | "enum"
                | "return"
                | "if"
                | "else"
                | "for"
                | "of"
                | "in"
                | "while"
                | "switch"
                | "case"
                | "break"
                | "continue"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "new"
                | "this"
                | "super"
                | "async"
                | "await"
                | "typeof"
                | "instanceof"
                | "as"
                | "readonly"
                | "public"
                | "private"
                | "protected"
                | "null"
                | "undefined"
                | "true"
                | "false"
        ),
        "python" => matches!(
            w,
            "def"
                | "class"
                | "import"
                | "from"
                | "as"
                | "return"
                | "if"
                | "elif"
                | "else"
                | "for"
                | "while"
                | "in"
                | "not"
                | "and"
                | "or"
                | "is"
                | "with"
                | "try"
                | "except"
                | "finally"
                | "raise"
                | "pass"
                | "break"
                | "continue"
                | "lambda"
                | "yield"
                | "async"
                | "await"
                | "None"
                | "True"
                | "False"
                | "self"
        ),
        "go" => matches!(
            w,
            "package"
                | "import"
                | "func"
                | "var"
                | "const"
                | "type"
                | "struct"
                | "interface"
                | "map"
                | "chan"
                | "go"
                | "defer"
                | "select"
                | "return"
                | "if"
                | "else"
                | "for"
                | "range"
                | "switch"
                | "case"
                | "default"
                | "break"
                | "continue"
                | "fallthrough"
                | "nil"
                | "true"
                | "false"
        ),
        "c" | "cpp" | "csharp" => matches!(
            w,
            "if" | "else"
                | "for"
                | "while"
                | "do"
                | "switch"
                | "case"
                | "default"
                | "return"
                | "break"
                | "continue"
                | "struct"
                | "class"
                | "enum"
                | "typedef"
                | "using"
                | "namespace"
                | "template"
                | "public"
                | "private"
                | "protected"
                | "static"
                | "const"
                | "constexpr"
                | "virtual"
                | "override"
                | "void"
                | "int"
                | "long"
                | "float"
                | "double"
                | "char"
                | "bool"
                | "auto"
                | "new"
                | "delete"
                | "nullptr"
                | "null"
                | "true"
                | "false"
                | "include"
        ),
        "bash" | "powershell" => matches!(
            w,
            "if" | "then"
                | "else"
                | "elif"
                | "fi"
                | "for"
                | "in"
                | "do"
                | "done"
                | "while"
                | "case"
                | "esac"
                | "function"
                | "return"
                | "export"
                | "local"
                | "param"
                | "foreach"
                | "true"
                | "false"
        ),
        "sql" => matches!(
            w,
            "SELECT"
                | "FROM"
                | "WHERE"
                | "JOIN"
                | "LEFT"
                | "RIGHT"
                | "INNER"
                | "OUTER"
                | "ON"
                | "AND"
                | "OR"
                | "NOT"
                | "IN"
                | "IS"
                | "NULL"
                | "AS"
                | "GROUP"
                | "BY"
                | "ORDER"
                | "ASC"
                | "DESC"
                | "LIMIT"
                | "OFFSET"
                | "INSERT"
                | "INTO"
                | "VALUES"
                | "UPDATE"
                | "SET"
                | "DELETE"
                | "CREATE"
                | "ALTER"
                | "DROP"
                | "TABLE"
                | "INDEX"
                | "VIEW"
                | "PRIMARY"
                | "KEY"
                | "FOREIGN"
                | "REFERENCES"
                | "WITH"
                | "UNION"
                | "DISTINCT"
                | "HAVING"
                | "CASE"
                | "WHEN"
                | "THEN"
                | "ELSE"
                | "END"
                | "TRUE"
                | "FALSE"
        ),
        "json" | "toml" | "yaml" => matches!(w, "true" | "false" | "null" | "yes" | "no"),
        _ => false,
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn push_span(
    out: &mut Vec<(Range<usize>, HighlightStyle)>,
    start: usize,
    end: usize,
    kind: TokenKind,
    colors: Palette,
) {
    if start < end {
        out.push((start..end, style_for(kind, colors)));
    }
}

fn tokenize_markdown_line(line: &str, colors: Palette) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    let lead = line.len() - trimmed.len();
    if trimmed.starts_with('#') || trimmed.starts_with("```") {
        push_span(&mut out, lead, line.len(), TokenKind::Keyword, colors);
        return out;
    }
    if trimmed.starts_with('>') {
        push_span(&mut out, lead, line.len(), TokenKind::Comment, colors);
        return out;
    }
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::String, colors);
            continue;
        }
        if bytes[i] == b'[' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
                push_span(&mut out, start, i, TokenKind::Function, colors);
                if i < bytes.len() && bytes[i] == b'(' {
                    let u_start = i;
                    i += 1;
                    while i < bytes.len() && bytes[i] != b')' {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                    push_span(&mut out, u_start, i, TokenKind::Type, colors);
                }
                continue;
            }
            continue;
        }
        i += 1;
    }
    out
}

fn tokenize_line(
    line: &str,
    lang: &str,
    style: LangStyle,
    in_block_comment: &mut bool,
    colors: Palette,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if style == LangStyle::Markdown {
        return tokenize_markdown_line(line, colors);
    }
    if style == LangStyle::Plain {
        return Vec::new();
    }
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    if *in_block_comment {
        let end_pat = if style == LangStyle::Markup {
            b"-->".as_slice()
        } else {
            b"*/".as_slice()
        };
        if let Some(pos) = find_bytes(&bytes[i..], end_pat) {
            let end = i + pos + end_pat.len();
            push_span(&mut out, 0, end, TokenKind::Comment, colors);
            *in_block_comment = false;
            i = end;
        } else {
            push_span(&mut out, 0, len, TokenKind::Comment, colors);
            return out;
        }
    }

    while i < len {
        let b = bytes[i];

        // Comments
        if style == LangStyle::CLike || style == LangStyle::Sql {
            if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' && style == LangStyle::CLike {
                push_span(&mut out, i, len, TokenKind::Comment, colors);
                break;
            }
            if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' && style == LangStyle::Sql {
                push_span(&mut out, i, len, TokenKind::Comment, colors);
                break;
            }
            if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                if let Some(pos) = find_bytes(&bytes[i + 2..], b"*/") {
                    let end = i + 2 + pos + 2;
                    push_span(&mut out, i, end, TokenKind::Comment, colors);
                    i = end;
                } else {
                    push_span(&mut out, i, len, TokenKind::Comment, colors);
                    *in_block_comment = true;
                    break;
                }
                continue;
            }
        }
        if matches!(
            style,
            LangStyle::Python | LangStyle::Shell | LangStyle::Config
        ) && b == b'#'
            && lang != "json"
        {
            push_span(&mut out, i, len, TokenKind::Comment, colors);
            break;
        }
        if style == LangStyle::Markup && i + 4 <= len && &bytes[i..i + 4] == b"<!--" {
            if let Some(pos) = find_bytes(&bytes[i + 4..], b"-->") {
                let end = i + 4 + pos + 3;
                push_span(&mut out, i, end, TokenKind::Comment, colors);
                i = end;
            } else {
                push_span(&mut out, i, len, TokenKind::Comment, colors);
                *in_block_comment = true;
                break;
            }
            continue;
        }

        // Strings
        if b == b'"' || b == b'\'' || (b == b'`' && style == LangStyle::CLike) {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            // In JSON/TOML/YAML, quoted string followed by ':' is a key.
            let mut j = i;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let kind = if style == LangStyle::Config && j < len && bytes[j] == b':' {
                TokenKind::Key
            } else {
                TokenKind::String
            };
            push_span(&mut out, start, i, kind, colors);
            continue;
        }

        // Annotations / attributes (@Override, #[derive(...)])
        if b == b'@' && i + 1 < len && is_ident_start(bytes[i + 1]) {
            let start = i;
            i += 1;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Annotation, colors);
            continue;
        }
        if lang == "rust" && b == b'#' && i + 1 < len && bytes[i + 1] == b'[' {
            let start = i;
            while i < len && bytes[i] != b']' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Annotation, colors);
            continue;
        }

        // Markup tags
        if style == LangStyle::Markup && b == b'<' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'/' {
                i += 1;
            }
            while i < len && (is_ident_continue(bytes[i]) || bytes[i] == b'-' || bytes[i] == b':') {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Keyword, colors);
            continue;
        }

        // Numbers
        if b.is_ascii_digit() && (i == 0 || !is_ident_continue(bytes[i - 1])) {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            push_span(&mut out, start, i, TokenKind::Number, colors);
            continue;
        }

        // Identifiers / keywords / types / function calls / config keys
        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len
                && (is_ident_continue(bytes[i]) || (style == LangStyle::Config && bytes[i] == b'-'))
            {
                i += 1;
            }
            let word = &line[start..i];
            let mut j = i;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let is_config_key =
                style == LangStyle::Config && j < len && (bytes[j] == b':' || bytes[j] == b'=');
            if is_keyword(lang, word) {
                push_span(&mut out, start, i, TokenKind::Keyword, colors);
            } else if is_config_key {
                push_span(&mut out, start, i, TokenKind::Key, colors);
            } else if j < len && bytes[j] == b'(' && style != LangStyle::Config {
                push_span(&mut out, start, i, TokenKind::Function, colors);
            } else if word.as_bytes()[0].is_ascii_uppercase()
                && word.chars().any(|c| c.is_ascii_lowercase())
                && style != LangStyle::Sql
            {
                push_span(&mut out, start, i, TokenKind::Type, colors);
            }
            continue;
        }

        i += 1;
    }

    out
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub(super) fn lang_for_extension(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "py" => "python",
        "go" => "go",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "xml" | "html" | "svg" => "xml",
        "css" | "scss" => "css",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" => "powershell",
        "md" | "markdown" | "mdx" => "markdown",
        "c" | "h" => "c",
        "cpp" | "hpp" | "cc" => "cpp",
        "cs" => "csharp",
        _ => "text",
    }
}

pub(super) fn highlight_lines(
    text: &str,
    lang: &str,
    colors: Palette,
) -> Vec<Vec<(Range<usize>, HighlightStyle)>> {
    let style = lang_style(lang);
    let mut in_block_comment = false;
    text.lines()
        .map(|line| tokenize_line(line, lang, style, &mut in_block_comment, colors))
        .collect()
}

pub(super) fn highlight_text(
    text: &str,
    lang: &str,
    colors: Palette,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let style = lang_style(lang);
    let mut in_block_comment = false;
    let mut normalized = String::with_capacity(text.len());
    let mut spans = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if idx > 0 {
            normalized.push('\n');
        }
        let offset = normalized.len();
        normalized.push_str(line);
        for (range, hl) in tokenize_line(line, lang, style, &mut in_block_comment, colors) {
            spans.push((offset + range.start..offset + range.end, hl));
        }
    }
    (normalized, spans)
}

#[cfg(test)]
mod tests {
    use super::{highlight_lines, highlight_text};
    use crate::appearance::Palette;

    const TEST_PALETTE: Palette = Palette {
        bg: 0x0e1015,
        panel: 0x0a0b0f,
        card: 0x14171f,
        elevated: 0x1a1e28,
        border: 0x262a36,
        border_subtle: 0x1b1e28,
        text: 0xd5d2cb,
        muted: 0x86858f,
        accent: 0x9b87f0,
        on_accent: 0x0b0c10,
        selected: 0x1d202b,
        brand: 0x9b87f0,
        brand_soft: 0x211936,
        error_bg: 0x241416,
        error_text: 0xe08080,
        warning: 0xdca95a,
        green: 0x76bc90,
        green_bg: 0x112118,
        cyan: 0x76aec4,
        cyan_bg: 0x111f26,
        blue: 0x84a0c6,
        purple: 0xb096df,
        purple_bg: 0x1c1528,
        amber_bg: 0x241c10,
        emerald: 0x76bc90,
    };

    #[test]
    fn highlights_multiline_block_comment_and_keywords() {
        let src = "/* start\n   middle */\npublic class Foo {\n    int x = 42;\n}";
        let lines = highlight_lines(src, "java", TEST_PALETTE);
        assert_eq!(lines.len(), 5);
        assert!(!lines[0].is_empty());
        assert!(!lines[1].is_empty());
        assert!(lines[2].len() >= 3); // public, class, Foo
        assert!(lines[3].len() >= 2); // int, 42
    }

    #[test]
    fn handles_utf8_without_splitting_chars() {
        let src = "// Привет мир\nlet s = \"Тест\";\nlet n = 123;";
        let lines = highlight_lines(src, "rust", TEST_PALETTE);
        for (line, spans) in src.lines().zip(lines.iter()) {
            let mut last_end = 0;
            for (r, _) in spans {
                assert!(r.start >= last_end && r.start < r.end && r.end <= line.len());
                assert!(line.is_char_boundary(r.start) && line.is_char_boundary(r.end));
                last_end = r.end;
            }
        }
    }

    #[test]
    fn highlight_text_preserves_multiline_offsets_and_blank_lines() {
        let src = "fn main() {\r\n\r\n    // Привет\r\n    let x = 42;\r\n}";
        let (normalized, spans) = highlight_text(src, "rust", TEST_PALETTE);
        assert_eq!(
            normalized,
            "fn main() {\n\n    // Привет\n    let x = 42;\n}"
        );
        assert!(!spans.is_empty());
        let mut last_end = 0;
        for (r, _) in &spans {
            assert!(r.start >= last_end && r.start < r.end && r.end <= normalized.len());
            assert!(normalized.is_char_boundary(r.start) && normalized.is_char_boundary(r.end));
            last_end = r.end;
        }
    }
}
