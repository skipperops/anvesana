//! Built-in functions and variables.
//!
//! `sub`, `gsub` and `split` are handled before arguments are evaluated,
//! because they have to write back into a variable, a field, or a named array
//! and so need the argument expressions themselves rather than their values.

use crate::ast::Expr;
use crate::error::Error;
use crate::fields::{split, FieldSep};
use crate::format::sprintf;
use crate::interp::{Bail, Ctl, Engine};
use crate::regex::Regex;
use crate::value::{parse_awk_number, ArrayKey, Value};
use std::rc::Rc;
use std::sync::Arc;

/// How many arguments a builtin takes, or a range.
fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "length" => (0, 1),
        "substr" => (2, 3),
        "index" => (2, 2),
        "sub" | "gsub" => (2, 3),
        "match" => (2, 2),
        "split" => (2, 3),
        "sprintf" => (1, usize::MAX),
        "tolower" | "toupper" => (1, 1),
        "sin" | "cos" | "atan" | "exp" | "log" | "sqrt" | "int" | "rand" | "srand" => (0, 1),
        "atan2" | "fmod" => (2, 2),
        "system" => (0, 1),
        "close" | "fflush" => (0, 1),
        "gensub" => (3, 4),
        "strftime" => (1, 3),
        "systime" | "mktime" | "strtonum" | "typeof" => (0, 2),
        "and" | "or" => (2, usize::MAX),
        "xor" => (2, 2),
        "compl" => (1, 1),
        "lshift" | "rshift" => (2, 2),
        _ => return None,
    })
}

