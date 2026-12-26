//! Arithmetic, glob matching, brace expansion, and printf formatting.

use crate::runtime::Runtime;
use crate::syntax::is_name;

// ---------------------------------------------------------------------------
// Arithmetic
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum ATok {
    Num(i64),
    Ident(String),
    Op(String),
}

fn tokenize_arith(src: &str, rt: &Runtime, cmd_sub: &mut dyn FnMut(&str) -> String) -> Result<Vec<ATok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() { i += 1; continue; }
        // command substitution or variable expansion inside arithmetic
        if c == '$' {
            i += 1;
            if i >= cs.len() { break; }
            if cs[i] == '(' {
                if i + 1 < cs.len() && cs[i + 1] == '(' {
                    // nested arithmetic $((...))
                    i += 2;
                    let mut depth = 1usize;
                    let mut inner = String::new();
                    while i < cs.len() {
                        let ch = cs[i];
                        if ch == '(' { depth += 1; inner.push(ch); }
                        else if ch == ')' {
                            if depth == 1 && i + 1 < cs.len() && cs[i + 1] == ')' { i += 1; break; }
                            depth -= 1; inner.push(ch);
                        } else { inner.push(ch); }
                        i += 1;
                    }
                    let v = eval_arith(&inner, rt, cmd_sub)?;
                    out.push(ATok::Num(v));
                    i += 1;
                    continue;
                }
                i += 1;
                let mut depth = 1usize;
                let mut inner = String::new();
                while i < cs.len() {
                    let ch = cs[i];
                    if ch == '(' { depth += 1; inner.push(ch); }
                    else if ch == ')' { depth -= 1; if depth == 0 { break; } inner.push(ch); }
                    else if ch == '\'' || ch == '"' {
                        let q = ch; inner.push(ch); i += 1;
                        while i < cs.len() { let x = cs[i]; inner.push(x); i += 1; if x == q { break; } }
                        continue;
                    } else { inner.push(ch); }
                    i += 1;
                }
                i += 1;
                let s = cmd_sub(&inner);
                let n = parse_arith_number(s.trim());
                out.push(ATok::Num(n));
                continue;
            } else if cs[i] == '{' {
                i += 1;
                let mut name = String::new();
                while i < cs.len() && cs[i] != '}' { name.push(cs[i]); i += 1; }
                i += 1;
                out.push(ATok::Num(arith_var(rt, &name)?));
                continue;
            } else {
                let mut name = String::new();
                if cs[i].is_ascii_digit() {
                    name.push(cs[i]); i += 1;
                } else if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
                    while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') { name.push(cs[i]); i += 1; }
                }
                out.push(ATok::Num(arith_var(rt, &name)?));
                continue;
            }
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '#') { i += 1; }
            let s: String = cs[start..i].iter().collect();
            out.push(ATok::Num(parse_arith_number(&s)));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') { i += 1; }
            let name: String = cs[start..i].iter().collect();
            out.push(ATok::Ident(name));
            continue;
        }
        let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
        if ["++", "--", "+=", "-=", "*=", "/=", "%=", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "**"].contains(&two.as_str()) {
            out.push(ATok::Op(two));
            i += 2;
            continue;
        }
        out.push(ATok::Op(c.to_string()));
        i += 1;
    }
    Ok(out)
}

fn arith_var(rt: &Runtime, name: &str) -> Result<i64, String> {
    if rt.options.borrow().nounset && !rt.var_is_set(name) {
        rt.nounset_violation(name);
        return Err(format!("{name}: unbound variable"));
    }
    Ok(parse_arith_number(&rt.get_var(name)))
}

pub fn parse_arith_number(s: &str) -> i64 {
    let t = s.trim();
    if t.is_empty() { return 0; }
    if let Some(pos) = t.find('#') {
        let base = t[..pos].parse::<u32>().unwrap_or(10).clamp(2, 36);
        let digits = &t[pos + 1..];
        return i64::from_str_radix(digits, base).unwrap_or(0);
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).unwrap_or(0);
    }
    if t.len() > 1 && t.starts_with('0') && t.chars().all(|c| ('0'..='7').contains(&c)) {
        return i64::from_str_radix(&t[1..], 8).unwrap_or(0);
    }
    if let Ok(n) = t.parse::<i64>() { return n; }
    if let Ok(f) = t.parse::<f64>() { return f as i64; }
    // leading numeric prefix
    let mut end = 0;
    let bytes = t.as_bytes();
    if end < bytes.len() && (bytes[end] == b'-' || bytes[end] == b'+') { end += 1; }
    while end < bytes.len() && bytes[end].is_ascii_digit() { end += 1; }
    t[..end].parse::<i64>().unwrap_or(0)
}

struct AParser<'a> {
    toks: Vec<ATok>,
    pos: usize,
    rt: &'a Runtime,
}

impl<'a> AParser<'a> {
    fn peek(&self) -> Option<&ATok> { self.toks.get(self.pos) }
    fn bump(&mut self) -> Option<ATok> { let t = self.toks.get(self.pos).cloned(); if t.is_some() { self.pos += 1; } t }
    fn is_op(&self, op: &str) -> bool { matches!(self.peek(), Some(ATok::Op(o)) if o == op) }
    fn eat(&mut self, op: &str) -> bool { if self.is_op(op) { self.pos += 1; true } else { false } }

    fn value_of_ident(&self, name: &str) -> Result<i64, String> {
        arith_var(self.rt, name)
    }

