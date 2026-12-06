/// ชนิดของ Token พื้นฐานที่เราสนใจสำหรับภาษาตระกูล C และ Rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Ident(String),
    OpenBrace,    // {
    CloseBrace,   // }
    OpenParen,    // (
    CloseParen,   // )
    OpenBracket,  // [
    CloseBracket, // ]
    Semicolon,    // ;
    Colon,        // :
    Comma,        // ,
    Eq,           // =
    Dot,          // .
    Arrow,        // ->
    ColonColon,   // ::
    Lt,           // <
    Gt,           // >
    Hash,         // #
    Bang,         // !
    At,           // @
    Star,         // *
    Amp,          // &
    Tilde,        // ~
    Other,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

/// Tokenizer แบบเรียบง่าย:
/// - ตัดคอมเมนต์ // และ /* ... */ ออก
/// - ข้ามข้อความใน String "..." และ char '...' เพื่อไม่ให้ปีกกา/วงเล็บข้างในมาหลอกตัวนับ
#[allow(dead_code)]
pub fn tokenize(input: &str) -> Vec<Token> {
    tokenize_with_options(input, false)
}

/// Tokenizer พร้อมตัวเลือกข้าม Preprocessor Directives (#include, #define, ...) สำหรับ C/C++
pub fn tokenize_with_options(input: &str, skip_c_preprocessor: bool) -> Vec<Token> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut line = 1;
    let mut at_line_start = true;

    while i < len {
        let ch = chars[i];

        // 1. นับบรรทัด
        if ch == '\n' {
            line += 1;
            i += 1;
            at_line_start = true;
            continue;
        }

        // 2. ข้าม Whitespace
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // 3. ข้าม C/C++ Preprocessor directive ที่ขึ้นต้นบรรทัดด้วย # (รองรับ \ ต่อบรรทัด)
        if skip_c_preprocessor && at_line_start && ch == '#' {
            i += 1;
            while i < len {
                if chars[i] == '\\' {
                    if i + 1 < len && chars[i + 1] == '\n' {
                        line += 1;
                        i += 2;
                        continue;
                    }
                    if i + 2 < len && chars[i + 1] == '\r' && chars[i + 2] == '\n' {
                        line += 1;
                        i += 3;
                        continue;
                    }
                }
                if chars[i] == '\n' {
                    line += 1;
                    i += 1;
                    break;
                }
                i += 1;
            }
            at_line_start = true;
            continue;
        }

        // 4. ข้าม Single-line comment: // ...
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }

        // 5. ข้าม Multi-line comment: /* ... */
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                if chars[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i += 2; // ข้าม */
            at_line_start = false;
            continue;
        }

        at_line_start = false;

        // 6. ข้าม Rust raw / byte / c string literal: r"...", r#"..."#, br#"..."#, cr#"..."#, b"...", c"..."
        if ch == 'r' {
            if let Some(next_i) = try_skip_raw_string(&chars, i, &mut line) {
                i = next_i;
                continue;
            }
        }
        if (ch == 'b' || ch == 'c') && i + 1 < len {
            if chars[i + 1] == 'r' {
                if let Some(next_i) = try_skip_raw_string(&chars, i + 1, &mut line) {
                    i = next_i;
                    continue;
                }
            } else if chars[i + 1] == '"' {
                i = skip_quoted_string(&chars, i + 1, &mut line);
                continue;
            } else if ch == 'b' && chars[i + 1] == '\'' {
                if let Some(next_i) = try_skip_char_literal(&chars, i + 1) {
                    i = next_i;
                    continue;
                }
            }
        }

        // 7. ข้าม String literal: "..."
        if ch == '"' {
            i = skip_quoted_string(&chars, i, &mut line);
            continue;
        }

        // 8. ข้าม Char literal: '...' (แยกให้ออกจาก Rust lifetime เช่น 'static, 'a)
        if ch == '\'' {
            if let Some(next_i) = try_skip_char_literal(&chars, i) {
                i = next_i;
            } else {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 1;
            }
            continue;
        }

        // 9. ตรวจสอบสัญลักษณ์เดี่ยวและคู่
        match ch {
            '{' => {
                tokens.push(Token { kind: TokenKind::OpenBrace, line });
                i += 1;
            }
            '}' => {
                tokens.push(Token { kind: TokenKind::CloseBrace, line });
                i += 1;
            }
            '(' => {
                tokens.push(Token { kind: TokenKind::OpenParen, line });
                i += 1;
            }
            ')' => {
                tokens.push(Token { kind: TokenKind::CloseParen, line });
                i += 1;
            }
            '[' => {
                tokens.push(Token { kind: TokenKind::OpenBracket, line });
                i += 1;
            }
            ']' => {
                tokens.push(Token { kind: TokenKind::CloseBracket, line });
                i += 1;
            }
            ';' => {
                tokens.push(Token { kind: TokenKind::Semicolon, line });
                i += 1;
            }
            ',' => {
                tokens.push(Token { kind: TokenKind::Comma, line });
                i += 1;
            }
            '.' => {
                tokens.push(Token { kind: TokenKind::Dot, line });
                i += 1;
            }
            '#' => {
                tokens.push(Token { kind: TokenKind::Hash, line });
                i += 1;
            }
            '@' => {
                tokens.push(Token { kind: TokenKind::At, line });
                i += 1;
            }
            '*' => {
                tokens.push(Token { kind: TokenKind::Star, line });
                i += 1;
            }
            '~' => {
                tokens.push(Token { kind: TokenKind::Tilde, line });
                i += 1;
            }
            '-' if i + 1 < len && chars[i + 1] == '>' => {
                tokens.push(Token { kind: TokenKind::Arrow, line });
                i += 2;
            }
            ':' if i + 1 < len && chars[i + 1] == ':' => {
                tokens.push(Token { kind: TokenKind::ColonColon, line });
                i += 2;
            }
            ':' => {
                tokens.push(Token { kind: TokenKind::Colon, line });
                i += 1;
            }
            '=' if i + 1 < len && (chars[i + 1] == '=' || chars[i + 1] == '>') => {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 2;
            }
            '=' => {
                tokens.push(Token { kind: TokenKind::Eq, line });
                i += 1;
            }
            '!' if i + 1 < len && chars[i + 1] == '=' => {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 2;
            }
            '!' => {
                tokens.push(Token { kind: TokenKind::Bang, line });
                i += 1;
            }
            '&' if i + 1 < len && chars[i + 1] == '&' => {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 2;
            }
            '&' => {
                tokens.push(Token { kind: TokenKind::Amp, line });
                i += 1;
            }
            '<' if i + 1 < len && chars[i + 1] == '=' => {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 2;
            }
            '<' => {
                tokens.push(Token { kind: TokenKind::Lt, line });
                i += 1;
            }
            '>' if i + 1 < len && chars[i + 1] == '=' => {
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 2;
            }
            '>' => {
                tokens.push(Token { kind: TokenKind::Gt, line });
                i += 1;
            }
            _ if ch.is_alphabetic() || ch == '_' => {
                // อ่าน Identifier หรือ Keyword
                let start = i;
                while i < len && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                tokens.push(Token {
                    kind: TokenKind::Ident(ident),
                    line,
                });
            }
            _ => {
                // เครื่องหมายอื่นๆ (+, -, /, %, |, ฯลฯ)
                tokens.push(Token { kind: TokenKind::Other, line });
                i += 1;
            }
        }
    }

    tokens
}