impl Engine {
    /// Call a built-in that operates purely on values. Returns `None` if
    /// `name` is not a builtin, so the caller can fall through to user code.
    pub(crate) fn builtin(&mut self, name: &str, args: &[Value]) -> Ctl<Option<Value>> {
        if arity(name).is_none() {
            return Ok(None);
        }
        let (lo, hi) = arity(name).unwrap();
        if args.len() < lo || args.len() > hi {
            return Err(Error::runtime(format!(
                "{name} called with {} argument{}",
                args.len(),
                if args.len() == 1 { "" } else { "s" }
            ))
            .into());
        }
        let convfmt = self.convfmt();
        let s = |v: &Value| v.to_str(&convfmt).to_string();
        let n = |v: &Value| v.to_num();

        let out = match name {
            "length" => {
                // length(array) is a common extension; the argument arrives as
                // the array's name when the caller wrote `length(a)`.
                match args.first() {
                    None => Value::Num(self.rec.line.chars().count() as f64),
                    Some(v) => match &v {
                        Value::Str(name) if self.is_array(name) => {
                            Value::Num(self.arrays.get(&**name).map_or(0, |a| a.len()) as f64)
                        }
                        other => {
                            // The numeric argument uses its string form, so
                            // length(12345) is 5.
                            Value::Num(other.to_str(&convfmt).chars().count() as f64)
                        }
                    },
                }
            }
            "substr" => {
                let text = s(&args[0]);
                let start = args[1].to_num().trunc();
                // awk rounds the start and clamps rather than erroring.
                let from = start.max(1.0).min(text.chars().count() as f64 + 1.0) as usize;
                let begin = char_offset(&text, from - 1);
                let end_byte = match args.get(2) {
                    Some(v) => {
                        let len = v.to_num().trunc();
                        if len < 0.0 {
                            begin
                        } else {
                            char_offset(&text, from - 1 + len as usize)
                        }
                    }
                    None => text.len(),
                };
                let end_byte = end_byte.max(begin).min(text.len());
                Value::str(&text[begin..end_byte])
            }
            "index" => {
                let hay = s(&args[0]);
                let needle = s(&args[1]);
                Value::Num(match hay.find(&needle) {
                    Some(b) => hay[..b].chars().count() as f64 + 1.0,
                    None => 0.0,
                })
            }
            "match" => {
                let text = s(&args[0]);
                let pat = s(&args[1]);
                let re = self.regex(&pat)?;
                match re.find(&text, 0) {
                    Some(m) => {
                        let rs = text[..m.start].chars().count() as f64 + 1.0;
                        let rl = text[m.start..m.end].chars().count() as f64;
                        self.globals.insert(Rc::from("RSTART"), Value::Num(rs));
                        self.globals.insert(Rc::from("RLENGTH"), Value::Num(rl));
                        Value::Num(rs)
                    }
                    None => {
                        self.globals.insert(Rc::from("RSTART"), Value::Num(0.0));
                        self.globals.insert(Rc::from("RLENGTH"), Value::Num(-1.0));
                        Value::Num(0.0)
                    }
                }
            }
            "sprintf" => {
                let fmt = s(&args[0]);
                Value::str(sprintf(&fmt, &args[1..], &convfmt)?)
            }
            "tolower" => Value::str(s(&args[0]).to_lowercase()),
            "toupper" => Value::str(s(&args[0]).to_uppercase()),
            "sin" => Value::Num(n(&args[0]).sin()),
            "cos" => Value::Num(n(&args[0]).cos()),
            "atan" => Value::Num(n(&args[0]).atan()),
            "atan2" => Value::Num(n(&args[0]).atan2(n(&args[1]))),
            "exp" => Value::Num(n(&args[0]).exp()),
            "log" => Value::Num(n(&args[0]).ln()),
            "sqrt" => Value::Num(n(&args[0]).sqrt()),
            "int" => Value::Num(n(&args[0]).trunc()),
            "fmod" => Value::Num(n(&args[0]) % n(&args[1])),
            "rand" => Value::Num(self.next_rand()),
            "srand" => {
                let old = self.rng;
                self.rng = match args.first() {
                    Some(v) => v.to_num() as u64 ^ 0x9E37_79B9_7F4A_7C15,
                    None => 0x2545_F491_4F6C_DD1D,
                };
                Value::Num((old & 0x7fff_ffff) as f64)
            }
            "system" => {
                let cmd = args.first().map_or_else(String::new, s);
                Value::Num(self.run_system(&cmd)?)
            }
            "close" => {
                if let Some(name) = args.first() {
                    let n = name.to_str(crate::value::DEFAULT_FMT).to_string();
                    self.close_stream(&n);
                }
                Value::Num(0.0)
            }
            "fflush" => Value::Num(0.0),
            "gensub" => {
                let pat = s(&args[0]);
                let repl = s(&args[1]);
                let how = s(&args[2]);
                let target = match args.get(3) {
                    Some(v) => s(v),
                    None => self.rec.line.to_string(),
                };
                let re = self.regex(&pat)?;
                Value::str(gensub(&re, &repl, &how, &target))
            }
            "strftime" => {
                let fmt = s(&args[0]);
                let ts = args.get(1).map(|v| v.to_num()).unwrap_or(1767225600.0) as i64;
                Value::str(strftime(&fmt, ts))
            }
            "systime" => Value::Num(1767225600.0),
            "mktime" => {
                let spec = s(&args[0]);
                Value::Num(mktime(&spec) as f64)
            }
            "strtonum" => {
                let t = s(&args[0]);
                Value::Num(parse_strtonum(&t))
            }
            "typeof" => {
                let name = match args.first() {
                    Some(Value::Uninit) | None => "uninitialized",
                    Some(Value::Num(_)) => "number",
                    Some(Value::Str(_)) => "string",
                    Some(Value::StrNum(..)) => "strnum",
                };
                Value::str(name)
            }
            "and" => {
                let mut acc = args[0].to_int();
                for a in &args[1..] { acc &= a.to_int(); }
                Value::Num(acc as f64)
            }
            "or" => {
                let mut acc = args[0].to_int();
                for a in &args[1..] { acc |= a.to_int(); }
                Value::Num(acc as f64)
            }
            "xor" => Value::Num((args[0].to_int() ^ args[1].to_int()) as f64),
            "compl" => Value::Num((!args[0].to_int()) as f64),
            "lshift" => Value::Num(((args[0].to_int() as u64) << (args[1].to_int() as u32 & 63)) as f64),
            "rshift" => Value::Num(((args[0].to_int() as u64) >> (args[1].to_int() as u32 & 63)) as f64),
            _ => return Ok(None),
        };
        Ok(Some(out))
    }