    fn assignment(&mut self) -> Result<i64, String> {
        // detect lvalue assignment / increment
        if let Some(ATok::Ident(name)) = self.peek().cloned() {
            match self.toks.get(self.pos + 1) {
                Some(ATok::Op(o)) if ["=", "+=", "-=", "*=", "/=", "%="].contains(&o.as_str()) => {
                    let op = o.clone();
                    self.pos += 2;
                    let rhs = self.assignment()?;
                    let old = if op == "=" { 0 } else { self.value_of_ident(&name)? };
                    let val = match op.as_str() {
                        "=" => rhs,
                        "+=" => old + rhs,
                        "-=" => old - rhs,
                        "*=" => old * rhs,
                        "/=" => if rhs == 0 { return Err("division by zero".into()); } else { old / rhs },
                        "%=" => if rhs == 0 { return Err("division by zero".into()); } else { old % rhs },
                        _ => rhs,
                    };
                    self.rt.set_var(&name, val.to_string());
                    return Ok(val);
                }
                Some(ATok::Op(o)) if o == "++" || o == "--" => {
                    let op = o.clone();
                    self.pos += 2;
                    let old = self.value_of_ident(&name)?;
                    let val = if op == "++" { old + 1 } else { old - 1 };
                    self.rt.set_var(&name, val.to_string());
                    return Ok(old);
                }
                _ => {}
            }
        }
        if let Some(ATok::Op(o)) = self.peek().cloned() {
            if o == "++" || o == "--" {
                if let Some(ATok::Ident(name)) = self.toks.get(self.pos + 1).cloned() {
                    self.pos += 2;
                    let old = self.value_of_ident(&name)?;
                    let val = if o == "++" { old + 1 } else { old - 1 };
                    self.rt.set_var(&name, val.to_string());
                    return Ok(val);
                }
            }
        }
        self.ternary()
    }

    fn ternary(&mut self) -> Result<i64, String> {
        let cond = self.logical_or()?;
        if self.eat("?") {
            let a = self.assignment()?;
            if !self.eat(":") { return Err("expected ':' in arithmetic".into()); }
            let b = self.assignment()?;
            return Ok(if cond != 0 { a } else { b });
        }
        Ok(cond)
    }

    fn logical_or(&mut self) -> Result<i64, String> {
        let mut lhs = self.logical_and()?;
        while self.eat("||") {
            let rhs = self.logical_and()?;
            lhs = if lhs != 0 || rhs != 0 { 1 } else { 0 };
        }
        Ok(lhs)
    }
    fn logical_and(&mut self) -> Result<i64, String> {
        let mut lhs = self.bit_or()?;
        while self.eat("&&") {
            let rhs = self.bit_or()?;
            lhs = if lhs != 0 && rhs != 0 { 1 } else { 0 };
        }
        Ok(lhs)
    }
    fn bit_or(&mut self) -> Result<i64, String> {
        let mut lhs = self.bit_xor()?;
        while self.is_op("|") {
            self.pos += 1;
            let rhs = self.bit_xor()?;
            lhs |= rhs;
        }
        Ok(lhs)
    }
    fn bit_xor(&mut self) -> Result<i64, String> {
        let mut lhs = self.bit_and()?;
        while self.is_op("^") {
            self.pos += 1;
            let rhs = self.bit_and()?;
            lhs ^= rhs;
        }
        Ok(lhs)
    }
    fn bit_and(&mut self) -> Result<i64, String> {
        let mut lhs = self.equality()?;
        while self.is_op("&") {
            self.pos += 1;
            let rhs = self.equality()?;
            lhs &= rhs;
        }
        Ok(lhs)
    }
    fn equality(&mut self) -> Result<i64, String> {
        let mut lhs = self.relational()?;
        loop {
            if self.eat("==") { let rhs = self.relational()?; lhs = if lhs == rhs { 1 } else { 0 }; }
            else if self.eat("!=") { let rhs = self.relational()?; lhs = if lhs != rhs { 1 } else { 0 }; }
            else { break; }
        }
        Ok(lhs)
    }
    fn relational(&mut self) -> Result<i64, String> {
        let mut lhs = self.shift()?;
        loop {
            if self.eat("<=") { let rhs = self.shift()?; lhs = if lhs <= rhs { 1 } else { 0 }; }
            else if self.eat(">=") { let rhs = self.shift()?; lhs = if lhs >= rhs { 1 } else { 0 }; }
            else if self.eat("<") { let rhs = self.shift()?; lhs = if lhs < rhs { 1 } else { 0 }; }
            else if self.eat(">") { let rhs = self.shift()?; lhs = if lhs > rhs { 1 } else { 0 }; }
            else { break; }
        }
        Ok(lhs)
    }
    fn shift(&mut self) -> Result<i64, String> {
        let mut lhs = self.additive()?;
        loop {
            if self.eat("<<") { let rhs = self.additive()?; lhs = lhs.wrapping_shl(rhs as u32); }
            else if self.eat(">>") { let rhs = self.additive()?; lhs = lhs.wrapping_shr(rhs as u32); }
            else { break; }
        }
        Ok(lhs)
    }
    fn additive(&mut self) -> Result<i64, String> {
        let mut lhs = self.multiplicative()?;
        loop {
            if self.eat("+") { let rhs = self.multiplicative()?; lhs = lhs.wrapping_add(rhs); }
            else if self.eat("-") { let rhs = self.multiplicative()?; lhs = lhs.wrapping_sub(rhs); }
            else { break; }
        }
        Ok(lhs)
    }
    fn multiplicative(&mut self) -> Result<i64, String> {
        let mut lhs = self.power()?;
        loop {
            if self.eat("*") { let rhs = self.power()?; lhs = lhs.wrapping_mul(rhs); }
            else if self.eat("/") { let rhs = self.power()?; if rhs == 0 { return Err("division by zero".into()); } lhs /= rhs; }
            else if self.eat("%") { let rhs = self.power()?; if rhs == 0 { return Err("division by zero".into()); } lhs %= rhs; }
            else { break; }
        }
        Ok(lhs)
    }
    fn power(&mut self) -> Result<i64, String> {
        let base = self.unary()?;
        if self.eat("**") {
            let exp = self.power()?;
            if exp < 0 { return Ok(0); }
            return Ok(base.wrapping_pow(exp as u32));
        }
        Ok(base)
    }
    fn unary(&mut self) -> Result<i64, String> {
        if self.eat("!") { let v = self.unary()?; return Ok(if v == 0 { 1 } else { 0 }); }
        if self.eat("~") { let v = self.unary()?; return Ok(!v); }
        if self.eat("-") { let v = self.unary()?; return Ok(-v); }
        if self.eat("+") { return self.unary(); }
        self.primary()
    }
    fn primary(&mut self) -> Result<i64, String> {
        match self.bump() {
            Some(ATok::Num(n)) => Ok(n),
            Some(ATok::Ident(name)) => self.value_of_ident(&name),
            Some(ATok::Op(o)) if o == "(" => {
                let v = self.assignment()?;
                if !self.eat(")") { return Err("expected ')' in arithmetic".into()); }
                Ok(v)
            }
            other => Err(format!("unexpected arithmetic token: {other:?}")),
        }
    }
}

