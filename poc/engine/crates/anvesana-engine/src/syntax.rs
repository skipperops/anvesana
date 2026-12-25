//! POSIX/Bash subset lexer and parser for the in-browser shell.

use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Lit(String, bool),          // text, quoted
    Var(String, bool),          // $name / ${...} raw inside braces, quoted
    CmdSub(String, bool),       // $(...) or `...`
    Arith(String, bool),        // $((...))
}

#[derive(Clone, Debug, Default)]
pub struct Word {
    pub parts: Vec<Part>,
    pub array_target: Option<(String, bool)>, // name, append
    pub array_body: Option<String>,
    pub raw: String,
    /// True when this word is immediately followed by an operator (no
    /// whitespace), e.g. the `2` in `2>file`.
    pub adjacent_op: bool,
}

impl Word {
    pub fn plain(&self) -> Option<&str> {
        if self.array_target.is_some() { return None; }
        if self.parts.len() == 1 {
            if let Part::Lit(s, false) = &self.parts[0] {
                return Some(s.as_str());
            }
        }
        None
    }
    pub fn lit(s: impl Into<String>, quoted: bool) -> Word {
        Word { parts: vec![Part::Lit(s.into(), quoted)], ..Default::default() }
    }
}

#[derive(Clone, Debug)]
pub enum Tok {
    Word(Word),
    Op(String),
    Arith(String),
    HereDoc { body: String, expand: bool },
}

#[derive(Clone, Debug)]
pub enum RedirKind {
    In,
    Out,
    Append,
    DupOut, // fd>&target_fd
    DupIn,
    HereDoc,
    HereString,
}