    /// `sub(re, repl[, target])` and `gsub(...)`.
    ///
    /// The two-argument form acts on `$0`, which is the idiomatic
    /// `{ gsub(/,/,"") }`.
    pub(crate) fn call_subst(&mut self, global: bool, args: &[Rc<Expr>]) -> Ctl<Value> {
        if args.len() < 2 || args.len() > 3 {
            return Err(Error::runtime(if global {
                "gsub called with wrong number of arguments"
            } else {
                "sub called with wrong number of arguments"
            })
            .into());
        }
        let convfmt = self.convfmt();
        let pat = self.eval(&args[0])?.to_str(&convfmt).to_string();
        let repl = self.eval(&args[1])?.to_str(&convfmt).to_string();
        let re = self.regex(&pat)?;

        let (text, had_target) = if args.len() == 3 {
            (self.eval(&args[2])?.to_str(&convfmt).to_string(), true)
        } else {
            (self.rec.line.to_string(), false)
        };

        let (result, count) = substitute(&re, &text, &repl, global);

        if count > 0 {
            if had_target {
                // Assigning through the expression keeps `$n = ...` rebuilding
                // `$0`, which the caller expects.
                self.assign_to(&args[2], Value::str(&result))?;
            } else {
                let sep = self.field_sep()?;
                self.rec.set_line(Arc::from(result.as_str()), &sep);
            }
        }
        Ok(Value::Num(count as f64))
    }

    /// `split(s, array[, fs])`. The array is named, not passed by value.
    pub(crate) fn call_split(&mut self, args: &[Rc<Expr>]) -> Ctl<Value> {
        if args.len() < 2 || args.len() > 3 {
            return Err(Error::runtime("split called with wrong number of arguments").into());
        }
        let convfmt = self.convfmt();
        let text = self.eval(&args[0])?.to_str(&convfmt).to_string();

        let arr_name = match &*args[1] {
            Expr::Var(n) => n.clone(),
            Expr::Grouping(g) => match &**g {
                Expr::Var(n) => n.clone(),
                _ => return Err(Error::runtime("split's second argument must be an array").into()),
            },
            _ => return Err(Error::runtime("split's second argument must be an array").into()),
        };

        let sep = match args.get(2) {
            Some(e) => FieldSep::parse(&self.eval(e)?.to_str(&convfmt))?,
            None => self.field_sep()?,
        };

        let mut parts = split(&text, &sep);
        // Trailing empty fields *are* produced — split("a:b:", p, ":") gives 3
        // in BWK, gawk and mawk alike. Only an empty string yields nothing.
        if text.is_empty() {
            parts.clear();
        }

        let mut out = std::collections::HashMap::new();
        // awk arrays are 1-based: `split(s, a)` fills a[1], a[2], ...
        for (i, p) in parts.iter().enumerate() {
            out.insert(ArrayKey::from_num(i as f64 + 1.0), Value::StrNum(p.clone(), parse_awk_number(p)));
        }
        let n = out.len();
        self.arrays.insert(arr_name, out);
        Ok(Value::Num(n as f64))
    }

    /// The next value from a small xorshift generator.
    pub(crate) fn next_rand(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x >> 11) as f64 / ((1u64 << 53) as f64)
    }

    /// Run a shell command, returning its exit status.
    pub(crate) fn run_system(&mut self, cmd: &str) -> Result<f64, Bail> {
        if let Some(host) = self.host.clone() {
            let (code, out, err) = host.borrow_mut().run_command(cmd, b"");
            if !out.is_empty() {
                let _ = self.sink.write_str(&String::from_utf8_lossy(&out));
            }
            if !err.is_empty() {
                host.borrow_mut().write_stderr(&err);
            }
            return Ok(code as f64);
        }
        Err(Error::new(crate::error::ErrorKind::Io, "system: no host I/O hook installed").into())
    }
}

/// Byte offset of character index `i`, clamped to the string.
fn char_offset(s: &str, i: usize) -> usize {
    match s.char_indices().nth(i) {
        Some((b, _)) => b,
        None => s.len(),
    }
}

/// Apply a replacement to `text`, expanding `&` to the matched text and `\&`
/// to a literal ampersand.
///
/// The empty-match case advances by one character. Skipping that is how a naive
/// `gsub(/x*/, "-")` spins forever.
fn substitute(re: &Regex, text: &str, repl: &str, global: bool) -> (String, usize) {
    let mut out = String::new();
    let mut pos = 0usize;
    let mut count = 0usize;

    while pos <= text.len() {
        let Some(m) = re.find(text, pos) else { break };
        out.push_str(&text[pos..m.start]);
        out.push_str(&expand(repl, &text[m.start..m.end]));
        count += 1;

        if m.end > m.start {
            pos = m.end;
        } else {
            let Some(ch) = text[m.end..].chars().next() else { break };
            out.push(ch);
            pos = m.end + ch.len_utf8();
        }
        if !global {
            break;
        }
    }
    if pos < text.len() {
        out.push_str(&text[pos..]);
    }
    (out, count)
}