pub fn eval_arith(src: &str, rt: &Runtime, cmd_sub: &mut dyn FnMut(&str) -> String) -> Result<i64, String> {
    let toks = tokenize_arith(src, rt, cmd_sub)?;
    if toks.is_empty() { return Ok(0); }
    let mut p = AParser { toks, pos: 0, rt };
    let v = p.assignment()?;
    if p.pos < p.toks.len() {
        return Err(format!("unexpected trailing arithmetic token: {:?}", p.toks[p.pos]));
    }
    Ok(v)
}

// ---------------------------------------------------------------------------
// Glob matching (shell patterns, including extglob alternatives)
// ---------------------------------------------------------------------------

pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_rec(&p, &t)
}

fn glob_match_rec(p: &[char], t: &[char]) -> bool {
    if p.is_empty() { return t.is_empty(); }
    match p[0] {
        '*' => {
            // collapse consecutive stars
            let mut rest = 1;
            while rest < p.len() && p[rest] == '*' { rest += 1; }
            for i in 0..=t.len() {
                if glob_match_rec(&p[rest..], &t[i..]) { return true; }
            }
            false
        }
        '?' => !t.is_empty() && glob_match_rec(&p[1..], &t[1..]),
        '[' => {
            if t.is_empty() { return false; }
            // find closing ]
            let mut j = 1;
            let neg = if j < p.len() && (p[j] == '!' || p[j] == '^') { j += 1; true } else { false };
            let start = j;
            if j < p.len() && p[j] == ']' { j += 1; }
            while j < p.len() && p[j] != ']' { j += 1; }
            if j >= p.len() { return t[0] == '[' && glob_match_rec(&p[1..], &t[1..]); }
            let mut matched = false;
            let mut k = start;
            let c = t[0];
            while k < j {
                if k + 2 < j && p[k + 1] == '-' {
                    let (a, b) = (p[k], p[k + 2]);
                    if a <= c && c <= b { matched = true; }
                    k += 3;
                } else {
                    if p[k] == c { matched = true; }
                    k += 1;
                }
            }
            if neg { matched = !matched; }
            matched && glob_match_rec(&p[j + 1..], &t[1..])
        }
        '@' | '!' | '?' | '+' | '*' if p.len() > 1 && p[1] == '(' => {
            let kind = p[0];
            // find matching close paren
            let mut depth = 1usize;
            let mut j = 2usize;
            while j < p.len() && depth > 0 {
                if p[j] == '(' { depth += 1; }
                if p[j] == ')' { depth -= 1; if depth == 0 { break; } }
                j += 1;
            }
            if j >= p.len() { return false; }
            let inner = &p[2..j];
            let rest = &p[j + 1..];
            // split alternatives at top-level |
            let mut alts: Vec<&[char]> = Vec::new();
            let mut start = 0;
            let mut d = 0usize;
            for (idx, ch) in inner.iter().enumerate() {
                if *ch == '(' { d += 1; }
                if *ch == ')' { d -= 1; }
                if *ch == '|' && d == 0 {
                    alts.push(&inner[start..idx]);
                    start = idx + 1;
                }
            }
            alts.push(&inner[start..]);
            match kind {
                '@' => {
                    for alt in alts {
                        for len in 0..=t.len() {
                            if glob_match_rec(alt, &t[..len]) && glob_match_rec(rest, &t[len..]) {
                                return true;
                            }
                        }
                    }
                    false
                }
                '!' => {
                    let any = alts.iter().any(|alt| glob_match_rec(alt, t));
                    !any && glob_match_rec(rest, &t[t.len()..])
                }
                _ => {
                    for alt in alts {
                        for len in 0..=t.len() {
                            if glob_match_rec(alt, &t[..len]) && glob_match_rec(rest, &t[len..]) {
                                return true;
                            }
                        }
                    }
                    false
                }
            }
        }
        '\\' => {
            if p.len() > 1 {
                !t.is_empty() && t[0] == p[1] && glob_match_rec(&p[2..], &t[1..])
            } else {
                !t.is_empty() && t[0] == '\\' && glob_match_rec(&p[1..], &t[1..])
            }
        }
        c => !t.is_empty() && t[0] == c && glob_match_rec(&p[1..], &t[1..]),
    }
}

// ---------------------------------------------------------------------------
// Brace expansion
// ---------------------------------------------------------------------------