#[derive(Clone, Debug)]
pub struct Redir {
    pub fd: i32,
    pub kind: RedirKind,
    pub target: Option<Word>,
    pub heredoc: Option<(String, bool)>, // body, expand
    pub dup_fd: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct SimpleCmd {
    pub words: Vec<Word>,
    pub redirs: Vec<Redir>,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Simple(SimpleCmd),
    Pipeline { negate: bool, stages: Vec<Stmt> },
    AndOr { first: Box<Stmt>, rest: Vec<(String, Stmt)> },
    List(Vec<Stmt>),
    If { branches: Vec<(Vec<Stmt>, Vec<Stmt>)>, else_body: Option<Vec<Stmt>> },
    For { var: String, words: Option<Vec<Word>>, arith: Option<String>, body: Vec<Stmt> },
    While { until: bool, cond: Vec<Stmt>, body: Vec<Stmt> },
    Case { word: Word, arms: Vec<(Vec<Word>, Vec<Stmt>)> },
    Group { body: Vec<Stmt>, subshell: bool, redirs: Vec<Redir> },
    FunctionDef { name: String, body: Vec<Stmt> },
    DoubleBracket { tokens: Vec<Tok> },
    ArithCmd(String),
}

#[derive(Clone, Debug)]
pub enum Flow {
    Normal,
    Break,
    Continue,
    Return(i32),
    Exit(i32),
}

pub fn is_name(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    cs.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn is_op_start(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')' | '\n')
}

struct Lexer<'a> {
    src: &'a str,
    chars: Vec<char>,
    pos: usize,
    toks: Vec<Tok>,
    pending_heredocs: Vec<(usize, String, bool, bool)>, // token index, delimiter, strip_tabs, expand
    queued: Option<Tok>,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, chars: src.chars().collect(), pos: 0, toks: Vec::new(), pending_heredocs: Vec::new(), queued: None }
    }
    fn peek(&self, n: usize) -> Option<char> { self.chars.get(self.pos + n).copied() }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.pos += 1;
        Some(c)
    }
    fn starts_with(&self, s: &str) -> bool {
        let cs: Vec<char> = s.chars().collect();
        if self.pos + cs.len() > self.chars.len() { return false; }
        cs.iter().enumerate().all(|(i, c)| self.chars[self.pos + i] == *c)
    }
    fn rest(&self) -> String { self.chars[self.pos..].iter().collect() }

    fn consume_heredoc_bodies(&mut self) {
        if self.pending_heredocs.is_empty() { return; }
        let pending = std::mem::take(&mut self.pending_heredocs);
        for (tok_idx, delim, strip_tabs, _expand) in pending {
            let mut body = String::new();
            loop {
                if self.pos >= self.chars.len() { break; }
                let mut line = String::new();
                while let Some(c) = self.bump() {
                    if c == '\n' { break; }
                    line.push(c);
                }
                let had_newline = self.chars.get(self.pos.saturating_sub(1)) == Some(&'\n');
                let cmp = if strip_tabs { line.trim_start_matches('\t').to_string() } else { line.clone() };
                if cmp == delim {
                    break;
                }
                body.push_str(&line);
                if had_newline { body.push('\n'); }
            }
            if let Some(Tok::HereDoc { body: b, .. }) = self.toks.get_mut(tok_idx) {
                *b = body;
            }
        }
    }

    fn read_word(&mut self) -> Word {
        let start = self.pos;
        let mut parts: Vec<Part> = Vec::new();
        let mut raw = String::new();
        let mut cur = String::new();
        let mut cur_quoted = false;
        let mut has_content = false;
        macro_rules! flush {
            () => {
                if !cur.is_empty() || cur_quoted {
                    parts.push(Part::Lit(std::mem::take(&mut cur), cur_quoted));
                }
                cur_quoted = false;
            };
        }
        while let Some(c) = self.peek(0) {
            if c.is_whitespace() && c != '\n' { break; }
            if c == '\n' { break; }
            if is_op_start(c) {
                // `=(` array literal handled below; `(` inside extglob handled.
                break;
            }
            match c {
                '\\' => {
                    self.bump();
                    raw.push('\\');
                    if let Some(n) = self.bump() {
                        if n != '\n' {
                            flush!();
                            cur_quoted = true;
                            cur.push(n);
                            has_content = true;
                        }
                    }
                }
                '\'' => {
                    self.bump();
                    raw.push('\'');
                    flush!();
                    cur_quoted = true;
                    has_content = true;
                    while let Some(ch) = self.bump() {
                        raw.push(ch);
                        if ch == '\'' { break; }
                        cur.push(ch);
                    }
                }
                '"' => {
                    self.bump();
                    raw.push('"');
                    flush!();
                    cur_quoted = true;
                    has_content = true;
                    self.read_double_quoted(&mut parts, &mut raw);
                }
                '$' => {
                    has_content = true;
                    flush!();
                    raw.push('$');
                    self.read_dollar(&mut parts, &mut raw, false);
                }
                '`' => {
                    has_content = true;
                    raw.push('`');
                    self.bump();
                    let mut script = String::new();
                    while let Some(ch) = self.bump() {
                        raw.push(ch);
                        if ch == '`' { break; }
                        if ch == '\\' {
                            if let Some(n) = self.peek(0) {
                                if matches!(n, '`' | '\\' | '$') {
                                    self.bump();
                                    raw.push(n);
                                    script.push(n);
                                    continue;
                                }
                            }
                        }
                        script.push(ch);
                    }
                    flush!();
                    parts.push(Part::CmdSub(script, false));
                }
                '@' | '!' | '?' | '+' | '*' if self.peek(1) == Some('(') => {
                    // extglob pattern, keep as literal text
                    cur_quoted = false;
                    while let Some(ch) = self.peek(0) {
                        if ch.is_whitespace() || ch == '\n' || matches!(ch, ';' | '&' | '|' | '<' | '>') { break; }
                        if ch == '(' {
                            let mut depth = 0usize;
                            loop {
                                let Some(x) = self.bump() else { break; };
                                cur.push(x);
                                raw.push(x);
                                if x == '(' { depth += 1; }
                                if x == ')' { depth -= 1; if depth == 0 { break; } }
                            }
                            continue;
                        }
                        if ch == ')' { break; }
                        self.bump();
                        cur.push(ch);
                        raw.push(ch);
                    }
                    has_content = true;
                }
                '=' => {
                    // Array literal `name=(...)` or `name+=(...)`.
                    let name_so_far: String = raw.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    let valid_prefix = !name_so_far.is_empty()
                        && is_name(&name_so_far)
                        && (raw == name_so_far || raw == format!("{name_so_far}+"));
                    if valid_prefix && self.peek(1) == Some('(') {
                        let append = raw.ends_with('+');
                        self.bump(); // =
                        self.bump(); // (
                        raw.push('=');
                        raw.push('(');
                        let mut depth = 1usize;
                        let mut body = String::new();
                        while let Some(ch) = self.bump() {
                            raw.push(ch);
                            if ch == '(' { depth += 1; }
                            if ch == ')' {
                                depth -= 1;
                                if depth == 0 { break; }
                            }
                            body.push(ch);
                        }
                        let mut w = Word { parts: Vec::new(), array_target: Some((name_so_far, append)), array_body: Some(body), raw, ..Default::default() };
                        return w;
                    }
                    self.bump();
                    cur.push('=');
                    raw.push('=');
                    has_content = true;
                }
                _ => {
                    self.bump();
                    cur.push(c);
                    raw.push(c);
                    has_content = true;
                }
            }
        }
        flush!();
        if !has_content && raw.is_empty() {
            let _ = start;
        }
        let adjacent_op = self.peek(0).map(is_op_start).unwrap_or(false);
        Word { parts, array_target: None, array_body: None, raw, adjacent_op }
    }

    fn read_double_quoted(&mut self, parts: &mut Vec<Part>, raw: &mut String) {
        let mut lit = String::new();
        let mut has = false;
        let mut flush_lit = |lit: &mut String, has: &mut bool, parts: &mut Vec<Part>| {
            if *has {
                parts.push(Part::Lit(std::mem::take(lit), true));
                *has = false;
            }
        };
        while let Some(c) = self.peek(0) {
            match c {
                '"' => { self.bump(); raw.push('"'); break; }
                '\\' => {
                    self.bump(); raw.push('\\');
                    if let Some(n) = self.bump() {
                        raw.push(n);
                        match n {
                            '$' | '`' | '"' | '\\' => { lit.push(n); has = true; }
                            '\n' => {}
                            _ => { lit.push('\\'); lit.push(n); has = true; }
                        }
                    }
                }
                '$' => {
                    flush_lit(&mut lit, &mut has, parts);
                    raw.push('$');
                    self.read_dollar(parts, raw, true);
                }
                '`' => {
                    flush_lit(&mut lit, &mut has, parts);
                    raw.push('`');
                    self.bump();
                    let mut script = String::new();
                    while let Some(ch) = self.bump() {
                        raw.push(ch);
                        if ch == '`' { break; }
                        if ch == '\\' {
                            if let Some(n) = self.peek(0) {
                                if matches!(n, '`' | '\\' | '$') {
                                    self.bump(); raw.push(n); script.push(n); continue;
                                }
                            }
                        }
                        script.push(ch);
                    }
                    parts.push(Part::CmdSub(script, true));
                }
                _ => {
                    self.bump();
                    raw.push(c);
                    lit.push(c);
                    has = true;
                }
            }
        }
        flush_lit(&mut lit, &mut has, parts);
        // Even an empty pair of quotes produces an empty word.
        if !parts.iter().any(|p| matches!(p, Part::Lit(_, true))) {
            parts.push(Part::Lit(String::new(), true));
        }
    }

    fn read_dollar(&mut self, parts: &mut Vec<Part>, raw: &mut String, quoted: bool) {
        self.bump(); // $
        match self.peek(0) {
            Some('(') => {
                if self.peek(1) == Some('(') {
                    self.bump(); self.bump();
                    raw.push('('); raw.push('(');
                    let mut depth = 1usize;
                    let mut inner = String::new();
                    while let Some(ch) = self.bump() {
                        raw.push(ch);
                        if ch == '(' { depth += 1; inner.push(ch); }
                        else if ch == ')' {
                            if depth == 1 && self.peek(0) == Some(')') {
                                self.bump(); raw.push(')');
                                break;
                            }
                            depth -= 1; inner.push(ch);
                        } else { inner.push(ch); }
                    }
                    parts.push(Part::Arith(inner, quoted));
                } else {
                    self.bump();
                    raw.push('(');
                    let mut depth = 1usize;
                    let mut inner = String::new();
                    while let Some(ch) = self.bump() {
                        raw.push(ch);
                        if ch == '(' { depth += 1; inner.push(ch); }
                        else if ch == ')' {
                            depth -= 1;
                            if depth == 0 { break; }
                            inner.push(ch);
                        } else if ch == '\'' || ch == '"' {
                            inner.push(ch);
                            let q = ch;
                            while let Some(x) = self.bump() {
                                raw.push(x);
                                inner.push(x);
                                if x == q { break; }
                            }
                        } else { inner.push(ch); }
                    }
                    parts.push(Part::CmdSub(inner, quoted));
                }
            }
            Some('{') => {
                self.bump();
                raw.push('{');
                let mut depth = 1usize;
                let mut inner = String::new();
                while let Some(ch) = self.bump() {
                    raw.push(ch);
                    if ch == '{' { depth += 1; inner.push(ch); }
                    else if ch == '}' {
                        depth -= 1;
                        if depth == 0 { break; }
                        inner.push(ch);
                    } else if ch == '\\' {
                        inner.push(ch);
                        if let Some(n) = self.bump() { raw.push(n); inner.push(n); }
                    } else if ch == '\'' {
                        inner.push(ch);
                        while let Some(x) = self.bump() {
                            raw.push(x); inner.push(x);
                            if x == '\'' { break; }
                        }
                    } else { inner.push(ch); }
                }
                parts.push(Part::Var(inner, quoted));
            }
            Some('\'') if !quoted => {
                // ANSI-C quoting $'...'
                self.bump();
                raw.push('\'');
                let mut s = String::new();
                while let Some(ch) = self.bump() {
                    raw.push(ch);
                    if ch == '\'' { break; }
                    if ch == '\\' {
                        if let Some(n) = self.bump() {
                            raw.push(n);
                            match n {
                                'n' => s.push('\n'),
                                't' => s.push('\t'),
                                'r' => s.push('\r'),
                                'a' => s.push('\x07'),
                                'b' => s.push('\x08'),
                                'f' => s.push('\x0c'),
                                'v' => s.push('\x0b'),
                                '\\' => s.push('\\'),
                                '\'' => s.push('\''),
                                '"' => s.push('"'),
                                '0' => s.push('\0'),
                                'x' => {
                                    let mut h = String::new();
                                    for _ in 0..2 {
                                        if let Some(x) = self.peek(0) { if x.is_ascii_hexdigit() { h.push(x); self.bump(); raw.push(x); } }
                                    }
                                    if let Ok(v) = u8::from_str_radix(&h, 16) { s.push(v as char); }
                                }
                                _ => { s.push('\\'); s.push(n); }
                            }
                        }
                    } else { s.push(ch); }
                }
                parts.push(Part::Lit(s, true));
            }
            Some('"') if !quoted => {
                self.bump();
                raw.push('"');
                parts.push(Part::Lit(String::new(), true));
                self.read_double_quoted(parts, raw);
            }
            Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => {
                let mut name = String::new();
                while let Some(x) = self.peek(0) {
                    if x.is_ascii_alphanumeric() || x == '_' { name.push(x); self.bump(); raw.push(x); } else { break; }
                }
                parts.push(Part::Var(name, quoted));
            }
            Some(ch) if ch.is_ascii_digit() || matches!(ch, '?' | '#' | '@' | '*' | '$' | '!' | '-') => {
                self.bump(); raw.push(ch);
                parts.push(Part::Var(ch.to_string(), quoted));
            }
            _ => {
                // Literal dollar sign.
                parts.push(Part::Lit("$".to_string(), quoted));
            }
        }
    }

    fn next_token(&mut self) -> Option<Tok> {
        if let Some(tok) = self.queued.take() {
            return Some(tok);
        }
        loop {
            let Some(c) = self.peek(0) else { return None; };
            if c == ' ' || c == '\t' || c == '\r' {
                self.bump();
                continue;
            }
            if c == '#' {
                while let Some(x) = self.peek(0) { if x == '\n' { break; } self.bump(); }
                continue;
            }
            if c == '\n' {
                self.bump();
                self.consume_heredoc_bodies();
                return Some(Tok::Op("NL".into()));
            }
            if c == '\\' && self.peek(1) == Some('\n') {
                self.bump(); self.bump();
                continue;
            }
            // `((` arithmetic command
            if self.starts_with("((") {
                // Check this is at a token boundary: previous token not a word.
                let at_boundary = match self.toks.last() {
                    None => true,
                    Some(Tok::Op(o)) => o != ")" && o != "]]",
                    Some(Tok::Word(w)) => matches!(
                        w.plain(),
                        Some("for") | Some("then") | Some("do") | Some("else") | Some("elif")
                            | Some("if") | Some("while") | Some("until") | Some("!") | Some("in")
                    ),
                    Some(_) => false,
                };
                if at_boundary {
                    self.bump(); self.bump();
                    let mut depth = 1usize;
                    let mut inner = String::new();
                    while let Some(ch) = self.bump() {
                        if ch == '(' { depth += 1; inner.push(ch); }
                        else if ch == ')' {
                            if depth == 1 && self.peek(0) == Some(')') {
                                self.bump();
                                break;
                            }
                            depth -= 1;
                            inner.push(ch);
                        } else { inner.push(ch); }
                    }
                    return Some(Tok::Arith(inner));
                }
            }
            // heredoc / here-string
            if self.starts_with("<<<") {
                self.bump(); self.bump(); self.bump();
                return Some(Tok::Op("<<<".into()));
            }
            if self.starts_with("<<") {
                self.bump(); self.bump();
                let strip_tabs = if self.peek(0) == Some('-') { self.bump(); true } else { false };
                // delimiter may be quoted
                let mut delim = String::new();
                let mut quoted = false;
                while let Some(ch) = self.peek(0) {
                    if ch.is_whitespace() || matches!(ch, ';' | '&' | '|' | '<' | '>' | ')' | '(') { break; }
                    self.bump();
                    if ch == '\'' || ch == '"' { quoted = true; continue; }
                    if ch == '\\' { quoted = true; continue; }
                    delim.push(ch);
                }
                // The returned Op("<<") is pushed by tokenize() at index
                // `self.toks.len()`; queue the placeholder so it lands right
                // after it at index `self.toks.len() + 1`, where the pending
                // heredoc body update expects to find it.
                let idx = self.toks.len() + 1;
                self.queued = Some(Tok::HereDoc { body: String::new(), expand: !quoted });
                self.pending_heredocs.push((idx, delim, strip_tabs, !quoted));
                return Some(Tok::Op("<<".into()));
            }
            if self.starts_with("&&") { self.bump(); self.bump(); return Some(Tok::Op("&&".into())); }
            if self.starts_with("||") { self.bump(); self.bump(); return Some(Tok::Op("||".into())); }
            if self.starts_with(";;") { self.bump(); self.bump(); return Some(Tok::Op(";;".into())); }
            if self.starts_with(">>") { self.bump(); self.bump(); return Some(Tok::Op(">>".into())); }
            if self.starts_with(">&") { self.bump(); self.bump(); return Some(Tok::Op(">&".into())); }
            if self.starts_with("<&") { self.bump(); self.bump(); return Some(Tok::Op("<&".into())); }
            if self.starts_with("[[") {
                let next = self.peek(2);
                if next.map(|x| x.is_whitespace()).unwrap_or(true) {
                    self.bump(); self.bump();
                    return Some(Tok::Op("[[".into()));
                }
            }
            if self.starts_with("]]") {
                let prev_boundary = match self.toks.last() { Some(Tok::Word(_)) => true, _ => false };
                let after = self.peek(2);
                if prev_boundary && after.map(|x| x.is_whitespace() || x == ';' || x == '\n').unwrap_or(true) {
                    self.bump(); self.bump();
                    return Some(Tok::Op("]]".into()));
                }
            }
            if matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')') {
                self.bump();
                return Some(Tok::Op(c.to_string()));
            }
            if c == '{' {
                let n = self.peek(1);
                if n.map(|x| x.is_whitespace() || x == '\n').unwrap_or(true) {
                    self.bump();
                    return Some(Tok::Op("{".into()));
                }
            }
            if c == '}' {
                let n = self.peek(1);
                if n.map(|x| x.is_whitespace() || matches!(x, ';' | '\n' | ')')).unwrap_or(true) {
                    self.bump();
                    return Some(Tok::Op("}".into()));
                }
            }
            let w = self.read_word();
            if w.parts.is_empty() && w.array_target.is_none() && w.raw.is_empty() {
                self.bump();
                continue;
            }
            return Some(Tok::Word(w));
        }
    }

    fn tokenize(mut self) -> Result<Vec<Tok>, String> {
        while let Some(t) = self.next_token() {
            self.toks.push(t);
        }
        Ok(self.toks)
    }
}