fn skip_quoted_string(chars: &[char], quote_idx: usize, line: &mut usize) -> usize {
    let len = chars.len();
    let mut i = quote_idx + 1;
    while i < len && chars[i] != '"' {
        if chars[i] == '\\' && i + 1 < len {
            if chars[i + 1] == '\n' {
                *line += 1;
            }
            i += 2;
            continue;
        }
        if chars[i] == '\n' {
            *line += 1;
        }
        i += 1;
    }
    if i < len {
        i + 1
    } else {
        i
    }
}

/// ตรวจสอบว่า `'` ที่ตำแหน่ง `start` เป็น char literal จริงๆ (เช่น `'a'`, `'\n'`, `'\u{1234}'`)
/// เพื่อไม่ให้เข้าใจผิดว่า Rust lifetime (`'static`, `'a`) เป็น char literal แล้วกินโค้ดทั้งไฟล์
fn try_skip_char_literal(chars: &[char], start: usize) -> Option<usize> {
    let len = chars.len();
    if start + 1 >= len {
        return None;
    }

    if chars[start + 1] == '\\' {
        let limit = (start + 16).min(len);
        let mut k = start + 2;
        while k < limit {
            if chars[k] == '\n' {
                return None;
            }
            if chars[k] == '\'' {
                return Some(k + 1);
            }
            k += 1;
        }
        return None;
    }

    if chars[start + 1] != '\n'
        && chars[start + 1] != '\''
        && start + 2 < len
        && chars[start + 2] == '\''
    {
        return Some(start + 3);
    }

    None
}

/// ตรวจสอบและข้าม Rust raw string literal (`r"..."`, `r#"..."#`)
fn try_skip_raw_string(chars: &[char], start: usize, line: &mut usize) -> Option<usize> {
    let len = chars.len();
    let mut k = start + 1;
    let mut hashes = 0usize;
    while k < len && chars[k] == '#' {
        hashes += 1;
        k += 1;
    }
    if k >= len || chars[k] != '"' {
        return None;
    }
    k += 1; // ข้าม " เปิด

    while k < len {
        if chars[k] == '\n' {
            *line += 1;
        } else if chars[k] == '"' {
            let mut matched = 0usize;
            while matched < hashes && k + 1 + matched < len && chars[k + 1 + matched] == '#' {
                matched += 1;
            }
            if matched == hashes {
                return Some(k + 1 + hashes);
            }
        }
        k += 1;
    }

    Some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_lifetimes_do_not_consume_rest_of_file() {
        let src = r#"
            fn foo<'a>(s: &'static str) -> &'a str { s }
            fn bar() { let c = '\n'; let d = 'x'; }
        "#;
        let tokens = tokenize(src);
        let idents: Vec<&str> = tokens
            .iter()
            .filter_map(|t| match &t.kind {
                TokenKind::Ident(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert!(idents.contains(&"foo"));
        assert!(idents.contains(&"bar"));
    }

    #[test]
    fn raw_strings_preserve_surrounding_tokens() {
        let src = r####"
            fn a() { let s = r#"hello "world" 'static"#; }
            fn b() {}
        "####;
        let tokens = tokenize(src);
        let idents: Vec<&str> = tokens
            .iter()
            .filter_map(|t| match &t.kind {
                TokenKind::Ident(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert!(idents.contains(&"a"));
        assert!(idents.contains(&"b"));
    }
}
 