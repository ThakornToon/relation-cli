use std::path::Path;

use crate::model::{CallStyle, FileAnalysis, SymbolDef, SymbolKind, SymbolRef};
use crate::parser::tokenizer::{tokenize_with_options, Token, TokenKind};

/// ภาษาเป้าหมายตระกูล C และ Rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Java,
    Cpp,
    C,
}

impl Language {
    pub fn name(&self) -> &'static str {
        match self {
            Language::Rust => "Rust",
            Language::Java => "Java",
            Language::Cpp => "C++",
            Language::C => "C",
        }
    }
}

/// คำสงวนที่ไม่ใช่การเรียกฟังก์ชัน (Control Flow & Keywords)
const CONTROL_KEYWORDS: &[&str] = &[
    "if", "else", "while", "for", "switch", "case", "return", "catch", "throw",
    "sizeof", "alignof", "decltype", "typeof", "match", "loop", "synchronized",
    "new", "delete", "static_assert", "assert", "default", "try", "finally",
    "using", "typedef", "struct", "class", "enum", "union", "namespace", "import",
    "package", "pub", "fn", "let", "mut", "const", "static", "impl", "trait",
    "constexpr", "requires", "co_return", "co_await", "co_yield",
];

/// Modifier ที่อยู่หน้าชนิดตัวแปรใน C/C++/Java (ไม่นับเป็น Type name เอง)
const C_VAR_MODIFIERS: &[&str] = &[
    "public", "private", "protected", "static", "final", "const", "constexpr",
    "volatile", "mutable", "extern", "inline", "register", "transient", "thread_local",
];

/// คำสั่งที่ไม่ใช่การประกาศตัวแปรใน C/C++/Java
const C_NON_VAR_KEYWORDS: &[&str] = &[
    "return", "throw", "delete", "goto", "break", "continue", "case", "default",
    "using", "import", "package", "typedef", "friend", "assert", "if", "else",
    "while", "for", "switch", "do", "try", "catch", "finally", "namespace",
    "template", "co_return", "co_await", "co_yield", "sizeof", "alignof",
    "extends", "implements", "throws",
];

/// Parser อเนกประสงค์สำหรับตระกูลปีกกา ({ }) และ Rust
pub struct UniversalCStyleParser;