pub fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    Lexer::new(src).tokenize()
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn new(toks: Vec<Tok>) -> Self { Self { toks, pos: 0 } }
    fn peek(&self) -> Option<&Tok> { self.toks.get(self.pos) }
    fn peek_at(&self, n: usize) -> Option<&Tok> { self.toks.get(self.pos + n) }
    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() { self.pos += 1; }
        t
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(o)) if o == op)
    }
    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) { self.pos += 1; true } else { false }
    }
    fn peek_plain(&self) -> Option<&str> {
        match self.peek() { Some(Tok::Word(w)) => w.plain(), _ => None }
    }
    fn skip_seps(&mut self) {
        while self.is_op(";") || self.is_op("NL") { self.pos += 1; }
    }
    fn skip_nl(&mut self) {
        while self.is_op("NL") { self.pos += 1; }
    }

    fn parse_script(&mut self) -> Result<Vec<Stmt>, String> {
        let out = self.parse_list(&[])?;
        self.skip_seps();
        if self.pos < self.toks.len() {
            return Err(format!("unexpected token: {:?}", self.peek()));
        }
        Ok(out)
    }

    fn parse_list(&mut self, stop_words: &[&str]) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::new();
        loop {
            self.skip_seps();
            match self.peek() {
                None => break,
                Some(Tok::Op(o)) if o == "}" || o == ")" || o == ";;" => break,
                Some(Tok::Word(w)) => {
                    if let Some(p) = w.plain() {
                        if stop_words.contains(&p) { break; }
                    }
                }
                _ => {}
            }
            let stmt = self.parse_and_or()?;
            out.push(stmt);
            // separator expected; tolerate EOF/stop/op
        }
        Ok(out)
    }

    fn parse_and_or(&mut self) -> Result<Stmt, String> {
        let first = self.parse_pipeline()?;
        let mut rest = Vec::new();
        loop {
            self.skip_nl();
            if self.is_op("&&") || self.is_op("||") {
                let op = match self.bump() { Some(Tok::Op(o)) => o, _ => unreachable!() };
                self.skip_nl();
                let rhs = self.parse_pipeline()?;
                rest.push((op, rhs));
            } else { break; }
        }
        if rest.is_empty() { Ok(first) } else { Ok(Stmt::AndOr { first: Box::new(first), rest }) }
    }

    fn parse_pipeline(&mut self) -> Result<Stmt, String> {
        let mut negate = false;
        if self.peek_plain() == Some("!") {
            self.bump();
            negate = true;
        }
        let first = self.parse_command()?;
        let mut stages = vec![first];
        while self.is_op("|") {
            self.bump();
            self.skip_nl();
            stages.push(self.parse_command()?);
        }
        if stages.len() == 1 && !negate { Ok(stages.remove(0)) }
        else { Ok(Stmt::Pipeline { negate, stages }) }
    }

    fn parse_command(&mut self) -> Result<Stmt, String> {
        // keyword-based compound commands
        if let Some(kw) = self.peek_plain().map(|s| s.to_string()) {
            match kw.as_str() {
                "if" => return self.parse_if(),
                "for" => return self.parse_for(),
                "while" | "until" => return self.parse_while(),
                "case" => return self.parse_case(),
                "function" => return self.parse_function_kw(),
                "{" => {
                    self.bump();
                    let body = self.parse_list(&[])?;
                    if !self.eat_op("}") { return Err("expected }".into()); }
                    let redirs = self.parse_redirs_only()?;
                    return Ok(Stmt::Group { body, subshell: false, redirs });
                }
                _ => {}
            }
        }
        if self.is_op("{") {
            self.bump();
            let body = self.parse_list(&[])?;
            if !self.eat_op("}") { return Err("expected }".into()); }
            let redirs = self.parse_redirs_only()?;
            return Ok(Stmt::Group { body, subshell: false, redirs });
        }
        if self.is_op("(") {
            self.bump();
            let body = self.parse_list(&[])?;
            if !self.eat_op(")") { return Err("expected )".into()); }
            let redirs = self.parse_redirs_only()?;
            return Ok(Stmt::Group { body, subshell: true, redirs });
        }
        if self.is_op("[[") {
            self.bump();
            let mut toks = Vec::new();
            while let Some(t) = self.peek() {
                if matches!(t, Tok::Op(o) if o == "]]") { self.bump(); break; }
                toks.push(self.bump().unwrap());
            }
            return Ok(Stmt::DoubleBracket { tokens: toks });
        }
        if let Some(Tok::Arith(a)) = self.peek().cloned() {
            self.bump();
            return Ok(Stmt::ArithCmd(a));
        }
        // function definition: name () compound
        if let Some(Tok::Word(w)) = self.peek().cloned() {
            if let Some(name) = w.plain() {
                if is_name(name) && matches!(self.peek_at(1), Some(Tok::Op(o)) if o == "(")
                    && matches!(self.peek_at(2), Some(Tok::Op(o)) if o == ")")
                {
                    let name = name.to_string();
                    self.bump(); self.bump(); self.bump();
                    self.skip_nl();
                    let body = self.parse_function_body()?;
                    return Ok(Stmt::FunctionDef { name, body });
                }
            }
        }
        self.parse_simple()
    }

    fn parse_function_body(&mut self) -> Result<Vec<Stmt>, String> {
        if self.is_op("{") {
            self.bump();
            let body = self.parse_list(&[])?;
            if !self.eat_op("}") { return Err("expected } in function".into()); }
            Ok(body)
        } else {
            Ok(vec![self.parse_command()?])
        }
    }

    fn parse_function_kw(&mut self) -> Result<Stmt, String> {
        self.bump(); // function
        let name = match self.bump() {
            Some(Tok::Word(w)) => w.plain().map(|s| s.to_string()).ok_or("bad function name")?,
            _ => return Err("expected function name".into()),
        };
        if self.is_op("(") { self.bump(); let _ = self.eat_op(")"); }
        self.skip_nl();
        let body = self.parse_function_body()?;
        Ok(Stmt::FunctionDef { name, body })
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.bump(); // if
        let mut branches = Vec::new();
        let cond = self.parse_list(&["then"])?;
        if self.peek_plain() != Some("then") { return Err("expected then".into()); }
        self.bump();
        let body = self.parse_list(&["elif", "else", "fi"])?;
        branches.push((cond, body));
        while self.peek_plain() == Some("elif") {
            self.bump();
            let cond = self.parse_list(&["then"])?;
            if self.peek_plain() != Some("then") { return Err("expected then after elif".into()); }
            self.bump();
            let body = self.parse_list(&["elif", "else", "fi"])?;
            branches.push((cond, body));
        }
        let else_body = if self.peek_plain() == Some("else") {
            self.bump();
            Some(self.parse_list(&["fi"])?)
        } else { None };
        if self.peek_plain() != Some("fi") { return Err("expected fi".into()); }
        self.bump();
        Ok(Stmt::If { branches, else_body })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.bump(); // for
        if let Some(Tok::Arith(a)) = self.peek().cloned() {
            self.bump();
            // optional separators then do
            self.skip_seps();
            if self.peek_plain() != Some("do") { return Err("expected do after for ((...))".into()); }
            self.bump();
            let body = self.parse_list(&["done"])?;
            if self.peek_plain() != Some("done") { return Err("expected done".into()); }
            self.bump();
            return Ok(Stmt::For { var: String::new(), words: None, arith: Some(a), body });
        }
        let var = match self.bump() {
            Some(Tok::Word(w)) => w.plain().map(|s| s.to_string()).ok_or("bad for var")?,
            _ => return Err("expected for variable".into()),
        };
        self.skip_nl();
        let mut words = None;
        if self.peek_plain() == Some("in") {
            self.bump();
            let mut ws = Vec::new();
            while let Some(Tok::Word(_)) = self.peek() {
                if let Some(Tok::Word(w)) = self.bump() { ws.push(w); }
            }
            words = Some(ws);
        }
        self.skip_seps();
        if self.peek_plain() != Some("do") { return Err("expected do".into()); }
        self.bump();
        let body = self.parse_list(&["done"])?;
        if self.peek_plain() != Some("done") { return Err("expected done".into()); }
        self.bump();
        Ok(Stmt::For { var, words, arith: None, body })
    }

    fn parse_while(&mut self) -> Result<Stmt, String> {
        let until = self.peek_plain() == Some("until");
        self.bump();
        let cond = self.parse_list(&["do"])?;
        if self.peek_plain() != Some("do") { return Err("expected do".into()); }
        self.bump();
        let body = self.parse_list(&["done"])?;
        if self.peek_plain() != Some("done") { return Err("expected done".into()); }
        self.bump();
        let redirs = self.parse_redirs_only()?;
        let stmt = Stmt::While { until, cond, body };
        if redirs.is_empty() { Ok(stmt) } else {
            Ok(Stmt::Group { body: vec![stmt], subshell: false, redirs })
        }
    }

    fn parse_case(&mut self) -> Result<Stmt, String> {
        self.bump(); // case
        let word = match self.bump() { Some(Tok::Word(w)) => w, _ => return Err("expected case word".into()) };
        self.skip_seps();
        if self.peek_plain() != Some("in") { return Err("expected in after case".into()); }
        self.bump();
        let mut arms = Vec::new();
        loop {
            self.skip_seps();
            if self.peek_plain() == Some("esac") { self.bump(); break; }
            if self.peek().is_none() { return Err("unterminated case".into()); }
            let _ = self.eat_op("(");
            let mut pats = Vec::new();
            loop {
                match self.peek() {
                    Some(Tok::Word(_)) => { if let Some(Tok::Word(w)) = self.bump() { pats.push(w); } }
                    _ => break,
                }
                if self.eat_op("|") { continue; } else { break; }
            }
            if !self.eat_op(")") { return Err("expected ) in case pattern".into()); }
            let body = self.parse_list(&["esac"])?;
            let _ = self.eat_op(";;");
            arms.push((pats, body));
            self.skip_seps();
            if self.peek_plain() == Some("esac") { self.bump(); break; }
            if self.peek().is_none() { return Err("unterminated case".into()); }
        }
        Ok(Stmt::Case { word, arms })
    }

    fn parse_redir_at(&mut self, toks: &mut Vec<Tok>) -> Result<Option<Redir>, String> {
        let _ = toks;
        Ok(None)
    }

    fn parse_redirs_only(&mut self) -> Result<Vec<Redir>, String> {
        let mut redirs = Vec::new();
        while let Some(r) = self.try_parse_redir(&mut Vec::new())? {
            redirs.push(r);
        }
        Ok(redirs)
    }

    fn try_parse_redir(&mut self, words: &mut Vec<Word>) -> Result<Option<Redir>, String> {
        // `2>` style: digits word followed by redir operator
        let mut fd_override: Option<i32> = None;
        if let Some(Tok::Word(w)) = self.peek().cloned() {
            if let Some(p) = w.plain() {
                if w.adjacent_op && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
                    let next = self.peek_at(1);
                    let is_redir = matches!(next, Some(Tok::Op(o)) if matches!(o.as_str(), "<" | ">" | ">>" | "<<" | "<<<" | ">&" | "<&"));
                    if is_redir {
                        fd_override = Some(p.parse::<i32>().unwrap_or(1));
                        self.bump();
                    }
                }
            }
        }
        let op = match self.peek() {
            Some(Tok::Op(o)) if matches!(o.as_str(), "<" | ">" | ">>" | "<<" | "<<<" | ">&" | "<&") => o.clone(),
            _ => {
                if let Some(fd) = fd_override { words.push(Word::lit(fd.to_string(), false)); }
                return Ok(None);
            }
        };
        self.bump();
        match op.as_str() {
            "<<" => {
                let (body, expand) = match self.bump() {
                    Some(Tok::HereDoc { body, expand }) => (body, expand),
                    _ => return Err("expected heredoc body".into()),
                };
                Ok(Some(Redir { fd: fd_override.unwrap_or(0), kind: RedirKind::HereDoc, target: None, heredoc: Some((body, expand)), dup_fd: None }))
            }
            "<<<" => {
                let target = match self.bump() { Some(Tok::Word(w)) => w, _ => return Err("expected here-string".into()) };
                Ok(Some(Redir { fd: fd_override.unwrap_or(0), kind: RedirKind::HereString, target: Some(target), heredoc: None, dup_fd: None }))
            }
            "<" => {
                let target = match self.bump() { Some(Tok::Word(w)) => w, _ => return Err("expected input file".into()) };
                Ok(Some(Redir { fd: fd_override.unwrap_or(0), kind: RedirKind::In, target: Some(target), heredoc: None, dup_fd: None }))
            }
            ">" | ">>" => {
                let target = match self.bump() { Some(Tok::Word(w)) => w, _ => return Err("expected output file".into()) };
                let kind = if op == ">>" { RedirKind::Append } else { RedirKind::Out };
                Ok(Some(Redir { fd: fd_override.unwrap_or(1), kind, target: Some(target), heredoc: None, dup_fd: None }))
            }
            ">&" | "<&" => {
                let target = match self.bump() {
                    Some(Tok::Word(w)) => w,
                    _ => return Err("expected fd".into()),
                };
                let dup_fd = target.plain().and_then(|s| s.parse::<i32>().ok()).unwrap_or(-1);
                let kind = if op == ">&" { RedirKind::DupOut } else { RedirKind::DupIn };
                Ok(Some(Redir { fd: fd_override.unwrap_or(if op == ">&" { 1 } else { 0 }), kind, target: Some(target), heredoc: None, dup_fd: Some(dup_fd) }))
            }
            _ => Ok(None),
        }
    }

    fn parse_simple(&mut self) -> Result<Stmt, String> {
        let mut words = Vec::new();
        let mut redirs = Vec::new();
        loop {
            match self.peek() {
                None => break,
                Some(Tok::Op(o)) => {
                    if matches!(o.as_str(), ";" | "NL" | "&&" | "||" | "|" | ")" | "}" | ";;") { break; }
                    if matches!(o.as_str(), "<" | ">" | ">>" | "<<" | "<<<" | ">&" | "<&") {
                        if let Some(r) = self.try_parse_redir(&mut words)? { redirs.push(r); continue; }
                    }
                    // stray op: stop to avoid infinite loop
                    break;
                }
                Some(Tok::Word(_)) => {
                    // Could be fd prefix to a redirection.
                    if let Some(Tok::Word(w)) = self.peek().cloned() {
                        if let Some(p) = w.plain() {
                            if w.adjacent_op && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
                                let next = self.peek_at(1);
                                if matches!(next, Some(Tok::Op(o)) if matches!(o.as_str(), "<" | ">" | ">>" | "<<" | "<<<" | ">&" | "<&")) {
                                    if let Some(r) = self.try_parse_redir(&mut words)? { redirs.push(r); continue; }
                                }
                            }
                        }
                    }
                    if let Some(Tok::Word(w)) = self.bump() { words.push(w); }
                }
                _ => break,
            }
        }
        if words.is_empty() && redirs.is_empty() {
            return Err(format!("expected command near {:?}", self.peek()));
        }
        Ok(Stmt::Simple(SimpleCmd { words, redirs }))
    }
}

pub fn parse_script(src: &str) -> Result<Vec<Stmt>, String> {
    let toks = tokenize(src)?;
    let mut p = Parser::new(toks);
    p.parse_script()
}