pub fn brace_expand(word: &str) -> Vec<String> {
    // Find the first unquoted (we operate on already-expanded text) brace group.
    let cs: Vec<char> = word.chars().collect();
    let mut i = 0usize;
    while i < cs.len() {
        if cs[i] == '{' {
            // find matching close and top-level commas / range
            let mut depth = 1usize;
            let mut j = i + 1;
            let mut commas = Vec::new();
            while j < cs.len() && depth > 0 {
                match cs[j] {
                    '{' => depth += 1,
                    '}' => { depth -= 1; if depth == 0 { break; } }
                    ',' if depth == 1 => commas.push(j),
                    _ => {}
                }
                j += 1;
            }
            if depth != 0 { i += 1; continue; }
            let inner: String = cs[i + 1..j].iter().collect();
            let prefix: String = cs[..i].iter().collect();
            let suffix: String = cs[j + 1..].iter().collect();
            let mut alternatives: Vec<String> = Vec::new();
            if commas.is_empty() {
                if let Some(seq) = expand_sequence(&inner) {
                    alternatives = seq;
                } else {
                    i += 1;
                    continue;
                }
            } else {
                let mut start = i + 1;
                for cpos in commas.iter().copied().chain(std::iter::once(j)) {
                    let piece: String = cs[start..cpos].iter().collect();
                    alternatives.extend(brace_expand(&piece));
                    start = cpos + 1;
                }
            }
            let mut out = Vec::new();
            for alt in alternatives {
                for tail in brace_expand(&suffix) {
                    for pre in brace_expand(&prefix) {
                        out.push(format!("{pre}{alt}{tail}"));
                    }
                }
            }
            return out;
        }
        i += 1;
    }
    vec![word.to_string()]
}