impl UniversalCStyleParser {
    pub fn parse(path: &Path, content: &str, lang: Language) -> FileAnalysis {
        let skip_preprocessor = matches!(lang, Language::C | Language::Cpp);
        let tokens = tokenize_with_options(content, skip_preprocessor);
        let mut analysis = FileAnalysis {
            file_path: path.to_path_buf(),
            language: lang.name(),
            definitions: Vec::new(),
            references: Vec::new(),
        };

        let mut depth: usize = 0;
        let mut paren_depth: usize = 0;
        // Stack ของ Class / Struct / Impl / Trait / Enum: (ชื่อ Scope, depth ก่อนเปิด {)
        let mut scope_stack: Vec<(String, usize)> = Vec::new();
        // Stack ของฟังก์ชันปัจจุบัน (รองรับ nested fn และ lambda): (ชื่อฟังก์ชัน, scope, depth ก่อนเปิด {)
        let mut fn_stack: Vec<(String, Option<String>, usize)> = Vec::new();
        // จุดเริ่มต้นของ statement ปัจจุบัน (สำหรับตรวจจับตัวแปรใน C/C++/Java)
        let mut stmt_start: usize = 0;

        let num_tokens = tokens.len();
        let mut i = 0;

        while i < num_tokens {
            let token = &tokens[i];
            let cur_scope = scope_stack.last().map(|(s, _)| s.clone());

            match &token.kind {
                // ข้าม Rust Attributes: #[...] และ #![...]
                TokenKind::Hash if lang == Language::Rust => {
                    if let Some(end_bracket) = try_skip_rust_attribute(&tokens, i) {
                        i = end_bracket + 1;
                        stmt_start = i;
                        continue;
                    }
                }

                // ข้าม Java Annotations: @Override, @GetMapping("/path") (ยกเว้น @interface)
                TokenKind::At if lang == Language::Java => {
                    if let Some(end_ann) = try_skip_java_annotation(&tokens, i) {
                        i = end_ann + 1;
                        stmt_start = i;
                        continue;
                    }
                }

                TokenKind::OpenParen => {
                    paren_depth += 1;
                }
                TokenKind::CloseParen => {
                    paren_depth = paren_depth.saturating_sub(1);
                }

                TokenKind::OpenBrace => {
                    if paren_depth == 0
                        && lang != Language::Rust
                        && i > stmt_start
                        && tokens[stmt_start..i].iter().any(|t| t.kind == TokenKind::Eq)
                    {
                        push_c_style_vars(&mut analysis, path, &tokens[stmt_start..i], &cur_scope);
                    }
                    depth += 1;
                    stmt_start = i + 1;
                }
                TokenKind::CloseBrace => {
                    depth = depth.saturating_sub(1);
                    while let Some((_, _, fn_depth)) = fn_stack.last() {
                        if depth <= *fn_depth {
                            fn_stack.pop();
                        } else {
                            break;
                        }
                    }
                    while let Some((_, s_depth)) = scope_stack.last() {
                        if depth <= *s_depth {
                            scope_stack.pop();
                        } else {
                            break;
                        }
                    }
                    stmt_start = i + 1;
                }

                TokenKind::Semicolon => {
                    if paren_depth == 0 && lang != Language::Rust && i > stmt_start {
                        push_c_style_vars(&mut analysis, path, &tokens[stmt_start..i], &cur_scope);
                    }
                    stmt_start = i + 1;
                }

                TokenKind::Colon if paren_depth == 0 && lang != Language::Rust => {
                    // รีเซ็ตเมื่อเจอ access specifier (public:) หรือ label (case X:)
                    stmt_start = i + 1;
                }

                // ตรวจจับ Class / Struct / Impl / Interface / Trait / Enum ที่มี body `{ ... }` เพื่อเก็บ Scope
                TokenKind::Ident(word)
                    if is_scope_keyword(word, lang) && fn_stack.is_empty() =>
                {
                    if let Some((name, brace_pos)) = extract_scope_name(&tokens, i, word == "impl") {
                        scope_stack.push((name, depth));
                        i = brace_pos + 1;
                        depth += 1;
                        stmt_start = i;
                        continue;
                    }
                }

                // กรณีพิเศษของ Rust: ตรวจจับ `fn <name>(` (เฉพาะที่มี body `{ ... }`)
                TokenKind::Ident(word) if lang == Language::Rust && word == "fn" => {
                    if i + 1 < num_tokens {
                        if let TokenKind::Ident(fn_name) = &tokens[i + 1].kind {
                            let fn_line = tokens[i + 1].line;
                            if let Some(brace_pos) = find_next_open_brace(&tokens, i + 1, false) {
                                let kind = if cur_scope.is_some() {
                                    SymbolKind::Method
                                } else {
                                    SymbolKind::Function
                                };

                                analysis.definitions.push(SymbolDef {
                                    name: fn_name.clone(),
                                    kind,
                                    file: path.to_path_buf(),
                                    line: fn_line,
                                    scope: cur_scope.clone(),
                                });

                                fn_stack.push((fn_name.clone(), cur_scope.clone(), depth));
                                i = brace_pos + 1;
                                depth += 1;
                                stmt_start = i;
                                continue;
                            }
                        }
                    }
                }

                // กรณี Rust: ตรวจจับตัวแปร `let ...` และ `const` / `static`
                TokenKind::Ident(word) if lang == Language::Rust && word == "let" => {
                    for (var_name, var_line) in extract_rust_let_bindings(&tokens, i) {
                        analysis.definitions.push(SymbolDef {
                            name: var_name,
                            kind: SymbolKind::Variable,
                            file: path.to_path_buf(),
                            line: var_line,
                            scope: cur_scope.clone(),
                        });
                    }
                }

                TokenKind::Ident(word)
                    if lang == Language::Rust && (word == "const" || word == "static") =>
                {
                    let mut next_idx = i + 1;
                    if word == "static" && next_idx < num_tokens {
                        if let TokenKind::Ident(m) = &tokens[next_idx].kind {
                            if m == "mut" {
                                next_idx += 1;
                            }
                        }
                    }
                    if next_idx + 1 < num_tokens {
                        if let TokenKind::Ident(var_name) = &tokens[next_idx].kind {
                            if tokens[next_idx + 1].kind == TokenKind::Colon {
                                analysis.definitions.push(SymbolDef {
                                    name: var_name.clone(),
                                    kind: SymbolKind::Variable,
                                    file: path.to_path_buf(),
                                    line: tokens[next_idx].line,
                                    scope: cur_scope.clone(),
                                });
                            }
                        }
                    }
                }

                // ตรวจจับ Identifier ที่ตามด้วย `(`
                TokenKind::Ident(name) if i + 1 < num_tokens && tokens[i + 1].kind == TokenKind::OpenParen => {
                    let name_str = name.as_str();

                    if !CONTROL_KEYWORDS.contains(&name_str) {
                        let allow_nested_c_def = !fn_stack.is_empty()
                            && i > 0
                            && matches!(
                                tokens[i - 1].kind,
                                TokenKind::Ident(_)
                                    | TokenKind::Star
                                    | TokenKind::Amp
                                    | TokenKind::Gt
                                    | TokenKind::CloseBracket
                            );
                        let check_c_def = lang != Language::Rust
                            && (fn_stack.is_empty() || allow_nested_c_def)
                            && is_valid_c_style_def_prefix(&tokens, i, lang)
                            && check_c_style_definition(&tokens, i) == Some(true);

                        if check_c_def {
                            // ตรวจพบ Function / Method Definition ใน C/C++/Java (รวมถึง anonymous class method)
                            let out_of_line_scope = if lang == Language::Cpp
                                && cur_scope.is_none()
                                && i >= 2
                                && tokens[i - 1].kind == TokenKind::ColonColon
                            {
                                if let TokenKind::Ident(cls) = &tokens[i - 2].kind {
                                    Some(cls.clone())
                                } else {
                                    None
                                }
                            } else {
                                None
                            };

                            let def_scope = out_of_line_scope.or_else(|| cur_scope.clone());
                            let kind = if def_scope.is_some() {
                                SymbolKind::Method
                            } else {
                                SymbolKind::Function
                            };

                            let is_destructor = lang == Language::Cpp
                                && i > 0
                                && tokens[i - 1].kind == TokenKind::Tilde;
                            let def_name = if is_destructor {
                                format!("~{name}")
                            } else {
                                name.clone()
                            };

                            analysis.definitions.push(SymbolDef {
                                name: def_name.clone(),
                                kind,
                                file: path.to_path_buf(),
                                line: token.line,
                                scope: def_scope.clone(),
                            });

                            if let Some(brace_pos) = find_next_open_brace(&tokens, i + 1, false) {
                                fn_stack.push((def_name, def_scope, depth));
                                i = brace_pos + 1;
                                depth += 1;
                                stmt_start = i;
                                continue;
                            }
                        } else if !fn_stack.is_empty() {
                            // อยู่ข้างในฟังก์ชัน: เป็นการเรียกฟังก์ชัน (Function Call)
                            let (caller, caller_scope) = match fn_stack.last() {
                                Some((n, s, _)) => (Some(n.clone()), s.clone()),
                                None => (None, None),
                            };
                            let (qualifier, call_style) = extract_call_qualifier(&tokens, i);
                            analysis.references.push(SymbolRef {
                                target_name: name.clone(),
                                kind: SymbolKind::Function,
                                file: path.to_path_buf(),
                                line: token.line,
                                caller_name: caller,
                                caller_scope,
                                qualifier,
                                call_style,
                            });
                        }
                    }
                }

                _ => {}
            }

            i += 1;
        }

        analysis
    }
}