/// Expand `&` and `\&` in a replacement string.
fn expand(repl: &str, matched: &str) -> String {
    let mut out = String::new();
    let mut chars = repl.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('&') => {
                    chars.next();
                    out.push('&');
                }
                _ => out.push('\\'),
            }
        } else if c == '&' {
            out.push_str(matched);
        } else {
            out.push(c);
        }
    }
    out
}

/// gawk `strtonum`: decimal, hex (0x), or leading-zero octal.
fn parse_strtonum(t: &str) -> f64 {
    let t = t.trim();
    let (sign, rest) = if let Some(r) = t.strip_prefix('-') { (-1.0, r) } else if let Some(r) = t.strip_prefix('+') { (1.0, r) } else { (1.0, t) };
    if let Some(h) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        return sign * u64::from_str_radix(h, 16).map(|n| n as f64).unwrap_or_else(|_| parse_awk_number(t));
    }
    if rest.len() > 1 && rest.starts_with('0') {
        if let Ok(n) = u64::from_str_radix(&rest[1..], 8) {
            return sign * n as f64;
        }
    }
    parse_awk_number(t)
}

/// gawk `gensub`. Supports `&` in the replacement and repeat/global selectors.
/// Backreference expansion beyond `&` is approximated (the eawk regex engine
/// does not expose capture groups).
fn gensub(re: &Regex, repl: &str, how: &str, target: &str) -> String {
    let global = how.eq_ignore_ascii_case("g");
    let which: Option<usize> = how.parse::<usize>().ok();
    let mut out = String::new();
    let mut pos = 0usize;
    let mut n = 0usize;
    while pos <= target.len() {
        let Some(m) = re.find(target, pos) else { break };
        n += 1;
        let do_replace = global || which.map(|w| w == n).unwrap_or(n == 1);
        if m.end == m.start {
            if do_replace {
                out.push_str(&expand_repl(repl, &target[m.start..m.end]));
            }
            if m.end >= target.len() { break; }
            let ch = target[m.end..].chars().next().unwrap();
            out.push(ch);
            pos = m.end + ch.len_utf8();
        } else if do_replace {
            out.push_str(&target[pos..m.start]);
            out.push_str(&expand_repl(repl, &target[m.start..m.end]));
            pos = m.end;
        } else {
            out.push_str(&target[pos..m.end]);
            pos = m.end;
        }
        if !global && which.is_none() { break; }
    }
    out.push_str(&target[pos.min(target.len())..]);
    out
}

fn expand_repl(repl: &str, matched: &str) -> String {
    let mut out = String::new();
    let mut cs = repl.chars().peekable();
    while let Some(c) = cs.next() {
        if c == '&' {
            out.push_str(matched);
        } else if c == '\\' {
            match cs.next() {
                Some('&') => out.push('&'),
                Some('\\') => out.push('\\'),
                Some(d) => { out.push('\\'); out.push(d); }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Convert a civil date (UTC) to days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn mktime(spec: &str) -> i64 {
    let nums: Vec<i64> = spec
        .split_whitespace()
        .filter_map(|p| p.parse::<i64>().ok())
        .collect();
    if nums.len() < 6 {
        return -1;
    }
    let (y, mo, d, h, mi, sec) = (nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]);
    let days = days_from_civil(y, mo, d);
    days * 86400 + h * 3600 + mi * 60 + sec
}

fn strftime(fmt: &str, ts: i64) -> String {
    let days = ts.div_euclid(86400);
    let rem = ts.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    let h = rem / 3600;
    let mi = (rem % 3600) / 60;
    let sec = rem % 60;
    let mut out = String::new();
    let mut cs = fmt.chars();
    while let Some(c) = cs.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match cs.next() {
            Some('Y') => out.push_str(&format!("{y:04}")),
            Some('y') => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            Some('m') => out.push_str(&format!("{mo:02}")),
            Some('d') => out.push_str(&format!("{d:02}")),
            Some('H') => out.push_str(&format!("{h:02}")),
            Some('M') => out.push_str(&format!("{mi:02}")),
            Some('S') => out.push_str(&format!("{sec:02}")),
            Some('s') => out.push_str(&ts.to_string()),
            Some('F') => out.push_str(&format!("{y:04}-{mo:02}-{d:02}")),
            Some('T') => out.push_str(&format!("{h:02}:{mi:02}:{sec:02}")),
            Some('%') => out.push('%'),
            Some(other) => { out.push('%'); out.push(other); }
            None => out.push('%'),
        }
    }
    out
}