fn expand_sequence(inner: &str) -> Option<Vec<String>> {
    if !inner.contains("..") { return None; }
    let parts: Vec<&str> = inner.split("..").collect();
    if parts.len() < 2 || parts.len() > 3 { return None; }
    let step: i64 = if parts.len() == 3 { parts[2].parse().ok()? } else { 1 };
    let step = if step == 0 { 1 } else { step };
    if let (Ok(a), Ok(b)) = (parts[0].parse::<i64>(), parts[1].parse::<i64>()) {
        let mut out = Vec::new();
        let mut x = a;
        let width = if (parts[0].starts_with('0') && parts[0].len() > 1) || (parts[1].starts_with('0') && parts[1].len() > 1) {
            parts[0].len().max(parts[1].len())
        } else { 0 };
        let signed = parts[0].starts_with('-') || parts[1].starts_with('-');
        let absstep = step.abs();
        if a <= b {
            while x <= b {
                out.push(if width > 0 && !signed { format!("{:0width$}", x, width = width) } else { x.to_string() });
                x += absstep;
                if out.len() > 10000 { break; }
            }
        } else {
            while x >= b {
                out.push(if width > 0 && !signed { format!("{:0width$}", x, width = width) } else { x.to_string() });
                x -= absstep;
                if out.len() > 10000 { break; }
            }
        }
        return Some(out);
    }
    let a = parts[0].chars().next()?;
    let b = parts[1].chars().next()?;
    if parts[0].chars().count() != 1 || parts[1].chars().count() != 1 { return None; }
    if !a.is_ascii_alphabetic() || !b.is_ascii_alphabetic() { return None; }
    let mut out = Vec::new();
    let step_abs = step.abs();
    if a <= b {
        let mut c = a as u32;
        while c <= b as u32 {
            if let Some(ch) = char::from_u32(c) { out.push(ch.to_string()); }
            c += step_abs as u32;
        }
    } else {
        let mut c = a as i64;
        while c >= b as i64 {
            if let Some(ch) = char::from_u32(c as u32) { out.push(ch.to_string()); }
            c -= step_abs;
        }
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// printf formatting (shared by printf builtin, utilities, and awk)
// ---------------------------------------------------------------------------

fn parse_int_arg(s: &str) -> i64 {
    let t = s.trim();
    if t.is_empty() { return 0; }
    if let Some(rest) = t.strip_prefix('\'') {
        return rest.chars().next().map(|c| c as i64).unwrap_or(0);
    }
    parse_arith_number(t)
}

fn parse_float_arg(s: &str) -> f64 {
    s.trim().parse::<f64>().unwrap_or(0.0)
}

/// POSIX printf-style formatting. `args` are raw string arguments.
/// `escape_b` enables the `%b` extension with backslash escapes.
pub fn shell_printf(fmt: &str, args: &[String]) -> String {
    let mut out = String::new();
    let fc: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    let mut arg_idx = 0usize;
    let mut consumed_any = false;
    // Repeat format while arguments remain (POSIX behavior).
    loop {
        let start_arg = arg_idx;
        i = 0;
        while i < fc.len() {
            let c = fc[i];
            if c == '\\' {
                let (s, ni) = decode_escape(&fc, i);
                out.push_str(&s);
                i = ni;
                continue;
            }
            if c != '%' { out.push(c); i += 1; continue; }
            if i + 1 < fc.len() && fc[i + 1] == '%' { out.push('%'); i += 2; continue; }
            // parse flags, width, precision
            let mut j = i + 1;
            let mut flags = String::new();
            while j < fc.len() && "-+ #0".contains(fc[j]) { flags.push(fc[j]); j += 1; }
            let mut width_s = String::new();
            while j < fc.len() && fc[j].is_ascii_digit() { width_s.push(fc[j]); j += 1; }
            if j < fc.len() && fc[j] == '*' {
                let w = parse_int_arg(args.get(arg_idx).map(|s| s.as_str()).unwrap_or("0"));
                arg_idx += 1;
                width_s = w.to_string();
                j += 1;
            }
            let mut prec: Option<usize> = None;
            if j < fc.len() && fc[j] == '.' {
                j += 1;
                let mut ps = String::new();
                while j < fc.len() && fc[j].is_ascii_digit() { ps.push(fc[j]); j += 1; }
                if j < fc.len() && fc[j] == '*' {
                    let p = parse_int_arg(args.get(arg_idx).map(|s| s.as_str()).unwrap_or("0"));
                    arg_idx += 1;
                    ps = p.max(0).to_string();
                    j += 1;
                }
                prec = Some(ps.parse().unwrap_or(0));
            }
            while j < fc.len() && "hlLzjt".contains(fc[j]) { j += 1; }
            if j >= fc.len() { out.push('%'); break; }
            let spec = fc[j];
            j += 1;
            let width: Option<usize> = if width_s.is_empty() { None } else { width_s.parse().ok() };
            let left = flags.contains('-');
            let zero = flags.contains('0') && !left;
            let plus = flags.contains('+');
            let space = flags.contains(' ');
            let alt = flags.contains('#');
            let arg = args.get(arg_idx).cloned().unwrap_or_default();
            if spec != '%' {
                arg_idx += 1;
                consumed_any = true;
            }
            let body: String = match spec {
                's' => {
                    let mut s = arg.clone();
                    if let Some(p) = prec { s = s.chars().take(p).collect(); }
                    pad(&s, width, left, ' ', 0)
                }
                'b' => {
                    let decoded = decode_escapes(&arg);
                    let mut s = decoded;
                    if let Some(p) = prec { s = s.chars().take(p).collect(); }
                    pad(&s, width, left, ' ', 0)
                }
                'c' => {
                    let ch = arg.chars().next().map(|c| c.to_string()).unwrap_or_default();
                    pad(&ch, width, left, ' ', 0)
                }
                'd' | 'i' => {
                    let n = parse_int_arg(&arg);
                    let sign = if n < 0 { "-" } else if plus { "+" } else if space { " " } else { "" };
                    let mut digits = n.unsigned_abs().to_string();
                    if let Some(p) = prec {
                        if digits.len() < p { digits = format!("{}{}", "0".repeat(p - digits.len()), digits); }
                    }
                    if n == 0 && prec == Some(0) { digits.clear(); }
                    let s = format!("{sign}{digits}");
                    pad_numeric(&s, width, left, zero, sign.len())
                }
                'u' => {
                    let n = parse_int_arg(&arg) as u64;
                    let mut digits = n.to_string();
                    if let Some(p) = prec {
                        if digits.len() < p { digits = format!("{}{}", "0".repeat(p - digits.len()), digits); }
                    }
                    pad(&digits, width, left, if zero { '0' } else { ' ' }, 0)
                }
                'o' => {
                    let n = parse_int_arg(&arg) as u64;
                    let mut digits = format!("{n:o}");
                    if let Some(p) = prec {
                        if digits.len() < p { digits = format!("{}{}", "0".repeat(p - digits.len()), digits); }
                    }
                    if alt && !digits.starts_with('0') { digits.insert(0, '0'); }
                    pad(&digits, width, left, if zero { '0' } else { ' ' }, 0)
                }
                'x' | 'X' => {
                    let n = parse_int_arg(&arg) as u64;
                    let mut digits = if spec == 'x' { format!("{n:x}") } else { format!("{n:X}") };
                    if let Some(p) = prec {
                        if digits.len() < p { digits = format!("{}{}", "0".repeat(p - digits.len()), digits); }
                    }
                    if alt && n != 0 {
                        digits = format!("{}{}", if spec == 'x' { "0x" } else { "0X" }, digits);
                    }
                    pad(&digits, width, left, if zero { '0' } else { ' ' }, 0)
                }
                'f' | 'F' | 'e' | 'E' | 'g' | 'G' => {
                    let f = parse_float_arg(&arg);
                    let p = prec.unwrap_or(6);
                    let mut s = match spec {
                        'f' | 'F' => format!("{:.*}", p, f),
                        'e' => format!("{:.*e}", p, f),
                        'E' => format!("{:.*E}", p, f),
                        'g' => format_general(f, p, false),
                        'G' => format_general(f, p, true),
                        _ => unreachable!(),
                    };
                    if plus && f >= 0.0 { s.insert(0, '+'); }
                    else if space && f >= 0.0 { s.insert(0, ' '); }
                    let sign_len = if s.starts_with('-') || s.starts_with('+') || s.starts_with(' ') { 1 } else { 0 };
                    pad_numeric(&s, width, left, zero, sign_len)
                }
                _ => {
                    out.push('%');
                    out.push(spec);
                    String::new()
                }
            };
            if spec != '%' { out.push_str(&body); }
            i = j;
        }
        if arg_idx >= args.len() { break; }
        if !consumed_any || arg_idx == start_arg { break; }
        if arg_idx >= args.len() { break; }
    }
    out
}

fn pad(s: &str, width: Option<usize>, left: bool, fill: char, _sign: usize) -> String {
    let Some(w) = width else { return s.to_string(); };
    let len = s.chars().count();
    if len >= w { return s.to_string(); }
    let padding: String = std::iter::repeat(fill).take(w - len).collect();
    if left { format!("{s}{padding}") } else { format!("{padding}{s}") }
}

fn pad_numeric(s: &str, width: Option<usize>, left: bool, zero: bool, sign_len: usize) -> String {
    let Some(w) = width else { return s.to_string(); };
    let len = s.chars().count();
    if len >= w { return s.to_string(); }
    if zero && !left {
        let (sign, rest) = s.split_at(sign_len.min(s.len()));
        let zeros = "0".repeat(w - len);
        format!("{sign}{zeros}{rest}")
    } else {
        pad(s, width, left, ' ', 0)
    }
}

fn format_general(f: f64, prec: usize, upper: bool) -> String {
    let p = if prec == 0 { 1 } else { prec };
    let abs = f.abs();
    let exp = if abs == 0.0 { 0 } else { abs.log10().floor() as i32 };
    let mut s = if exp < -4 || exp >= p as i32 {
        format!("{:.*e}", p - 1, f)
    } else {
        let dec = (p as i32 - 1 - exp).max(0) as usize;
        format!("{:.*}", dec, f)
    };
    if !s.contains('e') && s.contains('.') {
        while s.ends_with('0') { s.pop(); }
        if s.ends_with('.') { s.pop(); }
    }
    if upper { s = s.to_uppercase(); }
    s
}

fn decode_escape(cs: &[char], i: usize) -> (String, usize) {
    // cs[i] == '\\'
    if i + 1 >= cs.len() { return ("\\".into(), i + 1); }
    let n = cs[i + 1];
    match n {
        'n' => ("\n".into(), i + 2),
        't' => ("\t".into(), i + 2),
        'r' => ("\r".into(), i + 2),
        'a' => ("\x07".into(), i + 2),
        'b' => ("\x08".into(), i + 2),
        'f' => ("\x0c".into(), i + 2),
        'v' => ("\x0b".into(), i + 2),
        '\\' => ("\\".into(), i + 2),
        '"' => ("\"".into(), i + 2),
        '\'' => ("'".into(), i + 2),
        'e' | 'E' => ("\x1b".into(), i + 2),
        '0'..='7' => {
            let mut val = 0u32;
            let mut j = i + 1;
            let mut count = 0;
            while j < cs.len() && count < 3 && ('0'..='7').contains(&cs[j]) {
                val = val * 8 + cs[j].to_digit(8).unwrap();
                j += 1;
                count += 1;
            }
            (char::from_u32(val).unwrap_or('\0').to_string(), j)
        }
        'x' => {
            let mut val = 0u32;
            let mut j = i + 2;
            let mut count = 0;
            while j < cs.len() && count < 2 && cs[j].is_ascii_hexdigit() {
                val = val * 16 + cs[j].to_digit(16).unwrap();
                j += 1;
                count += 1;
            }
            (char::from_u32(val).unwrap_or('\0').to_string(), j)
        }
        'c' => ("".into(), cs.len()),
        _ => {
            // GNU printf leaves unknown escapes as backslash + char
            (format!("\\{n}"), i + 2)
        }
    }
}

pub fn decode_escapes(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < cs.len() {
        if cs[i] == '\\' {
            let (piece, ni) = decode_escape(&cs, i);
            if cs.get(i + 1) == Some(&'c') { break; }
            out.push_str(&piece);
            i = ni;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Shell variable expansion helpers
// ---------------------------------------------------------------------------

pub fn is_valid_var_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Expand `${...}` operators. The caller supplies the raw inner text and a
/// closure to read variables and arrays. Returns the resulting string, or
/// multiple strings for `@` expansions.
pub struct ParamExpander<'a> {
    pub rt: &'a Runtime,
    pub quoted: bool,
    pub get_var: &'a dyn Fn(&str) -> Option<String>,
    pub get_array_elem: &'a dyn Fn(&str, &str) -> Option<String>,
    pub array_keys: &'a dyn Fn(&str) -> Vec<String>,
    pub expand_word: &'a dyn Fn(&str) -> String,
    pub cmd_sub: &'a mut dyn FnMut(&str) -> String,
    pub arith: &'a mut dyn FnMut(&str) -> Result<i64, String>,
}

pub fn expand_param(inner: &str, ex: &mut ParamExpander<'_>) -> Result<Vec<String>, String> {
    // Handle prefix length `#` and indirect `!` and case conversion `@Q`.
    let mut rest = inner;
    let mut length_op = false;
    let mut keys_op = false;
    if let Some(r) = rest.strip_prefix('#') {
        // `${#}` alone is $#; `${#var}` length
        if !r.is_empty() { length_op = true; rest = r; }
    } else if let Some(r) = rest.strip_prefix('!') {
        if !r.is_empty() { keys_op = true; rest = r; }
    }
    // Parse variable name and optional [subscript].
    let bytes: Vec<char> = rest.chars().collect();
    let mut idx = 0usize;
    let name: String;
    if idx < bytes.len() && bytes[idx].is_ascii_digit() {
        name = bytes[idx].to_string();
        idx += 1;
    } else if idx < bytes.len() && (bytes[idx].is_ascii_alphabetic() || bytes[idx] == '_') {
        let mut s = String::new();
        while idx < bytes.len() && is_valid_var_char(bytes[idx]) { s.push(bytes[idx]); idx += 1; }
        name = s;
    } else if idx < bytes.len() && matches!(bytes[idx], '@' | '*' | '?' | '#' | '$' | '!' | '-') {
        name = bytes[idx].to_string();
        idx += 1;
    } else {
        // no variable name; treat as literal-ish
        return Ok(vec![format!("${{{inner}}}")]);
    }
    let mut subscript: Option<String> = None;
    if idx < bytes.len() && bytes[idx] == '[' {
        idx += 1;
        let mut sub = String::new();
        while idx < bytes.len() && bytes[idx] != ']' { sub.push(bytes[idx]); idx += 1; }
        if idx < bytes.len() && bytes[idx] == ']' { idx += 1; }
        subscript = Some(sub);
    }
    let op: String = bytes[idx..].iter().collect();

    // Resolve base value(s)
    let is_array_all = matches!(subscript.as_deref(), Some("@") | Some("*"));
    let mut values: Vec<String> = Vec::new();
    let mut was_set = true;
    if let Some(sub) = &subscript {
        if is_array_all {
            let keys = (ex.array_keys)(&name);
            if sub == "@" {
                // empty array yields no words
                for k in keys {
                    if let Some(v) = (ex.get_array_elem)(&name, &k) { values.push(v); }
                }
                was_set = !values.is_empty();
            } else {
                let v = if keys.is_empty() { Vec::new() } else {
                    let mut vals = Vec::new();
                    for k in &keys {
                        if let Some(v) = (ex.get_array_elem)(&name, k) { vals.push(v); }
                    }
                    vals
                };
                let ifs = (ex.get_var)("IFS").unwrap_or_else(|| " \t\n".into());
                let sep = ifs.chars().next().unwrap_or(' ').to_string();
                values.push(v.join(&sep));
                was_set = !values.is_empty();
            }
        } else {
            let key = (ex.expand_word)(sub);
            if keys_op {
                values.push(key);
            } else {
                match (ex.get_array_elem)(&name, &key) {
                    Some(v) => { values.push(v); was_set = true; }
                    None => { values.push(String::new()); was_set = false; }
                }
            }
        }
    } else {
        match name.as_str() {
            "@" | "*" => {
                let v = ex.rt.vars.borrow();
                let pos = v.positional.clone();
                if name == "@" {
                    values = pos;
                } else {
                    let ifs = (ex.get_var)("IFS").unwrap_or_else(|| " \t\n".into());
                    let sep = ifs.chars().next().unwrap_or(' ').to_string();
                    values.push(pos.join(&sep));
                }
                was_set = !values.is_empty();
            }
            _ => {
                if keys_op {
                    let keys = (ex.array_keys)(&name);
                    values = keys;
                    was_set = !values.is_empty();
                } else if length_op {
                    // `${#var}` length; `${#@}` positional count handled above via $#
                    if is_array_all {
                        values.push((ex.array_keys)(&name).len().to_string());
                    } else {
                        let v = (ex.get_var)(&name).unwrap_or_default();
                        values.push(v.chars().count().to_string());
                    }
                    was_set = true;
                } else {
                    match (ex.get_var)(&name) {
                        Some(v) => { values.push(v); was_set = true; }
                        None => { values.push(String::new()); was_set = false; }
                    }
                }
            }
        }
    }

    if length_op && subscript.is_none() {
        return Ok(values);
    }

    // Apply operators
    let mut result: Vec<String> = if op.is_empty() {
        values
    } else if let Some(r) = op.strip_prefix(":-") {
        let alt = (ex.expand_word)(r);
        if !was_set || values.iter().all(|v| v.is_empty()) { vec![alt] } else { values }
    } else if let Some(r) = op.strip_prefix('-') {
        let alt = (ex.expand_word)(r);
        if !was_set { vec![alt] } else { values }
    } else if let Some(r) = op.strip_prefix(":=") {
        let alt = (ex.expand_word)(r);
        if !was_set || values.iter().all(|v| v.is_empty()) {
            ex.rt.set_var(&name, alt.clone());
            vec![alt]
        } else { values }
    } else if let Some(r) = op.strip_prefix('=') {
        let alt = (ex.expand_word)(r);
        if !was_set { ex.rt.set_var(&name, alt.clone()); vec![alt] } else { values }
    } else if let Some(r) = op.strip_prefix(":+") {
        let alt = (ex.expand_word)(r);
        if was_set && !values.iter().all(|v| v.is_empty()) { vec![alt] } else { vec![String::new()] }
    } else if let Some(r) = op.strip_prefix('+') {
        let alt = (ex.expand_word)(r);
        if was_set { vec![alt] } else { vec![String::new()] }
    } else if let Some(r) = op.strip_prefix("##") {
        let pat = (ex.expand_word)(r);
        values.into_iter().map(|v| strip_prefix_glob(&v, &pat, true)).collect()
    } else if let Some(r) = op.strip_prefix('#') {
        let pat = (ex.expand_word)(r);
        values.into_iter().map(|v| strip_prefix_glob(&v, &pat, false)).collect()
    } else if let Some(r) = op.strip_prefix("%%") {
        let pat = (ex.expand_word)(r);
        values.into_iter().map(|v| strip_suffix_glob(&v, &pat, true)).collect()
    } else if let Some(r) = op.strip_prefix('%') {
        let pat = (ex.expand_word)(r);
        values.into_iter().map(|v| strip_suffix_glob(&v, &pat, false)).collect()
    } else if let Some(r) = op.strip_prefix("//") {
        let (pat, rep) = split_replace(r, ex);
        values.into_iter().map(|v| replace_glob_all(&v, &pat, &rep, true)).collect()
    } else if let Some(r) = op.strip_prefix('/') {
        let (pat, rep) = split_replace(r, ex);
        values.into_iter().map(|v| replace_glob_all(&v, &pat, &rep, false)).collect()
    } else if op == "^^" {
        values.into_iter().map(|v| v.to_uppercase()).collect()
    } else if op == ",," {
        values.into_iter().map(|v| v.to_lowercase()).collect()
    } else if op == "^" {
        values.into_iter().map(|v| {
            let mut cs = v.chars();
            match cs.next() {
                Some(c) => c.to_uppercase().collect::<String>() + cs.as_str(),
                None => v,
            }
        }).collect()
    } else if op == "," {
        values.into_iter().map(|v| {
            let mut cs = v.chars();
            match cs.next() {
                Some(c) => c.to_lowercase().collect::<String>() + cs.as_str(),
                None => v,
            }
        }).collect()
    } else if let Some(r) = op.strip_prefix(':') {
        // substring ${var:offset[:length]} — careful with spaces like `: -1`
        let parts: Vec<String> = split_colon_sub(r, ex);
        let offset: i64 = parts.first().map(|s| parse_arith_number(s.trim())).unwrap_or(0);
        let length: Option<i64> = parts.get(1).map(|s| parse_arith_number(s.trim()));
        values.into_iter().map(|v| {
            let chars: Vec<char> = v.chars().collect();
            let len = chars.len() as i64;
            let start = if offset < 0 { (len + offset).max(0) } else { offset.min(len) } as usize;
            let count = match length {
                Some(l) if l < 0 => ((len - start as i64) + l).max(0) as usize,
                Some(l) => l as usize,
                None => usize::MAX,
            };
            chars[start..(start + count).min(chars.len())].iter().collect()
        }).collect()
    } else if op == "@Q" {
        values.into_iter().map(|v| format!("'{}'", v.replace('\'', "'\\''"))).collect()
    } else if let Some(r) = op.strip_prefix('@') {
        let _ = r;
        values
    } else {
        // Unknown operator: preserve value
        values
    };

    if !ex.quoted && subscript.is_none() && name == "*" {
        // unquoted $* split by IFS
        let ifs = (ex.get_var)("IFS").unwrap_or_else(|| " \t\n".into());
        result = split_ifs(&result.join(""), &ifs);
    }
    Ok(result)
}

fn split_colon_sub(r: &str, ex: &mut ParamExpander<'_>) -> Vec<String> {
    // Expand arithmetic expressions on each side of the top-level colon.
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for c in r.chars() {
        if c == '(' { depth += 1; }
        if c == ')' { depth -= 1; }
        if c == ':' && depth == 0 {
            parts.push(cur.clone());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    // Evaluate variables / arithmetic in each piece.
    parts.into_iter().map(|p| {
        let mut out = String::new();
        let cs: Vec<char> = p.chars().collect();
        let mut i = 0;
        while i < cs.len() {
            if cs[i] == '$' && i + 1 < cs.len() && (cs[i + 1].is_ascii_alphabetic() || cs[i + 1] == '_') {
                i += 1;
                let mut n = String::new();
                while i < cs.len() && is_valid_var_char(cs[i]) { n.push(cs[i]); i += 1; }
                out.push_str(&(ex.get_var)(&n).unwrap_or_default());
            } else { out.push(cs[i]); i += 1; }
        }
        if let Ok(v) = (ex.arith)(out.trim()) { v.to_string() } else { out }
    }).collect()
}

fn split_replace(r: &str, ex: &mut ParamExpander<'_>) -> (String, String) {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for c in r.chars() {
        if c == '(' { depth += 1; }
        if c == ')' { depth -= 1; }
        if c == '/' && depth == 0 {
            parts.push(cur.clone());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    parts.push(cur);
    let pat = parts.first().cloned().unwrap_or_default();
    let rep = parts.get(1).cloned().unwrap_or_default();
    ((ex.expand_word)(&pat), (ex.expand_word)(&rep))
}

fn strip_prefix_glob(v: &str, pat: &str, longest: bool) -> String {
    let cs: Vec<char> = v.chars().collect();
    let mut positions: Vec<usize> = (0..=cs.len()).collect();
    if longest { positions.reverse(); }
    for pos in positions {
        let prefix: String = cs[..pos].iter().collect();
        if glob_match(pat, &prefix) {
            return cs[pos..].iter().collect();
        }
    }
    v.to_string()
}

fn strip_suffix_glob(v: &str, pat: &str, longest: bool) -> String {
    let cs: Vec<char> = v.chars().collect();
    let mut positions: Vec<usize> = (0..=cs.len()).collect();
    if !longest { positions.reverse(); }
    for pos in positions {
        let suffix: String = cs[pos..].iter().collect();
        if glob_match(pat, &suffix) {
            return cs[..pos].iter().collect();
        }
    }
    v.to_string()
}

fn replace_glob_all(v: &str, pat: &str, rep: &str, all: bool) -> String {
    if pat.is_empty() { return v.to_string(); }
    let cs: Vec<char> = v.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut replaced = false;
    while i <= cs.len() {
        if replaced && !all {
            out.extend(&cs[i..]);
            return out;
        }
        let mut matched = None;
        // leftmost-longest
        for end in (i + 1..=cs.len()).rev() {
            let piece: String = cs[i..end].iter().collect();
            if glob_match(pat, &piece) {
                matched = Some(end);
                break;
            }
        }
        if let Some(end) = matched {
            out.push_str(rep);
            i = end;
            replaced = true;
            if i == cs.len() { break; }
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

pub fn split_ifs(s: &str, ifs: &str) -> Vec<String> {
    if ifs.is_empty() { return vec![s.to_string()]; }
    let is_ws = |c: char| (ifs.contains(' ') && c == ' ') || (ifs.contains('\t') && c == '\t') || (ifs.contains('\n') && c == '\n');
    let is_sep = |c: char| is_ws(c) || ifs.contains(c);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_field = false;
    let mut i = 0;
    let cs: Vec<char> = s.chars().collect();
    while i < cs.len() {
        let c = cs[i];
        if !is_sep(c) {
            cur.push(c);
            in_field = true;
            i += 1;
        } else if is_ws(c) {
            // whitespace delimiter: trim and split
            if in_field {
                out.push(std::mem::take(&mut cur));
                in_field = false;
            }
            i += 1;
        } else {
            // non-whitespace delimiter: each occurrence delimits a field
            out.push(std::mem::take(&mut cur));
            in_field = false;
            i += 1;
            // skip following whitespace
            while i < cs.len() && is_ws(cs[i]) { i += 1; }
        }
    }
    if in_field {
        out.push(cur);
    }
    out
}

pub fn is_ident(s: &str) -> bool { is_name(s) }