fn push_c_style_vars(
    analysis: &mut FileAnalysis,
    path: &Path,
    stmt: &[Token],
    cur_scope: &Option<String>,
) {
    for (var_name, var_line) in extract_c_style_vars(stmt) {
        analysis.definitions.push(SymbolDef {
            name: var_name,
            kind: SymbolKind::Variable,
            file: path.to_path_buf(),
            line: var_line,
            scope: cur_scope.clone(),
        });
    }
}

fn is_scope_keyword(word: &str, lang: Language) -> bool {
    match word {
        "class" | "struct" | "interface" => true,
        "impl" | "trait" => lang == Language::Rust,
        "enum" => matches!(lang, Language::Java | Language::Cpp),
        _ => false,
    }
}

/// ข้ามคู่เครื่องหมายเปิด-ปิดที่ซ้อนกัน เช่น `[...]` หรือ `(...)` คืน index ของตัวปิด
fn skip_balanced(tokens: &[Token], start_idx: usize, open: &TokenKind, close: &TokenKind) -> Option<usize> {
    let mut balance = 0usize;
    for (offset, tok) in tokens[start_idx..].iter().enumerate() {
        if &tok.kind == open {
            balance += 1;
        } else if &tok.kind == close {
            balance -= 1;
            if balance == 0 {
                return Some(start_idx + offset);
            }
        }
    }
    None
}

/// ข้าม Rust Attribute `#[...]` หรือ `#![...]` คืนค่า index ของ `]` ปิด
fn try_skip_rust_attribute(tokens: &[Token], hash_idx: usize) -> Option<usize> {
    let bracket_start = if tokens.get(hash_idx + 1).map(|t| &t.kind) == Some(&TokenKind::OpenBracket)
    {
        hash_idx + 1
    } else if tokens.get(hash_idx + 1).map(|t| &t.kind) == Some(&TokenKind::Bang)
        && tokens.get(hash_idx + 2).map(|t| &t.kind) == Some(&TokenKind::OpenBracket)
    {
        hash_idx + 2
    } else {
        return None;
    };

    skip_balanced(tokens, bracket_start, &TokenKind::OpenBracket, &TokenKind::CloseBracket)
}

/// ข้าม Java Annotation เช่น `@Override` หรือ `@GetMapping("/users")`
fn try_skip_java_annotation(tokens: &[Token], at_idx: usize) -> Option<usize> {
    let Some(TokenKind::Ident(first)) = tokens.get(at_idx + 1).map(|t| &t.kind) else {
        return None;
    };
    if first == "interface" {
        return None;
    }

    let mut k = at_idx + 1;
    while k + 2 < tokens.len()
        && tokens[k + 1].kind == TokenKind::Dot
        && matches!(tokens[k + 2].kind, TokenKind::Ident(_))
    {
        k += 2;
    }

    if tokens.get(k + 1).map(|t| &t.kind) == Some(&TokenKind::OpenParen) {
        return skip_balanced(tokens, k + 1, &TokenKind::OpenParen, &TokenKind::CloseParen);
    }

    Some(k)
}

/// ดึง qualifier (เช่น `Cli`, `self`, `ProjectGraph`, `std::fs`) และ CallStyle ของการเรียกฟังก์ชัน
fn extract_call_qualifier(tokens: &[Token], name_idx: usize) -> (Option<String>, CallStyle) {
    if name_idx >= 2 && tokens[name_idx - 1].kind == TokenKind::ColonColon {
        let mut segments = Vec::new();
        let mut k = name_idx - 2;
        loop {
            if let TokenKind::Ident(seg) = &tokens[k].kind {
                segments.push(seg.clone());
                if k >= 2 && tokens[k - 1].kind == TokenKind::ColonColon {
                    k -= 2;
                    continue;
                }
            }
            break;
        }
        segments.reverse();
        let qual = if segments.is_empty() {
            None
        } else {
            Some(segments.join("::"))
        };
        return (qual, CallStyle::ScopedPath);
    }

    if name_idx >= 2
        && matches!(
            tokens[name_idx - 1].kind,
            TokenKind::Dot | TokenKind::Arrow
        )
    {
        let qual = match &tokens[name_idx - 2].kind {
            TokenKind::Ident(recv) => Some(recv.clone()),
            _ => None,
        };
        return (qual, CallStyle::Method);
    }

    (None, CallStyle::Direct)
}

/// ตรวจว่า Token ก่อน `name(` ใน C/C++/Java สามารถเป็น Function/Method Definition ได้หรือไม่
fn is_valid_c_style_def_prefix(tokens: &[Token], name_idx: usize, lang: Language) -> bool {
    if name_idx == 0 {
        return lang == Language::C;
    }
    match &tokens[name_idx - 1].kind {
        TokenKind::Dot
        | TokenKind::Arrow
        | TokenKind::Eq
        | TokenKind::Comma
        | TokenKind::OpenParen
        | TokenKind::Bang
        | TokenKind::At => false,
        TokenKind::Colon => false,
        TokenKind::Ident(prev) => !matches!(
            prev.as_str(),
            "new"
                | "return"
                | "throw"
                | "if"
                | "else"
                | "while"
                | "for"
                | "switch"
                | "case"
                | "delete"
                | "sizeof"
                | "alignof"
                | "decltype"
                | "typeof"
                | "assert"
                | "co_return"
                | "co_await"
                | "co_yield"
        ),
        _ => true,
    }
}

/// ตรวจสอบว่า `name(` ในภาษา C/C++/Java เป็นการนิยามฟังก์ชันหรือไม่
/// โดยดูว่าหลัง `)` ปิดพารามิเตอร์แล้ว ตามด้วย `{` (เป็น Def) หรือตามด้วย `;` (เป็น Prototype/Call)
fn check_c_style_definition(tokens: &[Token], name_idx: usize) -> Option<bool> {
    let mut paren_balance = 0;
    let mut j = name_idx + 1; // เริ่มที่ (

    while j < tokens.len() {
        match tokens[j].kind {
            TokenKind::OpenParen => paren_balance += 1,
            TokenKind::CloseParen => {
                paren_balance -= 1;
                if paren_balance == 0 {
                    // ปิดวงเล็บพารามิเตอร์แล้ว ดูตัวถัดไป
                    let mut k = j + 1;
                    let mut in_ctor_init = false;
                    let mut sub_paren = 0usize;
                    while k < tokens.len() {
                        match tokens[k].kind {
                            TokenKind::OpenBrace if sub_paren == 0 => return Some(true),
                            TokenKind::Semicolon => return Some(false),
                            TokenKind::Eq if sub_paren == 0 => return Some(false),
                            TokenKind::OpenParen => sub_paren += 1,
                            TokenKind::CloseParen => {
                                if sub_paren == 0 {
                                    return Some(false);
                                }
                                sub_paren -= 1;
                            }
                            TokenKind::Colon if sub_paren == 0 => {
                                in_ctor_init = true;
                            }
                            TokenKind::Dot | TokenKind::Other if sub_paren == 0 && !in_ctor_init => {
                                return Some(false);
                            }
                            _ => {}
                        }
                        k += 1;
                    }
                    return Some(false);
                }
            }
            TokenKind::Semicolon => return Some(false),
            _ => {}
        }
        j += 1;
    }

    None
}

/// ดึงชื่อ Scope จาก `class` / `struct` / `impl` / `interface` / `trait` / `enum` เฉพาะกรณีที่มี `{` ก่อน `;` หรือ `=`
fn extract_scope_name(tokens: &[Token], kw_idx: usize, is_impl: bool) -> Option<(String, usize)> {
    let brace_pos = find_next_open_brace(tokens, kw_idx + 1, true)?;
    let mut angle_depth: usize = 0;
    let mut after_for = false;
    let mut candidate: Option<String> = None;

    for token in &tokens[kw_idx + 1..brace_pos] {
        match &token.kind {
            TokenKind::Lt => angle_depth += 1,
            TokenKind::Gt => angle_depth = angle_depth.saturating_sub(1),
            TokenKind::Ident(word) if angle_depth == 0 => {
                if is_impl && word == "for" {
                    after_for = true;
                    candidate = None;
                    continue;
                }
                if word == "where" {
                    break;
                }
                if is_impl && after_for {
                    // รับตัวสุดท้ายก่อน < / where / { (รองรับ `impl Trait for mod::Type`)
                    candidate = Some(word.clone());
                } else if candidate.is_none() {
                    candidate = Some(word.clone());
                    if !is_impl {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    candidate.map(|name| (name, brace_pos))
}

/// หาตำแหน่ง `{` ถัดไป (ถ้าเจอ `;` ก่อนคืน None; ถ้า `stop_on_eq` เป็น true จะหยุดเมื่อเจอ `=` ที่มุม depth 0)
fn find_next_open_brace(tokens: &[Token], start_idx: usize, stop_on_eq: bool) -> Option<usize> {
    let mut j = start_idx;
    let mut angle_depth = 0usize;
    while j < tokens.len() {
        match tokens[j].kind {
            TokenKind::Lt => angle_depth += 1,
            TokenKind::Gt => angle_depth = angle_depth.saturating_sub(1),
            TokenKind::OpenBrace => return Some(j),
            TokenKind::Semicolon => return None,
            TokenKind::Eq if stop_on_eq && angle_depth == 0 => return None,
            _ => {}
        }
        j += 1;
    }
    None
}

/// ดึงชื่อตัวแปรจาก Rust `let` pattern (รองรับ `let x`, `let (a, mut b)`, `if let Some(x)`, `let Foo { a, b: c }`)
fn extract_rust_let_bindings(tokens: &[Token], let_idx: usize) -> Vec<(String, usize)> {
    let mut vars = Vec::new();
    let mut k = let_idx + 1;
    let mut pat_paren = 0usize;
    let mut pat_brace = 0usize;
    let mut pat_bracket = 0usize;

    while k < tokens.len() && k - let_idx <= 64 {
        match &tokens[k].kind {
            TokenKind::Eq | TokenKind::Semicolon | TokenKind::Colon
                if pat_paren == 0 && pat_brace == 0 && pat_bracket == 0 =>
            {
                break;
            }
            TokenKind::OpenParen => pat_paren += 1,
            TokenKind::CloseParen => {
                if pat_paren == 0 {
                    break;
                }
                pat_paren -= 1;
            }
            TokenKind::OpenBrace => pat_brace += 1,
            TokenKind::CloseBrace => {
                if pat_brace == 0 {
                    break;
                }
                pat_brace -= 1;
            }
            TokenKind::OpenBracket => pat_bracket += 1,
            TokenKind::CloseBracket => {
                if pat_bracket == 0 {
                    break;
                }
                pat_bracket -= 1;
            }
            TokenKind::Ident(name) => {
                let is_keyword_or_builtin = matches!(
                    name.as_str(),
                    "mut" | "ref" | "box" | "_" | "Some" | "None" | "Ok" | "Err"
                );
                let next_kind = tokens.get(k + 1).map(|t| &t.kind);
                let is_variant_or_struct_path = matches!(
                    next_kind,
                    Some(TokenKind::OpenParen)
                        | Some(TokenKind::OpenBrace)
                        | Some(TokenKind::ColonColon)
                );
                let is_struct_field_label =
                    pat_brace > 0 && matches!(next_kind, Some(TokenKind::Colon));
                let is_unit_variant_like = name.chars().next().is_some_and(|c| c.is_uppercase());

                if !is_keyword_or_builtin
                    && !is_variant_or_struct_path
                    && !is_struct_field_label
                    && !is_unit_variant_like
                {
                    vars.push((name.clone(), tokens[k].line));
                }
            }
            _ => {}
        }
        k += 1;
    }

    vars
}

/// ดึงชื่อตัวแปรจากการประกาศใน C / C++ / Java (เฉพาะ statement ก่อน `;` ที่ paren_depth == 0)
fn extract_c_style_vars(stmt: &[Token]) -> Vec<(String, usize)> {
    let mut start = 0;
    while start < stmt.len() {
        match &stmt[start].kind {
            TokenKind::Ident(w) if C_VAR_MODIFIERS.contains(&w.as_str()) => start += 1,
            _ => break,
        }
    }
    if start >= stmt.len() {
        return Vec::new();
    }

    if let TokenKind::Ident(first) = &stmt[start].kind {
        if C_NON_VAR_KEYWORDS.contains(&first.as_str()) {
            return Vec::new();
        }
    }

    let mut vars = Vec::new();
    let mut angle_depth: usize = 0;
    let mut bracket_depth: usize = 0;
    let mut paren_depth: usize = 0;
    let mut saw_eq = false;
    let mut is_first_segment = true;
    let mut is_valid_declaration = false;

    // เก็บ segment-level idents (นับ `a::b` เป็น 1 type path, นอกนั้นแต่ละ Ident นับเป็น 1)
    let mut seg_path_count: usize = 0;
    let mut last_ident: Option<(String, usize)> = None;
    let mut prev_was_colon_colon = false;

    let commit_segment = |is_first: &mut bool,
                          is_valid: &mut bool,
                          seg_count: usize,
                          last_id: &mut Option<(String, usize)>,
                          out: &mut Vec<(String, usize)>|
     -> bool {
        if *is_first {
            if seg_count < 2 {
                return false;
            }
            *is_valid = true;
            *is_first = false;
        }
        if *is_valid {
            if let Some(item) = last_id.take() {
                out.push(item);
            }
        }
        true
    };

    for tok in &stmt[start..] {
        match &tok.kind {
            TokenKind::Comma if angle_depth == 0 && bracket_depth == 0 && paren_depth == 0 => {
                if !commit_segment(
                    &mut is_first_segment,
                    &mut is_valid_declaration,
                    seg_path_count,
                    &mut last_ident,
                    &mut vars,
                ) {
                    return Vec::new();
                }
                saw_eq = false;
                seg_path_count = 0;
                prev_was_colon_colon = false;
            }
            TokenKind::Eq if angle_depth == 0 && bracket_depth == 0 && paren_depth == 0 => {
                if !saw_eq {
                    if !commit_segment(
                        &mut is_first_segment,
                        &mut is_valid_declaration,
                        seg_path_count,
                        &mut last_ident,
                        &mut vars,
                    ) {
                        return Vec::new();
                    }
                    saw_eq = true;
                }
            }
            TokenKind::OpenBracket if angle_depth == 0 && paren_depth == 0 && !saw_eq => {
                bracket_depth += 1;
            }
            TokenKind::CloseBracket if angle_depth == 0 && paren_depth == 0 && !saw_eq => {
                bracket_depth = bracket_depth.saturating_sub(1);
            }
            TokenKind::OpenParen => {
                if !saw_eq {
                    return Vec::new();
                }
                paren_depth += 1;
            }
            TokenKind::CloseParen => {
                if !saw_eq {
                    return Vec::new();
                }
                paren_depth = paren_depth.saturating_sub(1);
            }
            TokenKind::Lt if !saw_eq && bracket_depth == 0 => {
                angle_depth += 1;
                prev_was_colon_colon = false;
            }
            TokenKind::Gt if !saw_eq && bracket_depth == 0 => {
                if angle_depth == 0 {
                    return Vec::new();
                }
                angle_depth -= 1;
                prev_was_colon_colon = false;
            }
            TokenKind::ColonColon if !saw_eq && angle_depth == 0 && bracket_depth == 0 => {
                prev_was_colon_colon = true;
            }
            TokenKind::Ident(id)
                if !saw_eq && angle_depth == 0 && bracket_depth == 0 && paren_depth == 0 =>
            {
                if !C_VAR_MODIFIERS.contains(&id.as_str()) {
                    if !prev_was_colon_colon {
                        seg_path_count += 1;
                    }
                    last_ident = Some((id.clone(), tok.line));
                }
                prev_was_colon_colon = false;
            }
            TokenKind::Star | TokenKind::Amp if !saw_eq => {
                prev_was_colon_colon = false;
            }
            _ if !saw_eq && angle_depth == 0 && bracket_depth == 0 && paren_depth == 0 => {
                return Vec::new();
            }
            _ => {}
        }
    }

    if !saw_eq {
        if angle_depth != 0 || bracket_depth != 0 || paren_depth != 0 {
            return Vec::new();
        }
        if is_first_segment && seg_path_count < 2 {
            return Vec::new();
        }
        if let Some((name, line)) = last_ident {
            vars.push((name, line));
        }
    }

    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_unit_struct_and_lifetimes_do_not_break_parsing() {
        let src = r#"
            pub enum Lang { Rust }
            impl Lang {
                pub fn name(&self) -> &'static str { "Rust" }
            }
            pub struct Marker;
            pub fn top_level() {}
            impl Marker {
                pub fn run() { top_level(); }
            }
        "#;
        let analysis = UniversalCStyleParser::parse(Path::new("test.rs"), src, Language::Rust);
        let names: Vec<(Option<&str>, &str)> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind != SymbolKind::Variable)
            .map(|d| (d.scope.as_deref(), d.name.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                (Some("Lang"), "name"),
                (None, "top_level"),
                (Some("Marker"), "run"),
            ]
        );
    }

    #[test]
    fn rust_generic_impl_and_trait_impl_extract_target_scope() {
        let src = r#"
            impl<T> Boxed<T> {
                fn get(&self) {}
            }
            impl Display for MyType {
                fn fmt(&self) {}
            }
        "#;
        let analysis = UniversalCStyleParser::parse(Path::new("test.rs"), src, Language::Rust);
        let names: Vec<(Option<&str>, &str)> = analysis
            .definitions
            .iter()
            .map(|d| (d.scope.as_deref(), d.name.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![(Some("Boxed"), "get"), (Some("MyType"), "fmt")]
        );
    }

    #[test]
    fn rust_variables_and_attributes_and_nested_fn_are_accurate() {
        let src = r#"
            #[derive(Debug)]
            struct Config {
                #[arg(short, long)]
                port: u16,
            }

            const MAX_CONN: usize = 10;
            static mut READY: bool = false;

            extern "C" {
                fn external_c_func();
            }

            fn outer(opt: Option<i32>) {
                let (a, mut b) = (1, 2);
                if let Some(val) = opt {
                    fn inner() { helper(); }
                    after_inner(val, a, b);
                }
            }
        "#;
        let analysis = UniversalCStyleParser::parse(Path::new("test.rs"), src, Language::Rust);
        let funcs: Vec<&str> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind != SymbolKind::Variable)
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(funcs, vec!["outer", "inner"]);

        let vars: Vec<&str> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind == SymbolKind::Variable)
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(vars, vec!["MAX_CONN", "READY", "a", "b", "val"]);

        let calls: Vec<(&str, Option<&str>)> = analysis
            .references
            .iter()
            .map(|r| (r.target_name.as_str(), r.caller_name.as_deref()))
            .collect();
        assert_eq!(
            calls,
            vec![
                ("Some", Some("outer")),
                ("helper", Some("inner")),
                ("after_inner", Some("outer")),
            ]
        );
    }

    #[test]
    fn java_annotations_fields_methods_and_anon_classes_work() {
        let src = r#"
            package com.example;
            import java.util.List;

            public class UserService {
                private final Repo repo;
                private int count = 0;

                public UserService(Repo repo) {
                    this.repo = repo;
                }

                @GetMapping("/users")
                public List<User> getUsers() {
                    Runnable r = new Runnable() {
                        @Override
                        public void run() { work(); }
                    };
                    return repo.findAll();
                }
            }
        "#;
        let analysis = UniversalCStyleParser::parse(Path::new("UserService.java"), src, Language::Java);
        let funcs: Vec<(Option<&str>, &str)> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind != SymbolKind::Variable)
            .map(|d| (d.scope.as_deref(), d.name.as_str()))
            .collect();
        assert_eq!(
            funcs,
            vec![
                (Some("UserService"), "UserService"),
                (Some("UserService"), "getUsers"),
                (Some("UserService"), "run"),
            ]
        );

        let vars: Vec<&str> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind == SymbolKind::Variable)
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(vars, vec!["repo", "count", "r"]);
    }

    #[test]
    fn c_cpp_macros_vars_and_out_of_line_methods_work() {
        let src = r#"
            #include <stdio.h>
            #define MAX(a, b) \
                ((a) > (b) ? (a) : (b))

            int global_counter = 0;
            void forward_decl(int x);

            class Engine {
            public:
                int rpm;
                Engine(int r) : rpm(r) {}
                ~Engine() {}
                void start();
            };

            void Engine::start() {
                std::vector<int> items = load_items();
                int x, y = 1;
                x = 10;
                if constexpr (sizeof(int) == 4) {
                    ignite();
                }
            }
        "#;
        let analysis = UniversalCStyleParser::parse(Path::new("engine.cpp"), src, Language::Cpp);
        let funcs: Vec<(Option<&str>, &str)> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind != SymbolKind::Variable)
            .map(|d| (d.scope.as_deref(), d.name.as_str()))
            .collect();
        assert_eq!(
            funcs,
            vec![
                (Some("Engine"), "Engine"),
                (Some("Engine"), "~Engine"),
                (Some("Engine"), "start"),
            ]
        );

        let vars: Vec<&str> = analysis
            .definitions
            .iter()
            .filter(|d| d.kind == SymbolKind::Variable)
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(vars, vec!["global_counter", "rpm", "items", "x", "y"]);

        let calls: Vec<(&str, Option<&str>, Option<&str>)> = analysis
            .references
            .iter()
            .map(|r| (r.target_name.as_str(), r.caller_name.as_deref(), r.caller_scope.as_deref()))
            .collect();
        assert_eq!(
            calls,
            vec![
                ("load_items", Some("start"), Some("Engine")),
                ("ignite", Some("start"), Some("Engine")),
            ]
        );
    }
}
