//! Shell execution engine: word expansion, builtins, control flow, pipelines.

use crate::awk;
use crate::expr::{brace_expand, eval_arith, glob_match, shell_printf, split_ifs};
use crate::runtime::{Function, OutSink, Runtime, StdinBuf};
use crate::syntax::{is_name, parse_script, Part, Redir, RedirKind, SimpleCmd, Stmt, Tok, Word};
use crate::utils::{self, UtilCtx, UtilOutput};
use regex::Regex;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::rc::Rc;
use anvesana_vfs::Vfs;

#[derive(Clone)]
pub struct Io {
    pub out: OutSink,
    pub err: OutSink,
    pub input: StdinBuf,
}

impl Io {
    pub fn new(limit: usize, input: Vec<u8>) -> Self {
        Self {
            out: OutSink::capture_simple(limit),
            err: OutSink::capture_simple(limit),
            input: StdinBuf::from_bytes(input),
        }
    }
}

pub struct ExecResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: i32,
    pub limit_hit: bool,
    pub pipeline_stats: Option<crate::stream::PipelineStats>,
}

fn emit(sink: &OutSink, data: &[u8]) -> Result<(), String> {
    let mut s = sink.clone();
    s.write_all(data).map_err(|e| e.to_string())
}

pub fn run_script(rt: &Runtime, script: &str, stdin: Vec<u8>) -> ExecResult {
    run_script_inner(rt, script, StdinBuf::from_bytes(stdin))
}

/// Run a script with a lazy reader as stdin. Streaming pipelines pull fixed-size
/// chunks from the reader without materialising the whole input in memory.
pub fn run_script_stream(rt: &Runtime, script: &str, reader: Box<dyn std::io::Read>) -> ExecResult {
    run_script_inner(rt, script, StdinBuf::from_reader(reader))
}

fn run_script_inner(rt: &Runtime, script: &str, input: StdinBuf) -> ExecResult {
    // A new command starts with a fresh cooperative-cancel flag; an interrupt
    // targets only the command that is currently executing.
    rt.cancel.store(false, std::sync::atomic::Ordering::Relaxed);
    *rt.last_pipeline_stats.borrow_mut() = None;
    if rt.script_depth.get() == 0 {
        rt.script_recursion_hit.set(false);
    }
    let _ = rt.take_nounset_error();
    let stmts = match parse_script(script) {
        Ok(s) => s,
        Err(e) => {
            return ExecResult {
                stdout: Vec::new(),
                stderr: format!("syntax error: {e}\n").into_bytes(),
                status: 2,
                limit_hit: false,
                pipeline_stats: None,
            }
        }
    };
    let io = Io {
        out: OutSink::capture_simple(rt.limits.max_output_bytes),
        err: OutSink::capture_simple(rt.limits.max_output_bytes),
        input,
    };
    let flow = exec_stmts(rt, &stmts, &io);
    let status = match flow {
        crate::syntax::Flow::Exit(n) => n,
        _ => rt.vars.borrow().last_status,
    };
    let limit_hit = rt.limit_exceeded() || io.out.overflowed() || io.err.overflowed();
    let pipeline_stats = rt.last_pipeline_stats.borrow().clone();
    ExecResult { stdout: io.out.bytes(), stderr: io.err.bytes(), status, limit_hit, pipeline_stats }
}

/// Execute script in a subshell and return stdout as text with trailing
/// newlines stripped (command substitution semantics).
pub fn cmd_sub(rt: &Runtime, script: &str) -> String {
    let sub = rt.subshell();
    let res = run_script(&sub, script, Vec::new());
    let s = String::from_utf8_lossy(&res.stdout).into_owned();
    s.trim_end_matches('\n').to_string()
}

// ---------------------------------------------------------------------------
// Word expansion
// ---------------------------------------------------------------------------

fn cmd_sub_with_input(rt: &Runtime, script: &str, input: Vec<u8>) -> String {
    let sub = rt.subshell();
    let res = run_script(&sub, script, input);
    let s = String::from_utf8_lossy(&res.stdout).into_owned();
    s.trim_end_matches('\n').to_string()
}

fn expand_arith_str(rt: &Runtime, expr: &str) -> String {
    let mut cb = |s: &str| cmd_sub(rt, s);
    match eval_arith(expr, rt, &mut cb) {
        Ok(v) => v.to_string(),
        Err(_) => "0".to_string(),
    }
}

fn find_matching(s: &str, start: usize, open: char, close: char) -> Option<usize> {
    let cs: Vec<char> = s.chars().collect();
    let mut depth = 0i32;
    let mut i = start;
    while i < cs.len() {
        let c = cs[i];
        if c == '\\' { i += 2; continue; }
        if c == open { depth += 1; }
        if c == close {
            depth -= 1;
            if depth == 0 { return Some(i); }
        }
        i += 1;
    }
    None
}

fn expand_inline(rt: &Runtime, s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < cs.len() {
        let c = cs[i];
        if c == '\\' && i + 1 < cs.len() {
            out.push(cs[i + 1]);
            i += 2;
            continue;
        }
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        if i + 1 >= cs.len() { out.push('$'); i += 1; continue; }
        let n = cs[i + 1];
        if n == '(' {
            if i + 2 < cs.len() && cs[i + 2] == '(' {
                // arithmetic
                let rest: String = cs[i + 3..].iter().collect();
                if let Some(rel) = find_matching(&rest, 0, '(', ')') {
                    // find_matching on rest where first char is '('? we stripped '(('
                    let _ = rel;
                }
                // scan for matching ))
                let mut depth = 1i32;
                let mut j = i + 3;
                let mut inner = String::new();
                while j < cs.len() {
                    if cs[j] == '(' { depth += 1; inner.push('('); }
                    else if cs[j] == ')' {
                        if depth == 1 && j + 1 < cs.len() && cs[j + 1] == ')' {
                            j += 1;
                            break;
                        }
                        depth -= 1;
                        inner.push(')');
                    } else { inner.push(cs[j]); }
                    j += 1;
                }
                out.push_str(&expand_arith_str(rt, &inner));
                i = j + 1;
                continue;
            }
            let mut depth = 1i32;
            let mut j = i + 2;
            let mut inner = String::new();
            while j < cs.len() {
                let x = cs[j];
                if x == '(' { depth += 1; inner.push(x); }
                else if x == ')' {
                    depth -= 1;
                    if depth == 0 { break; }
                    inner.push(x);
                } else if x == '\'' || x == '"' {
                    let q = x;
                    inner.push(x);
                    j += 1;
                    while j < cs.len() { inner.push(cs[j]); if cs[j] == q { break; } j += 1; }
                } else { inner.push(x); }
                j += 1;
            }
            out.push_str(&cmd_sub(rt, &inner));
            i = j + 1;
            continue;
        }
        if n == '{' {
            let mut depth = 1i32;
            let mut j = i + 2;
            let mut inner = String::new();
            while j < cs.len() {
                let x = cs[j];
                if x == '{' { depth += 1; inner.push(x); }
                else if x == '}' {
                    depth -= 1;
                    if depth == 0 { break; }
                    inner.push(x);
                } else if x == '\\' && j + 1 < cs.len() {
                    inner.push(x);
                    inner.push(cs[j + 1]);
                    j += 1;
                } else { inner.push(x); }
                j += 1;
            }
            let (vals, _) = expand_var(rt, &inner, true);
            out.push_str(&vals.join(" "));
            i = j + 1;
            continue;
        }
        if n.is_ascii_alphabetic() || n == '_' {
            let mut j = i + 1;
            let mut name = String::new();
            while j < cs.len() && (cs[j].is_ascii_alphanumeric() || cs[j] == '_') {
                name.push(cs[j]);
                j += 1;
            }
            if rt.options.borrow().nounset && !rt.var_is_set(&name) {
                rt.nounset_violation(&name);
            }
            out.push_str(&rt.get_var(&name));
            i = j;
            continue;
        }
        if n.is_ascii_digit() || matches!(n, '?' | '#' | '@' | '*' | '$' | '!' | '-') {
            let key = n.to_string();
            if n.is_ascii_digit() && n != '0' && rt.options.borrow().nounset && !rt.var_is_set(&key) {
                rt.nounset_violation(&format!("${key}"));
            }
            out.push_str(&rt.get_var(&key));
            i += 2;
            continue;
        }
        out.push('$');
        i += 1;
    }
    out
}

fn strip_glob_prefix(v: &str, pat: &str, longest: bool) -> String {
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

fn strip_glob_suffix(v: &str, pat: &str, longest: bool) -> String {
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

fn replace_glob(v: &str, pat: &str, rep: &str, all: bool) -> String {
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
        for end in (i + 1..=cs.len()).rev() {
            let piece: String = cs[i..end].iter().collect();
            if glob_match(pat, &piece) { matched = Some(end); break; }
        }
        if let Some(end) = matched {
            out.push_str(rep);
            i = end;
            replaced = true;
            if i == cs.len() { break; }
        } else if i < cs.len() {
            out.push(cs[i]);
            i += 1;
        } else {
            break;
        }
    }
    out
}

fn split_top(s: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut esc = false;
    for c in s.chars() {
        if esc { cur.push(c); esc = false; continue; }
        if c == '\\' { cur.push(c); esc = true; continue; }
        if c == '(' { depth += 1; }
        if c == ')' { depth -= 1; }
        if c == delim && depth == 0 {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

/// Expand a `${...}` body. Returns values and whether it expands to multiple
/// words (for @ array forms).
fn expand_var(rt: &Runtime, inner: &str, _quoted: bool) -> (Vec<String>, bool) {
    let mut rest = inner;
    let mut length_op = false;
    let mut keys_op = false;
    if let Some(r) = rest.strip_prefix('#') {
        if !r.is_empty() { length_op = true; rest = r; }
    } else if let Some(r) = rest.strip_prefix('!') {
        if !r.is_empty() { keys_op = true; rest = r; }
    }
    let cs: Vec<char> = rest.chars().collect();
    let mut idx = 0usize;
    let name: String;
    if idx < cs.len() && cs[idx].is_ascii_digit() {
        name = cs[idx].to_string();
        idx += 1;
    } else if idx < cs.len() && (cs[idx].is_ascii_alphabetic() || cs[idx] == '_') {
        let mut s = String::new();
        while idx < cs.len() && (cs[idx].is_ascii_alphanumeric() || cs[idx] == '_') {
            s.push(cs[idx]);
            idx += 1;
        }
        name = s;
    } else if idx < cs.len() && matches!(cs[idx], '@' | '*' | '?' | '#' | '$' | '!' | '-') {
        name = cs[idx].to_string();
        idx += 1;
    } else {
        return (vec![format!("${{{inner}}}")], false);
    }
    let mut subscript: Option<String> = None;
    if idx < cs.len() && cs[idx] == '[' {
        idx += 1;
        let mut sub = String::new();
        let mut depth = 1i32;
        while idx < cs.len() {
            let c = cs[idx];
            if c == '[' { depth += 1; sub.push(c); }
            else if c == ']' {
                depth -= 1;
                if depth == 0 { idx += 1; break; }
                sub.push(c);
            } else { sub.push(c); }
            idx += 1;
        }
        subscript = Some(sub);
    }
    let op: String = cs[idx..].iter().collect();

    let is_at = matches!(subscript.as_deref(), Some("@"));
    let is_star = matches!(subscript.as_deref(), Some("*"));
    if length_op && (is_at || is_star) {
        if rt.options.borrow().nounset && !rt.var_is_set(&name) {
            rt.nounset_violation(&name);
            return (Vec::new(), false);
        }
        return (vec![rt.array_keys(&name).len().to_string()], false);
    }
    if keys_op && (is_at || is_star) {
        return (rt.array_keys(&name), true);
    }
    let mut values: Vec<String> = Vec::new();
    let mut was_set = true;
    let mut multi = false;

    if let Some(sub) = &subscript {
        if is_at {
            multi = true;
            let keys = rt.array_keys(&name);
            for k in keys {
                if let Some(v) = rt.array_get(&name, &k) { values.push(v); }
            }
            was_set = !values.is_empty();
        } else if is_star {
            let keys = rt.array_keys(&name);
            let vals: Vec<String> = keys.iter().filter_map(|k| rt.array_get(&name, k)).collect();
            let ifs = rt.get_var("IFS");
            let sep = ifs.chars().next().unwrap_or(' ');
            values.push(vals.join(&sep.to_string()));
            was_set = !values.is_empty();
        } else {
            let key = expand_inline(rt, sub);
            if keys_op {
                values.push(key);
                was_set = true;
            } else {
                match rt.array_get(&name, &key) {
                    Some(v) => { values.push(v); was_set = true; }
                    None => { values.push(String::new()); was_set = false; }
                }
            }
        }
    } else {
        match name.as_str() {
            "@" | "*" => {
                let pos = rt.vars.borrow().positional.clone();
                if name == "@" {
                    multi = true;
                    values = pos;
                    was_set = !values.is_empty();
                } else {
                    let ifs = rt.get_var("IFS");
                    let sep = ifs.chars().next().unwrap_or(' ');
                    values.push(pos.join(&sep.to_string()));
                    was_set = !values.is_empty();
                }
            }
            _ => {
                if keys_op {
                    values = rt.array_keys(&name);
                    multi = true;
                    was_set = !values.is_empty();
                } else if length_op {
                    if is_at || is_star {
                        values.push(rt.array_keys(&name).len().to_string());
                        was_set = rt.var_is_set(&name);
                    } else if let Some(sub) = &subscript {
                        let key = expand_inline(rt, sub);
                        match rt.array_get(&name, &key) {
                            Some(v) => { values.push(v.chars().count().to_string()); was_set = true; }
                            None => { values.push("0".to_string()); was_set = false; }
                        }
                    } else {
                        let v = rt.get_var(&name);
                        values.push(v.chars().count().to_string());
                        was_set = rt.var_is_set(&name);
                    }
                } else {
                    match rt.get_var(&name) {
                        v if rt.var_is_set(&name) => { values.push(v); was_set = true; }
                        _ => { values.push(String::new()); was_set = false; }
                    }
                }
            }
        }
    }

    let nounset_exempt = is_at || is_star || matches!(name.as_str(), "@" | "*");
    let protects_unset = op.starts_with(":-")
        || op.starts_with('-')
        || op.starts_with(":+")
        || op.starts_with('+')
        || op.starts_with(":=")
        || op.starts_with('=')
        || op.starts_with('?')
        || op.starts_with(":?");
    if rt.options.borrow().nounset && !was_set && !nounset_exempt && !protects_unset {
        let display = if let Some(sub) = &subscript {
            format!("{}[{}]", name, expand_inline(rt, sub))
        } else {
            name.clone()
        };
        rt.nounset_violation(&display);
    }

    if length_op {
        return (values, false);
    }

    let result: Vec<String>;
    if op.is_empty() {
        result = values;
    } else if let Some(r) = op.strip_prefix(":-") {
        let alt = expand_inline(rt, r);
        result = if !was_set || values.iter().all(|v| v.is_empty()) { vec![alt] } else { values };
    } else if let Some(r) = op.strip_prefix('-') {
        let alt = expand_inline(rt, r);
        result = if !was_set { vec![alt] } else { values };
    } else if let Some(r) = op.strip_prefix(":=") {
        let alt = expand_inline(rt, r);
        if !was_set || values.iter().all(|v| v.is_empty()) {
            rt.set_var(&name, alt.clone());
            result = vec![alt];
        } else { result = values; }
    } else if let Some(r) = op.strip_prefix('=') {
        let alt = expand_inline(rt, r);
        if !was_set { rt.set_var(&name, alt.clone()); result = vec![alt]; } else { result = values; }
    } else if let Some(r) = op.strip_prefix(":+") {
        let alt = expand_inline(rt, r);
        result = if was_set && !values.iter().all(|v| v.is_empty()) { vec![alt] } else { vec![String::new()] };
    } else if let Some(r) = op.strip_prefix('+') {
        let alt = expand_inline(rt, r);
        result = if was_set { vec![alt] } else { vec![String::new()] };
    } else if let Some(r) = op.strip_prefix("##") {
        let pat = expand_inline(rt, r);
        result = values.into_iter().map(|v| strip_glob_prefix(&v, &pat, true)).collect();
    } else if let Some(r) = op.strip_prefix('#') {
        let pat = expand_inline(rt, r);
        result = values.into_iter().map(|v| strip_glob_prefix(&v, &pat, false)).collect();
    } else if let Some(r) = op.strip_prefix("%%") {
        let pat = expand_inline(rt, r);
        result = values.into_iter().map(|v| strip_glob_suffix(&v, &pat, true)).collect();
    } else if let Some(r) = op.strip_prefix('%') {
        let pat = expand_inline(rt, r);
        result = values.into_iter().map(|v| strip_glob_suffix(&v, &pat, false)).collect();
    } else if let Some(r) = op.strip_prefix("//") {
        let parts = split_top(r, '/');
        let pat = expand_inline(rt, parts.get(0).map(|s| s.as_str()).unwrap_or(""));
        let rep = expand_inline(rt, parts.get(1).map(|s| s.as_str()).unwrap_or(""));
        result = values.into_iter().map(|v| replace_glob(&v, &pat, &rep, true)).collect();
    } else if let Some(r) = op.strip_prefix('/') {
        let parts = split_top(r, '/');
        let pat = expand_inline(rt, parts.get(0).map(|s| s.as_str()).unwrap_or(""));
        let rep = expand_inline(rt, parts.get(1).map(|s| s.as_str()).unwrap_or(""));
        result = values.into_iter().map(|v| replace_glob(&v, &pat, &rep, false)).collect();
    } else if op == "^^" {
        result = values.into_iter().map(|v| v.to_uppercase()).collect();
    } else if op == ",," {
        result = values.into_iter().map(|v| v.to_lowercase()).collect();
    } else if op == "^" {
        result = values.into_iter().map(|v| {
            let mut it = v.chars();
            match it.next() {
                Some(c) => c.to_uppercase().collect::<String>() + it.as_str(),
                None => v,
            }
        }).collect();
    } else if op == "," {
        result = values.into_iter().map(|v| {
            let mut it = v.chars();
            match it.next() {
                Some(c) => c.to_lowercase().collect::<String>() + it.as_str(),
                None => v,
            }
        }).collect();
    } else if let Some(r) = op.strip_prefix(':') {
        let parts = split_top(r, ':');
        let eval_idx = |p: &str| -> i64 {
            let e = expand_inline(rt, p);
            let mut cb = |s: &str| cmd_sub(rt, s);
            eval_arith(e.trim(), rt, &mut cb).unwrap_or(0)
        };
        let offset = parts.get(0).map(|p| eval_idx(p)).unwrap_or(0);
        let length = parts.get(1).map(|p| eval_idx(p));
        if is_at || is_star {
            let len = values.len() as i64;
            let start = if offset < 0 { (len + offset).max(0) } else { offset.min(len) } as usize;
            let count = match length {
                Some(l) if l < 0 => ((len - start as i64) + l).max(0) as usize,
                Some(l) => l as usize,
                None => usize::MAX,
            };
            result = values.into_iter().skip(start).take(count).collect();
        } else {
            result = values.into_iter().map(|v| {
                let chars: Vec<char> = v.chars().collect();
                let len = chars.len() as i64;
                let start = if offset < 0 { (len + offset).max(0) } else { offset.min(len) } as usize;
                let count = match length {
                    Some(l) if l < 0 => ((len - start as i64) + l).max(0) as usize,
                    Some(l) => l as usize,
                    None => usize::MAX,
                };
                chars[start..start.saturating_add(count).min(chars.len())].iter().collect()
            }).collect();
        }
    } else if op == "@Q" {
        result = values.into_iter().map(|v| format!("'{}'", v.replace('\'', "'\\''"))).collect();
    } else if let Some(_r) = op.strip_prefix('@') {
        result = values;
    } else {
        result = values;
    }
    (result, multi)
}

enum ExpPiece {
    Text(String, bool),      // text, quoted
    Multi(Vec<String>, bool), // values, quoted
}

fn expand_part(rt: &Runtime, part: &Part) -> ExpPiece {
    match part {
        Part::Lit(s, q) => ExpPiece::Text(s.clone(), *q),
        Part::Var(inner, q) => {
            let (vals, multi) = expand_var(rt, inner, *q);
            if *q && !multi && vals.len() == 1 {
                ExpPiece::Text(vals.into_iter().next().unwrap_or_default(), true)
            } else {
                ExpPiece::Multi(vals, *q)
            }
        }
        Part::CmdSub(script, q) => {
            let text = cmd_sub(rt, script);
            if *q { ExpPiece::Text(text, true) } else { ExpPiece::Multi(vec![text], false) }
        }
        Part::Arith(expr, _q) => ExpPiece::Text(expand_arith_str(rt, expr), false),
    }
}

#[derive(Clone)]
struct ExpField {
    text: String,
    /// Per-character quoting mask: true means the character was quoted and
    /// must be treated literally during pathname expansion.
    quoted: Vec<bool>,
}

impl ExpField {
    fn new() -> Self {
        Self { text: String::new(), quoted: Vec::new() }
    }
    fn push_str(&mut self, text: &str, quoted: bool) {
        self.text.push_str(text);
        self.quoted.extend(std::iter::repeat(quoted).take(text.chars().count()));
    }
    fn push_char(&mut self, ch: char, quoted: bool) {
        self.text.push(ch);
        self.quoted.push(quoted);
    }
    fn has_active_glob(&self) -> bool {
        self.text
            .chars()
            .zip(self.quoted.iter().copied())
            .any(|(c, q)| !q && matches!(c, '*' | '?' | '['))
    }
}

/// Expand a tilde prefix starting at character offset `start` in a field.
/// Only an unquoted literal `~`, `~+`, or `~-` is recognized; unsupported
/// user prefixes stay literal, matching Bash when no such user exists.
fn expand_tilde_at(rt: &Runtime, field: &ExpField, start: usize) -> Option<ExpField> {
    let chars: Vec<(char, bool)> = field
        .text
        .chars()
        .zip(field.quoted.iter().copied())
        .collect();
    if chars.get(start) != Some(&('~', false)) {
        return None;
    }
    let mut end = start + 1;
    while end < chars.len() && chars[end].0 != '/' {
        end += 1;
    }
    let prefix: String = chars[start..end].iter().map(|(c, _)| *c).collect();
    let replacement = match prefix.as_str() {
        "~" => {
            if rt.var_is_set("HOME") { Some(rt.get_var("HOME")) } else { None }
        }
        "~+" => {
            if rt.var_is_set("PWD") { Some(rt.get_var("PWD")) } else { None }
        }
        "~-" => {
            if rt.var_is_set("OLDPWD") { Some(rt.get_var("OLDPWD")) } else { None }
        }
        _ => None,
    }?;
    let mut out = ExpField::new();
    for &(c, q) in &chars[..start] {
        out.push_char(c, q);
    }
    // The replacement is not rescanned for pathname globbing.
    out.push_str(&replacement, true);
    for &(c, q) in &chars[end..] {
        out.push_char(c, q);
    }
    Some(out)
}

fn expand_tilde_text_at(rt: &Runtime, text: &str, quoted: bool, start: usize) -> Option<ExpField> {
    let mut field = ExpField::new();
    field.push_str(text, quoted);
    expand_tilde_at(rt, &field, start)
}

fn glob_chars_for_match(component: &[(char, bool)]) -> String {
    let mut pat = String::new();
    for &(c, quoted) in component {
        if quoted && matches!(c, '*' | '?' | '[' | ']' | '\\' | '@' | '!' | '+' | '(' | ')') {
            pat.push('\\');
        }
        pat.push(c);
    }
    pat
}

fn glob_join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else if prefix == "/" {
        format!("/{name}")
    } else if prefix.ends_with('/') {
        format!("{prefix}{name}")
    } else {
        format!("{prefix}/{name}")
    }
}

fn expand_glob_components(
    rt: &Runtime,
    comps: &[Vec<(char, bool)>],
    idx: usize,
    prefix: &str,
    trailing_slash: bool,
    out: &mut Vec<String>,
) {
    if idx >= comps.len() {
        if trailing_slash {
            out.push(format!("{prefix}/"));
        } else {
            out.push(prefix.to_string());
        }
        return;
    }
    let comp = &comps[idx];
    let active = comp.iter().any(|(c, q)| !q && matches!(c, '*' | '?' | '['));
    let text: String = comp.iter().map(|(c, _)| *c).collect();
    let last = idx + 1 == comps.len();
    if !active {
        let path = glob_join(prefix, &text);
        let meta = match rt.vfs.borrow().metadata(&path) {
            Ok(m) => m,
            Err(_) => return,
        };
        if last {
            if trailing_slash && meta.kind != "dir" {
                return;
            }
            expand_glob_components(rt, comps, idx + 1, &path, trailing_slash, out);
        } else if meta.kind == "dir" {
            expand_glob_components(rt, comps, idx + 1, &path, trailing_slash, out);
        }
        return;
    }

    let dir = if prefix.is_empty() { ".".to_string() } else { prefix.to_string() };
    let entries = match rt.vfs.borrow().readdir(&dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let pattern = glob_chars_for_match(comp);
    let allow_hidden = comp.first().map(|(c, _)| *c == '.').unwrap_or(false);
    for e in entries {
        if e.name == "." || e.name == ".." {
            continue;
        }
        if e.name.starts_with('.') && !allow_hidden {
            continue;
        }
        if !glob_match(&pattern, &e.name) {
            continue;
        }
        let path = glob_join(prefix, &e.name);
        if last {
            if trailing_slash && e.kind != "dir" {
                // Follow symlinks when deciding whether the operand is a directory.
                let is_dir = rt.vfs.borrow().metadata(&path).map(|m| m.kind == "dir").unwrap_or(false);
                if !is_dir {
                    continue;
                }
            }
            expand_glob_components(rt, comps, idx + 1, &path, trailing_slash, out);
        } else {
            let is_dir = rt.vfs.borrow().metadata(&path).map(|m| m.kind == "dir").unwrap_or(false);
            if is_dir {
                expand_glob_components(rt, comps, idx + 1, &path, trailing_slash, out);
            }
        }
    }
}

fn pathname_expand(rt: &Runtime, field: &ExpField) -> Vec<String> {
    if !field.has_active_glob() {
        return vec![field.text.clone()];
    }
    let chars: Vec<(char, bool)> = field
        .text
        .chars()
        .zip(field.quoted.iter().copied())
        .collect();
    let starts_abs = chars.first().map(|(c, _)| *c == '/').unwrap_or(false);
    let trailing_slash = chars.last().map(|(c, _)| *c == '/').unwrap_or(false);
    let mut comps: Vec<Vec<(char, bool)>> = Vec::new();
    let mut cur: Vec<(char, bool)> = Vec::new();
    let mut start = 0usize;
    if starts_abs {
        start = 1;
    }
    for &(c, q) in &chars[start..] {
        if c == '/' {
            comps.push(std::mem::take(&mut cur));
        } else {
            cur.push((c, q));
        }
    }
    comps.push(cur);
    if trailing_slash && comps.last().map(|c| c.is_empty()).unwrap_or(false) {
        comps.pop();
    }
    if comps.is_empty() {
        return vec![field.text.clone()];
    }
    let prefix = if starts_abs { "/" } else { "" };
    let mut out = Vec::new();
    expand_glob_components(rt, &comps, 0, prefix, trailing_slash, &mut out);
    if out.is_empty() {
        return vec![field.text.clone()];
    }
    out.sort();
    out
}

pub fn expand_word(rt: &Runtime, w: &Word) -> Vec<String> {
    if let Some((name, append)) = &w.array_target {
        let _ = (name, append);
        return Vec::new();
    }
    // Simple brace expansion for unquoted literal words.
    if w.parts.len() == 1 {
        if let Part::Lit(s, false) = &w.parts[0] {
            if s.contains('{') && (s.contains(',') || s.contains("..")) {
                let mut out = Vec::new();
                for expanded in brace_expand(s) {
                    let mut field = ExpField::new();
                    field.push_str(&expanded, false);
                    let field = expand_tilde_at(rt, &field, 0).unwrap_or(field);
                    out.extend(pathname_expand(rt, &field));
                }
                return out;
            }
        }
    }
    let mut fields: Vec<ExpField> = Vec::new();
    let mut current = ExpField::new();
    let mut active = false;
    let ifs = rt.get_var("IFS");

    let push_current = |fields: &mut Vec<ExpField>, current: &mut ExpField, active: &mut bool| {
        fields.push(std::mem::replace(current, ExpField::new()));
        *active = false;
    };

    for (part_idx, part) in w.parts.iter().enumerate() {
        if part_idx == 0 {
            if let Part::Lit(s, false) = part {
                if let Some(expanded) = expand_tilde_text_at(rt, s, false, 0) {
                    current.text.push_str(&expanded.text);
                    current.quoted.extend(expanded.quoted);
                    active = true;
                    continue;
                }
            }
        }
        match expand_part(rt, part) {
            ExpPiece::Text(text, quoted) => {
                if quoted {
                    current.push_str(&text, true);
                    active = true;
                } else if text.is_empty() {
                    // unquoted empty vanishes
                } else {
                    // literal unquoted text is eligible for pathname expansion
                    current.push_str(&text, false);
                    active = true;
                }
            }
            ExpPiece::Multi(vals, quoted) => {
                if vals.is_empty() {
                    if quoted { active = true; }
                    continue;
                }
                if quoted {
                    let n = vals.len();
                    for (i, v) in vals.into_iter().enumerate() {
                        current.push_str(&v, true);
                        active = true;
                        if i + 1 < n {
                            push_current(&mut fields, &mut current, &mut active);
                        }
                    }
                } else {
                    // unquoted: split each value on IFS, then allow globbing
                    let mut pieces: Vec<String> = Vec::new();
                    for v in vals {
                        pieces.extend(split_ifs(&v, &ifs));
                    }
                    if pieces.is_empty() {
                        // disappears
                    } else {
                        let n = pieces.len();
                        for (i, p) in pieces.into_iter().enumerate() {
                            current.push_str(&p, false);
                            active = true;
                            if i + 1 < n {
                                push_current(&mut fields, &mut current, &mut active);
                            }
                        }
                    }
                }
            }
        }
    }
    if active {
        fields.push(current);
    }
    let mut words: Vec<String> = Vec::new();
    for field in fields {
        words.extend(pathname_expand(rt, &field));
    }
    words
}

/// Expand a word without IFS splitting (assignments, case words, redirects).
fn expand_word_field(rt: &Runtime, w: &Word) -> ExpField {
    let mut field = ExpField::new();
    for (part_idx, part) in w.parts.iter().enumerate() {
        if part_idx == 0 {
            if let Part::Lit(s, false) = part {
                if let Some(expanded) = expand_tilde_text_at(rt, s, false, 0) {
                    field.text.push_str(&expanded.text);
                    field.quoted.extend(expanded.quoted);
                    continue;
                }
            }
        }
        match expand_part(rt, part) {
            ExpPiece::Text(t, q) => field.push_str(&t, q),
            ExpPiece::Multi(vals, q) => field.push_str(&vals.join(" "), q),
        }
    }
    field
}

pub fn expand_word_single(rt: &Runtime, w: &Word) -> String {
    if let Some((name, append)) = &w.array_target {
        let _ = (name, append);
        return String::new();
    }
    expand_word_field(rt, w).text
}

/// Expand a declaration/assignment word, including tilde expansion after the
/// first unquoted `=` (for example `x=~/file`).
fn expand_assignment_word(rt: &Runtime, w: &Word) -> String {
    let field = expand_word_field(rt, w);
    if let Some((idx, _)) = field
        .text
        .chars()
        .zip(field.quoted.iter().copied())
        .enumerate()
        .find(|(_, (c, q))| *c == '=' && !*q)
    {
        if let Some(expanded) = expand_tilde_at(rt, &field, idx + 1) {
            return expanded.text;
        }
    }
    field.text
}

fn expand_word_unquoted_split(rt: &Runtime, w: &Word) -> Vec<String> {
    // Used for unquoted variable expansions where the lexer put Var as a
    // part: split according to IFS.
    let ifs = rt.get_var("IFS");
    let mut out: Vec<String> = Vec::new();
    for part in &w.parts {
        match part {
            Part::Lit(s, false) => out.push(s.clone()),
            Part::Lit(s, true) => out.push(s.clone()),
            _ => {
                match expand_part(rt, part) {
                    ExpPiece::Text(t, false) => out.extend(split_ifs(&t, &ifs)),
                    ExpPiece::Text(t, true) => out.push(t),
                    ExpPiece::Multi(vals, false) => {
                        for v in vals { out.extend(split_ifs(&v, &ifs)); }
                    }
                    ExpPiece::Multi(vals, true) => out.extend(vals),
                }
            }
        }
    }
    out
}

fn expand_command_words(rt: &Runtime, words: &[Word]) -> Vec<String> {
    let mut out = Vec::new();
    for w in words {
        out.extend(expand_word(rt, w));
    }
    out
}

// ---------------------------------------------------------------------------
// Redirections
// ---------------------------------------------------------------------------

fn apply_redirs(rt: &Runtime, redirs: &[Redir], io: &Io) -> Result<(Io, Vec<OutSink>), String> {
    let mut new_io = io.clone();
    let mut files: Vec<OutSink> = Vec::new();
    for r in redirs {
        match r.kind {
            RedirKind::In => {
                let target = expand_word_single(rt, r.target.as_ref().unwrap());
                if rt.nounset_error_message().is_some() { return Err(String::new()); }
                let data = rt.vfs.borrow().read_file(&target).map_err(|e| format!("{target}: {e}"))?;
                new_io.input = StdinBuf::from_bytes(data);
            }
            RedirKind::Out | RedirKind::Append => {
                let target = expand_word_single(rt, r.target.as_ref().unwrap());
                if rt.nounset_error_message().is_some() { return Err(String::new()); }
                let append = matches!(r.kind, RedirKind::Append);
                let sink = OutSink::file(rt.vfs.clone(), &target, append, rt.limits.max_output_bytes)?;
                if r.fd == 2 { new_io.err = sink.clone(); } else { new_io.out = sink.clone(); }
                files.push(sink);
            }
            RedirKind::DupOut => {
                let target = expand_word_single(rt, r.target.as_ref().unwrap());
                if rt.nounset_error_message().is_some() { return Err(String::new()); }
                let dup = r.dup_fd.unwrap_or(-1);
                if target == "-" || dup < 0 {
                    if r.fd == 1 { new_io.out = OutSink::null(rt.limits.max_output_bytes); }
                    else { new_io.err = OutSink::null(rt.limits.max_output_bytes); }
                } else if r.fd == 2 && dup == 1 {
                    new_io.err = new_io.out.clone();
                } else if r.fd == 1 && dup == 2 {
                    new_io.out = new_io.err.clone();
                }
            }
            RedirKind::DupIn => {}
            RedirKind::HereDoc => {
                let (body, expand) = r.heredoc.clone().unwrap_or_default();
                let text = if expand { expand_inline(rt, &body) } else { body };
                if rt.nounset_error_message().is_some() { return Err(String::new()); }
                new_io.input = StdinBuf::from_bytes(text.into_bytes());
            }
            RedirKind::HereString => {
                let mut text = expand_word_single(rt, r.target.as_ref().unwrap());
                if rt.nounset_error_message().is_some() { return Err(String::new()); }
                text.push('\n');
                new_io.input = StdinBuf::from_bytes(text.into_bytes());
            }
        }
    }
    Ok((new_io, files))
}

fn flush_files(files: &[OutSink]) -> Result<(), String> {
    for s in files {
        s.flush_to_vfs()?;
    }
    Ok(())
}

fn redir_error_flow(rt: &Runtime, io: &Io, e: String) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    if let Some(msg) = rt.take_nounset_error() {
        let _ = emit(&io.err, format!("{msg}\n").as_bytes());
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    let _ = emit(&io.err, format!("{e}\n").as_bytes());
    rt.vars.borrow_mut().last_status = 1;
    Flow::Normal
}

// ---------------------------------------------------------------------------
// Statement execution
// ---------------------------------------------------------------------------

pub fn exec_stmts(rt: &Runtime, stmts: &[Stmt], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    for stmt in stmts {
        if rt.tick().is_err() {
            return Flow::Exit(124);
        }
        let flow = exec_stmt(rt, stmt, io);
        let exempt = rt.take_errexit_exempt();
        match flow {
            Flow::Normal => {
                if rt.options.borrow().errexit && !rt.errexit_is_suppressed() && !exempt {
                    let status = rt.vars.borrow().last_status;
                    if status != 0 {
                        return Flow::Exit(status);
                    }
                }
            }
            other => return other,
        }
    }
    Flow::Normal
}

/// Run a statement with errexit suppressed (used for non-final operands of
/// &&/|| and pipeline stages under Bash's errexit rules).
fn nounset_pending(rt: &Runtime) -> bool {
    rt.nounset_error_message().is_some()
}

fn exec_stmt_suppressed(rt: &Runtime, stmt: &Stmt, io: &Io) -> crate::syntax::Flow {
    let prev = rt.push_errexit_suppression();
    let flow = exec_stmt(rt, stmt, io);
    rt.set_errexit_suppression(prev);
    flow
}

fn exec_stmt(rt: &Runtime, stmt: &Stmt, io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let _ = rt.take_errexit_exempt();
    let _ = rt.take_nounset_error();
    let flow = exec_stmt_inner(rt, stmt, io);
    if let Some(msg) = rt.take_nounset_error() {
        let _ = emit(&io.err, format!("{msg}\n").as_bytes());
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    flow
}

fn exec_stmt_inner(rt: &Runtime, stmt: &Stmt, io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    match stmt {
        Stmt::Simple(cmd) => exec_simple(rt, cmd, io),
        Stmt::Pipeline { negate, stages } => {
            let flow = exec_pipeline(rt, *negate, stages, io);
            if *negate && matches!(flow, Flow::Normal) {
                rt.mark_errexit_exempt();
            }
            flow
        }
        Stmt::AndOr { first, rest } => {
            let total = rest.len();
            let mut last_executed = 0usize;
            let mut flow = exec_stmt_suppressed(rt, first, io);
            if !matches!(flow, Flow::Normal) { return flow; }
            for (i, (op, rhs)) in rest.iter().enumerate() {
                let idx = i + 1;
                let status = rt.vars.borrow().last_status;
                let run = (op == "&&" && status == 0) || (op == "||" && status != 0);
                if run {
                    let is_final = idx == total;
                    flow = if is_final {
                        exec_stmt(rt, rhs, io)
                    } else {
                        exec_stmt_suppressed(rt, rhs, io)
                    };
                    if !matches!(flow, Flow::Normal) { return flow; }
                    last_executed = idx;
                }
            }
            let status = rt.vars.borrow().last_status;
            let _ = rt.take_errexit_exempt();
            if last_executed < total && status != 0 {
                rt.mark_errexit_exempt();
            }
            Flow::Normal
        }
        Stmt::List(list) => exec_stmts(rt, list, io),
        Stmt::If { branches, else_body } => {
            for (cond, body) in branches {
                let prev = rt.push_errexit_suppression();
                let f = exec_stmts(rt, cond, io);
                rt.set_errexit_suppression(prev);
                if !matches!(f, Flow::Normal) { return f; }
                if rt.vars.borrow().last_status == 0 {
                    return exec_stmts(rt, body, io);
                }
            }
            if let Some(body) = else_body {
                return exec_stmts(rt, body, io);
            }
            rt.vars.borrow_mut().last_status = 0;
            Flow::Normal
        }
        Stmt::For { var, words, arith, body } => exec_for(rt, var, words.as_deref(), arith.as_deref(), body, io),
        Stmt::While { until, cond, body } => exec_while(rt, *until, cond, body, io),
        Stmt::Case { word, arms } => exec_case(rt, word, arms, io),
        Stmt::Group { body, subshell, redirs } => {
            let (new_io, files) = match apply_redirs(rt, redirs, io) {
                Ok(x) => x,
                Err(e) => return redir_error_flow(rt, io, e),
            };
            let flow = if *subshell {
                let sub = rt.subshell();
                let f = exec_stmts(&sub, body, &new_io);
                rt.vars.borrow_mut().last_status = sub.vars.borrow().last_status;
                match f {
                    Flow::Exit(n) => { rt.vars.borrow_mut().last_status = n; Flow::Normal }
                    Flow::Normal => Flow::Normal,
                    other => other,
                }
            } else {
                exec_stmts(rt, body, &new_io)
            };
            flush_files(&files);
            flow
        }
        Stmt::FunctionDef { name, body } => {
            rt.funcs.borrow_mut().insert(name.clone(), Function { body: body.clone() });
            rt.vars.borrow_mut().last_status = 0;
            Flow::Normal
        }
        Stmt::DoubleBracket { tokens } => {
            let ok = eval_cond(rt, tokens);
            rt.vars.borrow_mut().last_status = if ok { 0 } else { 1 };
            Flow::Normal
        }
        Stmt::ArithCmd(expr) => {
            let mut cb = |s: &str| cmd_sub(rt, s);
            match eval_arith(expr, rt, &mut cb) {
                Ok(v) => rt.vars.borrow_mut().last_status = if v != 0 { 0 } else { 1 },
                Err(e) => {
                    if !nounset_pending(rt) {
                        let _ = emit(&io.err, format!("arithmetic error: {e}\n").as_bytes());
                    }
                    rt.vars.borrow_mut().last_status = 1;
                }
            }
            Flow::Normal
        }
    }
}

fn streamable_pipeline_argvs(rt: &Runtime, stages: &[Stmt]) -> Option<Vec<Vec<String>>> {
    const STREAMABLE: &[&str] = &[
        "yes", "seq", "cat", "wc", "grep", "egrep", "fgrep", "cut", "sort", "uniq", "head", "tail",
    ];
    // First pass: syntactic eligibility only (before expansion side effects).
    for stage in stages {
        match stage {
            Stmt::Simple(cmd) => {
                if !cmd.redirs.is_empty() || cmd.words.is_empty() { return None; }
                if cmd.words.iter().any(|w| w.array_target.is_some() || is_assignment_word(w)) { return None; }
                let name = cmd.words[0].plain()?;
                if !STREAMABLE.contains(&name) { return None; }
            }
            _ => return None,
        }
    }
    let mut argvs = Vec::with_capacity(stages.len());
    for stage in stages {
        if let Stmt::Simple(cmd) = stage {
            let argv = expand_command_words(rt, &cmd.words);
            if rt.nounset_error_message().is_some() { return None; }
            if argv.is_empty() { return None; }
            argvs.push(argv);
        }
    }
    Some(argvs)
}

fn exec_pipeline(rt: &Runtime, negate: bool, stages: &[Stmt], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    // D2: bounded pull-based streaming path for eligible simple-command pipelines.
    if let Some(argvs) = streamable_pipeline_argvs(rt, stages) {
        if let Some(outcome) = crate::stream::run_streaming_pipeline(rt, &argvs, &io.input, &io.out, &io.err) {
            let mut status = *outcome.statuses.last().unwrap_or(&0);
            if rt.options.borrow().pipefail {
                if let Some(&nz) = outcome.statuses.iter().rev().find(|&&s| s != 0) {
                    status = nz;
                }
            }
            if negate { status = if status == 0 { 1 } else { 0 }; }
            rt.set_array_all("PIPESTATUS", outcome.statuses.iter().map(|s| s.to_string()).collect());
            if outcome.statuses.iter().any(|&s| s == 124) || outcome.limit_hit {
                rt.limit_hit.set(true);
            }
            rt.vars.borrow_mut().last_status = status;
            return Flow::Normal;
        }
    }
    let mut input = io.input.remaining();
    let mut last_out: Vec<u8> = Vec::new();
    let mut status = 0;
    let mut pipe_statuses: Vec<i32> = Vec::new();
    for (i, stage) in stages.iter().enumerate() {
        let sub = rt.subshell();
        if negate {
            sub.push_errexit_suppression();
        }
        let stage_io = Io {
            out: OutSink::capture_simple(rt.limits.max_output_bytes),
            err: io.err.clone(),
            input: StdinBuf::from_bytes(std::mem::take(&mut input)),
        };
        let flow = exec_stmt(&sub, stage, &stage_io);
        if stage_io.out.overflowed() || stage_io.err.overflowed() {
            rt.limit_hit.set(true);
            let _ = emit(&io.err, b"pipeline stream limit exceeded\n");
        }
        let st = match flow {
            Flow::Exit(n) => n,
            _ => sub.vars.borrow().last_status,
        };
        pipe_statuses.push(st);
        status = st;
        last_out = stage_io.out.bytes();
        if i + 1 < stages.len() {
            input = last_out.clone();
        }
    }
    if rt.options.borrow().pipefail {
        if let Some(&nz) = pipe_statuses.iter().rev().find(|&&s| s != 0) {
            status = nz;
        }
    }
    if negate {
        status = if status == 0 { 1 } else { 0 };
    }
    let _ = emit(&io.out, &last_out);
    rt.set_array_all("PIPESTATUS", pipe_statuses.iter().map(|s| s.to_string()).collect());
    if pipe_statuses.iter().any(|&s| s == 124) {
        rt.limit_hit.set(true);
    }
    rt.vars.borrow_mut().last_status = status;
    Flow::Normal
}

fn exec_for(rt: &Runtime, var: &str, words: Option<&[Word]>, arith: Option<&str>, body: &[Stmt], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    if let Some(a) = arith {
        let parts = split_top(a, ';');
        let init = parts.get(0).map(|s| s.as_str()).unwrap_or("");
        let cond = parts.get(1).map(|s| s.as_str()).unwrap_or("1");
        let step = parts.get(2).map(|s| s.as_str()).unwrap_or("");
        let eval = |e: &str| -> i64 {
            let mut cb = |s: &str| cmd_sub(rt, s);
            eval_arith(e, rt, &mut cb).unwrap_or(0)
        };
        let _ = eval(init);
        let mut guard = 0u64;
        loop {
            guard += 1;
            if guard > rt.limits.max_steps {
                rt.limit_hit.set(true);
                rt.vars.borrow_mut().last_status = 124;
                return Flow::Exit(124);
            }
            if eval(cond) == 0 { break; }
            match exec_stmts(rt, body, io) {
                Flow::Normal => {}
                Flow::Break => break,
                Flow::Continue => {}
                Flow::Return(n) => return Flow::Return(n),
                Flow::Exit(n) => return Flow::Exit(n),
            }
            let _ = eval(step);
        }
        rt.vars.borrow_mut().last_status = 0;
        return Flow::Normal;
    }
    let items: Vec<String> = match words {
        Some(ws) => expand_command_words(rt, ws),
        None => rt.positional_snapshot(),
    };
    if nounset_pending(rt) { return Flow::Exit(1); }
    let mut last = 0;
    for item in items {
        rt.set_var(var, item);
        match exec_stmts(rt, body, io) {
            Flow::Normal => { last = rt.vars.borrow().last_status; }
            Flow::Break => { last = 0; break; }
            Flow::Continue => { last = 0; rt.vars.borrow_mut().last_status = 0; }
            Flow::Return(n) => return Flow::Return(n),
            Flow::Exit(n) => return Flow::Exit(n),
        }
    }
    rt.vars.borrow_mut().last_status = last;
    Flow::Normal
}

fn exec_while(rt: &Runtime, until: bool, cond: &[Stmt], body: &[Stmt], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let mut last = 0;
    let mut guard = 0u64;
    loop {
        guard += 1;
        if guard > rt.limits.max_steps {
            rt.limit_hit.set(true);
            rt.vars.borrow_mut().last_status = 124;
            return Flow::Exit(124);
        }
        let prev = rt.push_errexit_suppression();
        let f = exec_stmts(rt, cond, io);
        rt.set_errexit_suppression(prev);
        if !matches!(f, Flow::Normal) { return f; }
        let c = rt.vars.borrow().last_status == 0;
        let ok = if until { !c } else { c };
        if !ok { break; }
        match exec_stmts(rt, body, io) {
            Flow::Normal => { last = rt.vars.borrow().last_status; }
            Flow::Break => { last = 0; break; }
            Flow::Continue => { last = 0; rt.vars.borrow_mut().last_status = 0; }
            Flow::Return(n) => return Flow::Return(n),
            Flow::Exit(n) => return Flow::Exit(n),
        }
    }
    rt.vars.borrow_mut().last_status = last;
    Flow::Normal
}

fn exec_case(rt: &Runtime, word: &Word, arms: &[(Vec<Word>, Vec<Stmt>)], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let value = expand_word_single(rt, word);
    if nounset_pending(rt) { return Flow::Exit(1); }
    for (pats, body) in arms {
        let mut matched = false;
        for p in pats {
            let pat = expand_word_single(rt, p);
            if nounset_pending(rt) { return Flow::Exit(1); }
            if glob_match(&pat, &value) || pat == value {
                matched = true;
                break;
            }
        }
        if matched {
            return exec_stmts(rt, body, io);
        }
    }
    rt.vars.borrow_mut().last_status = 0;
    Flow::Normal
}

// ---------------------------------------------------------------------------
// Simple commands and dispatch
// ---------------------------------------------------------------------------

fn split_assignment(s: &str) -> Option<(String, bool, String)> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    if i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
        i += 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') { i += 1; }
    } else {
        return None;
    }
    let mut append = false;
    if i < bytes.len() && bytes[i] == b'+' { append = true; i += 1; }
    if i < bytes.len() && bytes[i] == b'=' {
        Some((s[..i - if append { 1 } else { 0 }].to_string(), append, s[i + 1..].to_string()))
    } else {
        None
    }
}

fn array_elem_assignment(rt: &Runtime, w: &Word) -> Option<(String, String, String)> {
    if w.array_target.is_some() { return None; }
    let text = expand_word_single(rt, w);
    let lb = text.find('[')?;
    if lb == 0 { return None; }
    let name = &text[..lb];
    if !is_name(name) { return None; }
    let rest = &text[lb + 1..];
    let rb = rest.find("]=")?;
    let key = rest[..rb].to_string();
    let value = rest[rb + 2..].to_string();
    Some((name.to_string(), key, value))
}

fn is_assignment_word(w: &Word) -> bool {
    if w.array_target.is_some() { return true; }
    let raw = &w.raw;
    // name prefix
    let mut chars = raw.chars().peekable();
    let mut name = String::new();
    match chars.peek().copied() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => { name.push(c); chars.next(); }
        _ => return false,
    }
    while let Some(&c) = chars.peek() {
        if c.is_ascii_alphanumeric() || c == '_' { name.push(c); chars.next(); } else { break; }
    }
    let rest: String = chars.collect();
    rest.starts_with('=') || rest.starts_with("+=")
}

fn array_literal_values(rt: &Runtime, body: &str, assoc: bool) -> Vec<(String, String)> {
    let toks = match crate::syntax::tokenize(body) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut idx = 0usize;
    for tok in toks {
        if let Tok::Word(w) = tok {
            if assoc {
                let raw = expand_word_single(rt, &w);
                if let Some(rest) = raw.strip_prefix('[') {
                    if let Some(pos) = rest.find("]=") {
                        let key = rest[..pos].to_string();
                        let val = rest[pos + 2..].to_string();
                        out.push((key, val));
                        continue;
                    }
                }
                out.push((idx.to_string(), raw));
                idx += 1;
            } else {
                let vals = expand_word(rt, &w);
                for v in vals {
                    out.push((idx.to_string(), v));
                    idx += 1;
                }
            }
        }
    }
    out
}

fn apply_array_word(rt: &Runtime, w: &Word, assoc: bool) {
    if let Some((name, append)) = &w.array_target {
        let body = w.array_body.clone().unwrap_or_default();
        let vals = array_literal_values(rt, &body, assoc);
        if *append {
            for (k, v) in vals {
                if assoc { rt.array_set(name, &k, v); }
                else { rt.array_append(name, vec![v]); }
            }
        } else {
            let mut map = std::collections::BTreeMap::new();
            for (k, v) in vals { map.insert(k, v); }
            rt.vars.borrow_mut().arrays.insert(name.clone(), map);
        }
    }
}

fn exec_simple(rt: &Runtime, cmd: &SimpleCmd, io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let words = &cmd.words;
    if words.is_empty() {
        let (new_io, files) = match apply_redirs(rt, &cmd.redirs, io) {
            Ok(x) => x,
            Err(e) => return redir_error_flow(rt, io, e),
        };
        let flush = flush_files(&files);
        let _ = new_io;
        match flush {
            Ok(()) => rt.vars.borrow_mut().last_status = 0,
            Err(e) => {
                let _ = emit(&io.err, format!("{e}\n").as_bytes());
                rt.vars.borrow_mut().last_status = 1;
            }
        }
        return Flow::Normal;
    }

    // Special handling for declaration builtins so array literals survive.
    let first_plain = words[0].plain().map(|s| s.to_string());
    if let Some(name) = first_plain.as_deref() {
        if matches!(name, "declare" | "typeset" | "local" | "readonly" | "export") {
            let (new_io, files) = match apply_redirs(rt, &cmd.redirs, io) {
                Ok(x) => x,
                Err(e) => return redir_error_flow(rt, io, e),
            };
            let st = builtin_declare(rt, name, &words[1..], &new_io);
            let st = match flush_files(&files) {
                Ok(()) => st,
                Err(e) => { let _ = emit(&io.err, format!("{e}\n").as_bytes()); 1 }
            };
            rt.vars.borrow_mut().last_status = st;
            return Flow::Normal;
        }
    }

    // Leading assignments and command words.
    let mut idx = 0usize;
    let mut persistent_assign: Vec<(String, bool, String)> = Vec::new();
    let mut array_assign_words: Vec<&Word> = Vec::new();
    while idx < words.len() {
        let w = &words[idx];
        if w.array_target.is_some() {
            if idx + 1 < words.len() {
                // treat as temporary? array literal before command not in corpus
                array_assign_words.push(w);
                idx += 1;
                continue;
            } else {
                array_assign_words.push(w);
                idx += 1;
                break;
            }
        }
        if let Some((name, key, value)) = array_elem_assignment(rt, w) {
            rt.array_set(&name, &key, value);
            idx += 1;
            continue;
        }
        if is_assignment_word(w) {
            let expanded = expand_assignment_word(rt, w);
            if let Some((name, append, value)) = split_assignment(&expanded) {
                persistent_assign.push((name, append, value));
                idx += 1;
                continue;
            }
        }
        break;
    }
    if nounset_pending(rt) {
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    for w in array_assign_words {
        let assoc = rt.vars.borrow().arrays.get(w.array_target.as_ref().unwrap().0.as_str()).map(|_| false).unwrap_or(false);
        apply_array_word(rt, w, assoc);
    }
    if nounset_pending(rt) {
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    if idx >= words.len() {
        // Assignment-only command: apply persistently.
        for (name, append, value) in persistent_assign {
            if append {
                let old = rt.get_var(&name);
                rt.set_var(&name, format!("{old}{value}"));
            } else {
                rt.set_var(&name, value);
            }
        }
        let (_, files) = match apply_redirs(rt, &cmd.redirs, io) {
            Ok(x) => x,
            Err(e) => return redir_error_flow(rt, io, e),
        };
        match flush_files(&files) {
            Ok(()) => rt.vars.borrow_mut().last_status = 0,
            Err(e) => {
                let _ = emit(&io.err, format!("{e}\n").as_bytes());
                rt.vars.borrow_mut().last_status = 1;
            }
        }
        return Flow::Normal;
    }

    let argv = expand_command_words(rt, &words[idx..]);
    if nounset_pending(rt) {
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    if argv.is_empty() {
        rt.vars.borrow_mut().last_status = 0;
        return Flow::Normal;
    }

    let (new_io, files) = match apply_redirs(rt, &cmd.redirs, io) {
        Ok(x) => x,
        Err(e) => return redir_error_flow(rt, io, e),
    };

    // Temporary assignments for the command environment.
    let mut saved: Vec<(String, Option<String>, Option<BTreeMap<String, String>>)> = Vec::new();
    for (name, append, value) in &persistent_assign {
        let old = if rt.var_is_set(name) { Some(rt.get_var(name)) } else { None };
        let old_arr = rt.vars.borrow().arrays.get(name).cloned();
        saved.push((name.clone(), old, old_arr));
        if *append {
            let prev = rt.get_var(name);
            rt.set_var(name, format!("{prev}{value}"));
        } else {
            rt.set_var(name, value.clone());
        }
    }

    let name = argv[0].clone();
    let args = &argv[1..];
    let flow = dispatch_command(rt, &name, args, &new_io);

    for (name, old, old_arr) in saved.into_iter().rev() {
        match old {
            Some(v) => rt.set_var(&name, v),
            None => {
                rt.unset_var(&name);
                if let Some(arr) = old_arr {
                    rt.vars.borrow_mut().arrays.insert(name, arr);
                }
            }
        }
    }
    match flush_files(&files) {
        Ok(()) => flow,
        Err(e) => {
            let _ = emit(&io.err, format!("{e}\n").as_bytes());
            rt.vars.borrow_mut().last_status = 1;
            flow
        }
    }
}

#[derive(Debug, Default, Clone)]
struct ShellFlags {
    errexit: bool,
    nounset: bool,
}

struct ShellInvocation {
    command: Option<String>,
    file: Option<String>,
    arg0: String,
    positional: Vec<String>,
    flags: ShellFlags,
}

fn parse_shell_invocation(shell: &str, args: &[String]) -> Result<ShellInvocation, String> {
    let mut flags = ShellFlags::default();
    let mut i = 0usize;
    let mut command_mode = false;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            break;
        }
        if a == "-" {
            break;
        }
        if a.starts_with('-') && a.len() > 1 {
            for c in a[1..].chars() {
                match c {
                    'c' => command_mode = true,
                    'e' => flags.errexit = true,
                    'u' => flags.nounset = true,
                    'x' | 'v' | 'f' | 'n' | 's' => {}
                    _ => return Err(format!("{shell}: {a}: invalid option")),
                }
            }
            i += 1;
            if command_mode {
                break;
            }
            continue;
        }
        break;
    }
    if command_mode {
        if i >= args.len() {
            return Err(format!("{shell}: -c: option requires an argument"));
        }
        let command = args[i].clone();
        i += 1;
        let arg0 = if i < args.len() {
            let v = args[i].clone();
            i += 1;
            v
        } else {
            shell.to_string()
        };
        return Ok(ShellInvocation {
            command: Some(command),
            file: None,
            arg0,
            positional: args[i..].to_vec(),
            flags,
        });
    }
    if i < args.len() && args[i] != "-" {
        let file = args[i].clone();
        i += 1;
        return Ok(ShellInvocation {
            command: None,
            file: Some(file.clone()),
            arg0: file,
            positional: args[i..].to_vec(),
            flags,
        });
    }
    if i < args.len() && args[i] == "-" {
        i += 1;
    }
    Ok(ShellInvocation {
        command: None,
        file: None,
        arg0: shell.to_string(),
        positional: args[i..].to_vec(),
        flags,
    })
}

fn parse_shebang(script: &str) -> Result<Option<ShellFlags>, String> {
    if !script.starts_with("#!") {
        return Ok(None);
    }
    let first = script.lines().next().unwrap_or("");
    let line = first.trim_end_matches('\r');
    let rest = line[2..].trim();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() {
        return Err("unsupported interpreter: empty shebang".to_string());
    }
    let mut interp = tokens[0];
    let mut extra: Vec<&str> = tokens[1..].to_vec();
    if interp.rsplit('/').next().unwrap_or(interp) == "env" {
        let mut idx = 0usize;
        while idx < extra.len() && (extra[idx].starts_with('-') || extra[idx].contains('=')) {
            idx += 1;
        }
        if idx >= extra.len() {
            return Err(format!("unsupported interpreter '{interp}'"));
        }
        interp = extra[idx];
        idx += 1;
        extra = extra[idx..].to_vec();
    }
    let base = interp.rsplit('/').next().unwrap_or(interp);
    if !matches!(base, "sh" | "bash" | "dash") {
        return Err(format!("unsupported interpreter '{interp}'"));
    }
    let mut flags = ShellFlags::default();
    for tok in extra {
        if !tok.starts_with('-') || tok == "-" {
            continue;
        }
        for c in tok[1..].chars() {
            match c {
                'e' => flags.errexit = true,
                'u' => flags.nounset = true,
                'x' | 'v' | 'f' | 'n' | 's' => {}
                'c' => return Err(format!("unsupported shebang option '{tok}'")),
                _ => return Err(format!("unsupported shebang option '{tok}'")),
            }
        }
    }
    Ok(Some(flags))
}

/// Run a shell/script body in an isolated subshell. The engine has one
/// Bash-compatible teaching dialect; `sh`, `bash`, `dash`, `/bin/sh`, and
/// `/usr/bin/env bash` script entry points all execute in that dialect.
fn execute_script_text(
    rt: &Runtime,
    script: &str,
    arg0: String,
    positional: Vec<String>,
    flags: ShellFlags,
    io: &Io,
) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let depth = rt.script_depth.get();
    if depth >= rt.limits.max_depth {
        rt.limit_hit.set(true);
        rt.script_recursion_hit.set(true);
        let _ = emit(
            &io.err,
            format!("{arg0}: maximum script recursion depth exceeded\n").as_bytes(),
        );
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Exit(1);
    }
    rt.script_depth.set(depth + 1);
    let sub = rt.subshell();
    sub.set_arg0(arg0);
    sub.set_positional(positional);
    {
        let mut opts = sub.options.borrow_mut();
        if flags.errexit {
            opts.errexit = true;
        }
        if flags.nounset {
            opts.nounset = true;
        }
    }
    let res = run_script(&sub, script, io.input.remaining());
    rt.script_depth.set(depth);
    let _ = emit(&io.out, &res.stdout);
    let _ = emit(&io.err, &res.stderr);
    rt.vars.borrow_mut().last_status = res.status;
    if rt.script_recursion_hit.get() {
        Flow::Exit(if res.status == 0 { 1 } else { res.status })
    } else {
        Flow::Normal
    }
}

fn dispatch_shell(rt: &Runtime, shell: &str, args: &[String], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let inv = match parse_shell_invocation(shell, args) {
        Ok(inv) => inv,
        Err(msg) => {
            let _ = emit(&io.err, format!("{msg}\n").as_bytes());
            rt.vars.borrow_mut().last_status = 2;
            return Flow::Normal;
        }
    };
    if let Some(command) = inv.command {
        return execute_script_text(rt, &command, inv.arg0, inv.positional, inv.flags, io);
    }
    if let Some(path) = inv.file {
        let data = if path == "-" {
            Ok(io.input.remaining())
        } else {
            rt.vfs.borrow().read_file(&path)
        };
        match data {
            Ok(bytes) => {
                let script = String::from_utf8_lossy(&bytes).into_owned();
                return execute_script_text(rt, &script, inv.arg0, inv.positional, inv.flags, io);
            }
            Err(e) => {
                let _ = emit(&io.err, format!("{shell}: {path}: {e}\n").as_bytes());
                rt.vars.borrow_mut().last_status = if matches!(e, anvesana_vfs::VfsError::NotFound(_)) {
                    127
                } else {
                    1
                };
                return Flow::Normal;
            }
        }
    }
    let bytes = io.input.remaining();
    let script = String::from_utf8_lossy(&bytes).into_owned();
    execute_script_text(rt, &script, inv.arg0, inv.positional, inv.flags, io)
}

fn dispatch_path_command(rt: &Runtime, name: &str, args: &[String], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let meta = match rt.vfs.borrow().metadata(name) {
        Ok(m) => m,
        Err(e) => {
            let _ = emit(&io.err, format!("{name}: {e}\n").as_bytes());
            rt.vars.borrow_mut().last_status = 127;
            return Flow::Normal;
        }
    };
    if meta.kind == "dir" {
        let _ = emit(&io.err, format!("{name}: Is a directory\n").as_bytes());
        rt.vars.borrow_mut().last_status = 126;
        return Flow::Normal;
    }
    if meta.mode & 0o111 == 0 {
        let _ = emit(&io.err, format!("{name}: Permission denied\n").as_bytes());
        rt.vars.borrow_mut().last_status = 126;
        return Flow::Normal;
    }
    let data = match rt.vfs.borrow().read_file(name) {
        Ok(d) => d,
        Err(e) => {
            let _ = emit(&io.err, format!("{name}: {e}\n").as_bytes());
            rt.vars.borrow_mut().last_status = 126;
            return Flow::Normal;
        }
    };
    let script = String::from_utf8_lossy(&data).into_owned();
    match parse_shebang(&script) {
        Ok(flags) => execute_script_text(
            rt,
            &script,
            name.to_string(),
            args.to_vec(),
            flags.unwrap_or_default(),
            io,
        ),
        Err(msg) => {
            let _ = emit(&io.err, format!("{name}: {msg}\n").as_bytes());
            rt.vars.borrow_mut().last_status = 126;
            Flow::Normal
        }
    }
}

fn dispatch_command(rt: &Runtime, name: &str, args: &[String], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    // functions
    if rt.funcs.borrow().contains_key(name) {
        return call_function(rt, name, args, io);
    }
    if is_builtin(name) {
        return match exec_builtin(rt, name, args, io) {
            BuiltinResult::Status(st) => {
                rt.vars.borrow_mut().last_status = st;
                Flow::Normal
            }
            BuiltinResult::Flow(f) => {
                match &f {
                    Flow::Exit(n) | Flow::Return(n) => rt.vars.borrow_mut().last_status = *n,
                    _ => {}
                }
                f
            }
        };
    }
    if name == "awk" || name == "gawk" || name == "mawk" {
        let stdin = if awk::args_use_stdin(args, &rt.vfs) { io.input.remaining() } else { Vec::new() };
        let res = awk::run_awk(rt, args, &stdin);
        let _ = emit(&io.out, &res.stdout);
        let _ = emit(&io.err, &res.stderr);
        rt.vars.borrow_mut().last_status = res.status;
        return Flow::Normal;
    }
    if name == "sh" || name == "bash" {
        return dispatch_shell(rt, name, args, io);
    }
    if name.contains('/') {
        return dispatch_path_command(rt, name, args, io);
    }
    if utils::is_utility(name) {
        let res = run_utility_in_shell(rt, name, args, io);
        let _ = emit(&io.out, &res.stdout);
        let _ = emit(&io.err, &res.stderr);
        rt.vars.borrow_mut().last_status = res.status;
        return Flow::Normal;
    }
    let _ = emit(&io.err, format!("{name}: command not found\n").as_bytes());
    rt.vars.borrow_mut().last_status = 127;
    Flow::Normal
}

fn call_function(rt: &Runtime, name: &str, args: &[String], io: &Io) -> crate::syntax::Flow {
    use crate::syntax::Flow;
    let func = match rt.funcs.borrow().get(name).cloned() {
        Some(f) => f,
        None => return Flow::Normal,
    };
    if rt.vars.borrow().func_stack.len() >= rt.limits.max_depth {
        rt.limit_hit.set(true);
        let _ = emit(&io.err, format!("{name}: maximum function recursion depth exceeded\n").as_bytes());
        rt.vars.borrow_mut().last_status = 1;
        return Flow::Normal;
    }
    let saved_pos = rt.positional_snapshot();
    rt.set_positional(args.to_vec());
    rt.vars.borrow_mut().locals.push(HashMap::new());
    rt.vars.borrow_mut().func_stack.push(name.to_string());
    let flow = exec_stmts(rt, &func.body, io);
    rt.vars.borrow_mut().locals.pop();
    rt.vars.borrow_mut().func_stack.pop();
    rt.set_positional(saved_pos);
    match flow {
        Flow::Return(n) => {
            rt.vars.borrow_mut().last_status = n;
            Flow::Normal
        }
        Flow::Normal => Flow::Normal,
        other => other,
    }
}

pub fn run_utility_in_shell(rt: &Runtime, name: &str, args: &[String], io: &Io) -> UtilOutput {
    let stdin = io.input.remaining();
    let env = rt.env.borrow().clone();
    let rt_for_exec = rt.clone();
    let mut ctx = UtilCtx {
        vfs: rt.vfs.clone(),
        env: &env,
        stdin,
        exec: &mut move |cmd: &[String], input: &[u8]| {
            let res = exec_argv_capture(&rt_for_exec, cmd, input.to_vec());
            (res.status, res.stdout, res.stderr)
        },
        stdout_out: Vec::new(),
        stderr_out: Vec::new(),
    };
    let mut res = utils::run_utility(name, args, &mut ctx);
    if !ctx.stdout_out.is_empty() {
        res.stdout.extend_from_slice(&ctx.stdout_out);
    }
    if !ctx.stderr_out.is_empty() {
        res.stderr.extend_from_slice(&ctx.stderr_out);
    }
    res
}

pub fn exec_argv_capture(rt: &Runtime, argv: &[String], stdin: Vec<u8>) -> UtilOutput {
    if argv.is_empty() { return UtilOutput::default(); }
    let io = Io {
        out: OutSink::capture_simple(rt.limits.max_output_bytes),
        err: OutSink::capture_simple(rt.limits.max_output_bytes),
        input: StdinBuf::from_bytes(stdin),
    };
    let name = &argv[0];
    let args = &argv[1..];
    let sub = rt.subshell();
    let flow = if is_builtin(name) {
        match exec_builtin(&sub, name, args, &io) {
            BuiltinResult::Status(st) => {
                sub.vars.borrow_mut().last_status = st;
                crate::syntax::Flow::Normal
            }
            BuiltinResult::Flow(f) => f,
        }
    } else if name == "sh" || name == "bash" {
        dispatch_shell(&sub, name, args, &io)
    } else if name.contains('/') {
        dispatch_path_command(&sub, name, args, &io)
    } else if utils::is_utility(name) {
        let res = run_utility_in_shell(&sub, name, args, &io);
        let _ = emit(&io.out, &res.stdout);
        let _ = emit(&io.err, &res.stderr);
        crate::syntax::Flow::Normal
    } else {
        let _ = emit(&io.err, format!("{name}: command not found\n").as_bytes());
        crate::syntax::Flow::Normal
    };
    let status = match flow {
        crate::syntax::Flow::Exit(n) => n,
        _ => sub.vars.borrow().last_status,
    };
    UtilOutput { stdout: io.out.bytes(), stderr: io.err.bytes(), status }
}

// ---------------------------------------------------------------------------
// Builtins
// ---------------------------------------------------------------------------

enum BuiltinResult {
    Status(i32),
    Flow(crate::syntax::Flow),
}

fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "printf" | "echo" | "test" | "[" | "true" | "false" | ":" | "cd" | "pwd" | "read"
            | "set" | "unset" | "export" | "readonly" | "local" | "declare" | "typeset"
            | "shift" | "eval" | "exit" | "return" | "break" | "continue" | "command"
            | "shopt" | "source" | "." | "let" | "umask" | "type" | "hash" | "alias"
    )
}

fn exec_builtin(rt: &Runtime, name: &str, args: &[String], io: &Io) -> BuiltinResult {
    use crate::syntax::Flow;
    match name {
        "true" | ":" => BuiltinResult::Status(0),
        "hash" => {
            let mut end_opts = false;
            for a in args {
                if !end_opts && a == "--" { end_opts = true; continue; }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    for c in a[1..].chars() {
                        match c {
                            'r' => {}
                            _ => {
                                let _ = emit(&io.err, format!("hash: -{c}: invalid option\n").as_bytes());
                                return BuiltinResult::Status(2);
                            }
                        }
                    }
                }
            }
            BuiltinResult::Status(0)
        }
        "alias" => {
            let mut end_opts = false;
            for a in args {
                if !end_opts && a == "--" { end_opts = true; continue; }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    for c in a[1..].chars() {
                        match c {
                            'p' => {}
                            _ => {
                                let _ = emit(&io.err, format!("alias: -{c}: invalid option\n").as_bytes());
                                return BuiltinResult::Status(2);
                            }
                        }
                    }
                }
            }
            BuiltinResult::Status(0)
        }
        "umask" => BuiltinResult::Status(builtin_umask(rt, args, io)),
        "false" => BuiltinResult::Status(1),
        "pwd" => {
            let mut end_opts = false;
            for a in args {
                if !end_opts && a == "--" {
                    end_opts = true;
                    continue;
                }
                if !end_opts && (a == "-L" || a == "-P") {
                    continue;
                }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    let ch = a[1..].chars().next().unwrap_or('-');
                    let _ = emit(&io.err, format!("pwd: invalid option -- '{ch}'\n").as_bytes());
                    return BuiltinResult::Status(2);
                }
            }
            let p = rt.vfs.borrow().cwd().to_string();
            let _ = emit(&io.out, format!("{p}\n").as_bytes());
            BuiltinResult::Status(0)
        }
        "cd" => {
            let mut i = 0usize;
            let mut end_opts = false;
            while i < args.len() {
                let a = &args[i];
                if !end_opts && a == "--" { end_opts = true; i += 1; break; }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    if a[1..].chars().all(|c| matches!(c, 'L' | 'P')) {
                        i += 1;
                        continue;
                    }
                    let _ = emit(&io.err, format!("cd: {a}: invalid option\n").as_bytes());
                    return BuiltinResult::Status(2);
                }
                break;
            }
            if args.len() > i + 1 {
                let _ = emit(&io.err, b"cd: too many arguments\n");
                return BuiltinResult::Status(2);
            }
            let target = if i >= args.len() { rt.get_var("HOME") } else { args[i].clone() };
            match rt.vfs.borrow_mut().set_cwd(&target) {
                Ok(()) => BuiltinResult::Status(0),
                Err(e) => {
                    let _ = emit(&io.err, format!("cd: {target}: {e}\n").as_bytes());
                    BuiltinResult::Status(1)
                }
            }
        }
        "printf" => BuiltinResult::Status(builtin_printf(rt, args, io)),
        "echo" => {
            let mut newline = true;
            let mut interpret = false;
            let mut i = 0usize;
            while i < args.len() {
                let a = &args[i];
                if a == "--" { break; }
                if a.starts_with('-') && a.len() > 1 && a[1..].chars().all(|c| c == 'n' || c == 'e' || c == 'E') {
                    for c in a[1..].chars() {
                        match c {
                            'n' => newline = false,
                            'e' => interpret = true,
                            'E' => interpret = false,
                            _ => {}
                        }
                    }
                    i += 1;
                } else { break; }
            }
            let rest = &args[i..];
            let mut text = rest.join(" ");
            if interpret {
                if text.contains("\\c") { newline = false; }
                text = crate::expr::decode_escapes(&text);
            }
            let mut out = text.into_bytes();
            if newline { out.push(b'\n'); }
            let _ = emit(&io.out, &out);
            BuiltinResult::Status(0)
        }
        "test" | "[" => {
            let mut slice = args;
            if name == "[" {
                if args.last().map(|s| s.as_str()) != Some("]") {
                    let _ = emit(&io.err, b"[: missing ]\n");
                    return BuiltinResult::Status(2);
                }
                slice = &args[..args.len() - 1];
            }
            let ok = test_eval(rt, slice);
            BuiltinResult::Status(if ok { 0 } else { 1 })
        }
        "read" => BuiltinResult::Status(builtin_read(rt, args, io)),
        "set" => BuiltinResult::Status(builtin_set(rt, args, io)),
        "unset" => BuiltinResult::Status(builtin_unset(rt, args, io)),
        "export" => BuiltinResult::Status(builtin_export(rt, args, io)),
        "readonly" => BuiltinResult::Status(builtin_readonly(rt, args, io)),
        "local" | "declare" | "typeset" => {
            // Convert to synthetic Word list for array support.
            let words: Vec<Word> = args.iter().map(|a| Word::lit(a.clone(), false)).collect();
            BuiltinResult::Status(builtin_declare(rt, name, &words, io))
        }
        "shift" => {
            let n: usize = match args.get(0) {
                None => 1,
                Some(raw) => match raw.parse::<usize>() {
                    Ok(n) => n,
                    Err(_) => {
                        let _ = emit(&io.err, format!("shift: {raw}: numeric argument required\n").as_bytes());
                        return BuiltinResult::Status(2);
                    }
                },
            };
            let mut v = rt.vars.borrow_mut();
            if n <= v.positional.len() {
                v.positional.drain(0..n);
                BuiltinResult::Status(0)
            } else {
                v.positional.clear();
                BuiltinResult::Status(1)
            }
        }
        "eval" => {
            let script = args.join(" ");
            match parse_script(&script) {
                Ok(stmts) => {
                    let f = exec_stmts(rt, &stmts, io);
                    match f {
                        Flow::Normal => BuiltinResult::Status(rt.vars.borrow().last_status),
                        other => BuiltinResult::Flow(other),
                    }
                }
                Err(e) => {
                    let _ = emit(&io.err, format!("eval: {e}\n").as_bytes());
                    BuiltinResult::Status(2)
                }
            }
        }
        "exit" => {
            let n: i32 = args.get(0).and_then(|s| s.parse().ok()).unwrap_or_else(|| rt.vars.borrow().last_status);
            BuiltinResult::Flow(Flow::Exit(n))
        }
        "return" => {
            let n: i32 = args.get(0).and_then(|s| s.parse().ok()).unwrap_or_else(|| rt.vars.borrow().last_status);
            BuiltinResult::Flow(Flow::Return(n))
        }
        "break" => BuiltinResult::Flow(Flow::Break),
        "continue" => BuiltinResult::Flow(Flow::Continue),
        "command" => {
            let mut i = 0usize;
            let mut end_opts = false;
            let mut describe = false;
            while i < args.len() {
                let a = &args[i];
                if !end_opts && a == "--" {
                    end_opts = true;
                    i += 1;
                    break;
                }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    for c in a[1..].chars() {
                        match c {
                            'p' => {}
                            'v' | 'V' => describe = true,
                            _ => {
                                let _ = emit(&io.err, format!("command: invalid option -- '{c}'\n").as_bytes());
                                return BuiltinResult::Status(2);
                            }
                        }
                    }
                    i += 1;
                    continue;
                }
                break;
            }
            if describe {
                let mut st = 0;
                for a in &args[i..] {
                    let known = rt.funcs.borrow().contains_key(a) || is_builtin(a) || utils::is_utility(a);
                    if known {
                        let _ = emit(&io.out, format!("{a}\n").as_bytes());
                    } else {
                        st = 1;
                    }
                }
                return BuiltinResult::Status(st);
            }
            if i >= args.len() { return BuiltinResult::Status(0); }
            let flow = dispatch_command(rt, &args[i], &args[i + 1..], io);
            match flow {
                Flow::Normal => BuiltinResult::Status(rt.vars.borrow().last_status),
                other => BuiltinResult::Flow(other),
            }
        }
        "shopt" => {
            let mut setting = false;
            let mut unsetting = false;
            let mut quiet = false;
            let mut printable = false;
            let mut i = 0usize;
            let mut end_opts = false;
            while i < args.len() {
                let a = &args[i];
                if !end_opts && a == "--" { end_opts = true; i += 1; break; }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    for c in a[1..].chars() {
                        match c {
                            's' => setting = true,
                            'u' => unsetting = true,
                            'q' => quiet = true,
                            'p' => printable = true,
                            _ => {
                                let _ = emit(&io.err, format!("shopt: invalid option -- '{c}'\n").as_bytes());
                                return BuiltinResult::Status(2);
                            }
                        }
                    }
                    i += 1;
                    continue;
                }
                break;
            }
            let names = &args[i..];
            if names.is_empty() {
                let on = rt.options.borrow().extglob;
                if quiet { return BuiltinResult::Status(if on { 0 } else { 1 }); }
                if printable {
                    let _ = emit(&io.out, format!("shopt {} extglob\n", if on { "-s" } else { "-u" }).as_bytes());
                } else if !setting && !unsetting {
                    let _ = emit(&io.out, format!("extglob\t{}\n", if on { "on" } else { "off" }).as_bytes());
                }
                return BuiltinResult::Status(0);
            }
            let mut status = 0;
            for name in names {
                if name != "extglob" {
                    let _ = emit(&io.err, format!("shopt: {name}: invalid shell option name\n").as_bytes());
                    status = 1;
                    continue;
                }
                if setting { rt.options.borrow_mut().extglob = true; }
                if unsetting { rt.options.borrow_mut().extglob = false; }
                if !setting && !unsetting {
                    let on = rt.options.borrow().extglob;
                    if quiet {
                        if !on { status = 1; }
                    } else if printable {
                        let _ = emit(&io.out, format!("shopt {} extglob\n", if on { "-s" } else { "-u" }).as_bytes());
                    } else {
                        let _ = emit(&io.out, format!("extglob\t{}\n", if on { "on" } else { "off" }).as_bytes());
                    }
                } else if quiet {
                    // `shopt -q -s name` reports the resulting state.
                    let on = rt.options.borrow().extglob;
                    if !on && setting { status = 1; }
                }
            }
            BuiltinResult::Status(status)
        }
        "source" | "." => {
            if args.is_empty() { return BuiltinResult::Status(1); }
            let saved_pos = if args.len() > 1 {
                let saved = rt.positional_snapshot();
                rt.set_positional(args[1..].to_vec());
                Some(saved)
            } else {
                None
            };
            let result = match rt.vfs.borrow().read_file(&args[0]) {
                Ok(data) => {
                    let script = String::from_utf8_lossy(&data).into_owned();
                    match parse_script(&script) {
                        Ok(stmts) => match exec_stmts(rt, &stmts, io) {
                            Flow::Normal => BuiltinResult::Status(rt.vars.borrow().last_status),
                            Flow::Return(n) => BuiltinResult::Status(n),
                            other => BuiltinResult::Flow(other),
                        },
                        Err(e) => {
                            let _ = emit(&io.err, format!("source: {e}\n").as_bytes());
                            BuiltinResult::Status(2)
                        }
                    }
                }
                Err(e) => {
                    let _ = emit(&io.err, format!("source: {}: {e}\n", args[0]).as_bytes());
                    BuiltinResult::Status(1)
                }
            };
            if let Some(saved) = saved_pos {
                rt.set_positional(saved);
            }
            result
        }
        "let" => {
            let mut last = 0i64;
            for a in args {
                let mut cb = |s: &str| cmd_sub(rt, s);
                match eval_arith(a, rt, &mut cb) {
                    Ok(v) => last = v,
                    Err(e) => {
                        let _ = emit(&io.err, format!("let: {e}\n").as_bytes());
                        return BuiltinResult::Status(1);
                    }
                }
            }
            BuiltinResult::Status(if last != 0 { 0 } else { 1 })
        }
        "type" => {
            let mut i = 0usize;
            let mut end_opts = false;
            while i < args.len() {
                let a = &args[i];
                if !end_opts && a == "--" { end_opts = true; i += 1; break; }
                if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
                    let ch = a[1..].chars().next().unwrap_or('-');
                    let _ = emit(&io.err, format!("type: -{ch}: invalid option\n").as_bytes());
                    return BuiltinResult::Status(2);
                }
                break;
            }
            for a in &args[i..] {
                let known = rt.funcs.borrow().contains_key(a) || is_builtin(a) || utils::is_utility(a);
                if known {
                    let _ = emit(&io.out, format!("{a} is a shell builtin or command\n").as_bytes());
                } else {
                    let _ = emit(&io.err, format!("type: {a}: not found\n").as_bytes());
                    return BuiltinResult::Status(1);
                }
            }
            BuiltinResult::Status(0)
        }
        _ => BuiltinResult::Status(127),
    }
}

fn builtin_printf(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut i = 0usize;
    let mut target: Option<String> = None;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            break;
        }
        if a.starts_with('-') && a.len() > 1 && a != "-" {
            if a == "-v" {
                if i + 1 >= args.len() {
                    let _ = emit(&io.err, b"printf: -v: option requires an argument\n");
                    return 2;
                }
                target = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
            if let Some(rest) = a.strip_prefix("-v") {
                target = Some(rest.to_string());
                i += 1;
                continue;
            }
            let _ = emit(&io.err, format!("printf: {a}: invalid option\n").as_bytes());
            return 2;
        }
        break;
    }
    if i >= args.len() {
        let _ = emit(&io.err, b"printf: usage: printf [-v var] format [arguments]\n");
        return 2;
    }
    let out = shell_printf(&args[i], &args[i + 1..]);
    if let Some(var) = target {
        rt.set_var(&var, out);
        return 0;
    }
    let _ = emit(&io.out, out.as_bytes());
    0
}

fn builtin_unset(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut function_mode = false;
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            break;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'v' | 'n' => {}
                    'f' => function_mode = true,
                    _ => {
                        let _ = emit(&io.err, format!("unset: invalid option -- '{c}'\n").as_bytes());
                        return 2;
                    }
                }
            }
            i += 1;
            continue;
        }
        break;
    }
    for a in &args[i..] {
        if function_mode {
            rt.funcs.borrow_mut().remove(a);
            continue;
        }
        if let Some(lb) = a.find('[') {
            if a.ends_with(']') {
                let name = &a[..lb];
                let key = &a[lb + 1..a.len() - 1];
                rt.vars.borrow_mut().arrays.entry(name.to_string()).or_default().remove(key);
                continue;
            }
        }
        rt.unset_var(a);
    }
    0
}

fn builtin_export(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut print = false;
    let mut unexport = false;
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            break;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'p' => print = true,
                    'n' => unexport = true,
                    'f' => {
                        let _ = emit(&io.err, b"export: -f is not supported\n");
                        return 2;
                    }
                    _ => {
                        let _ = emit(&io.err, format!("export: invalid option -- '{c}'\n").as_bytes());
                        return 2;
                    }
                }
            }
            i += 1;
            continue;
        }
        break;
    }
    let operands = &args[i..];
    if print && operands.is_empty() {
        let vars = rt.vars.borrow();
        let mut names: Vec<&String> = vars.exported.iter().collect();
        names.sort();
        let mut out = String::new();
        for k in names {
            let v = vars.vars.get(k).cloned().unwrap_or_default();
            out.push_str(&format!("declare -x {k}=\"{v}\"\n"));
        }
        let _ = emit(&io.out, out.as_bytes());
        return 0;
    }
    for a in operands {
        if let Some((k, _, v)) = split_assignment(a) {
            rt.set_var(&k, v);
            if unexport {
                rt.vars.borrow_mut().exported.remove(&k);
                rt.env.borrow_mut().retain(|(x, _)| x != &k);
            } else {
                rt.vars.borrow_mut().exported.insert(k.clone());
                let val = rt.get_var(&k);
                let mut env = rt.env.borrow_mut();
                if let Some((_, ev)) = env.iter_mut().find(|(x, _)| x == &k) { *ev = val; }
                else { env.push((k, val)); }
            }
        } else if unexport {
            rt.vars.borrow_mut().exported.remove(a);
            rt.env.borrow_mut().retain(|(x, _)| x != a);
        } else {
            rt.vars.borrow_mut().exported.insert(a.clone());
        }
    }
    0
}

fn builtin_readonly(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut print = false;
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            break;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'p' => print = true,
                    _ => {
                        let _ = emit(&io.err, format!("readonly: invalid option -- '{c}'\n").as_bytes());
                        return 2;
                    }
                }
            }
            i += 1;
            continue;
        }
        break;
    }
    let operands = &args[i..];
    if print && operands.is_empty() {
        let vars = rt.vars.borrow();
        let mut names: Vec<&String> = vars.readonly.iter().collect();
        names.sort();
        let mut out = String::new();
        for k in names {
            let v = vars.vars.get(k).cloned().unwrap_or_default();
            out.push_str(&format!("declare -r {k}=\"{v}\"\n"));
        }
        let _ = emit(&io.out, out.as_bytes());
        return 0;
    }
    for a in operands {
        if let Some((k, _, v)) = split_assignment(a) {
            rt.set_var(&k, v);
            rt.vars.borrow_mut().readonly.insert(k);
        } else {
            rt.vars.borrow_mut().readonly.insert(a.clone());
        }
    }
    0
}

fn builtin_umask(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut symbolic = false;
    let mut reusable = false;
    let mut operands: Vec<&String> = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'S' => symbolic = true,
                    'p' => reusable = true,
                    _ => {
                        let _ = emit(&io.err, format!("umask: invalid option -- '{c}'\n").as_bytes());
                        return 2;
                    }
                }
            }
        } else {
            operands.push(a);
        }
    }
    if operands.is_empty() {
        let mask = rt.options.borrow().umask;
        let out = if symbolic {
            let allowed = 0o777 & !mask;
            let mut parts = Vec::new();
            for (ch, shift) in [('u', 6u32), ('g', 3u32), ('o', 0u32)] {
                let bits = (allowed >> shift) & 7;
                let mut part = format!("{ch}=");
                if bits & 4 != 0 { part.push('r'); }
                if bits & 2 != 0 { part.push('w'); }
                if bits & 1 != 0 { part.push('x'); }
                parts.push(part);
            }
            format!("{}\n", parts.join(","))
        } else if reusable {
            format!("umask 0{mask:03o}\n")
        } else {
            format!("0{mask:03o}\n")
        };
        let _ = emit(&io.out, out.as_bytes());
        return 0;
    }
    for op in operands {
        if let Ok(n) = u32::from_str_radix(op, 8) {
            if !op.is_empty() && op.chars().all(|c| ('0'..='7').contains(&c)) && n <= 0o777 {
                rt.options.borrow_mut().umask = n;
                continue;
            }
        }
        // Symbolic form: clauses like u=rwx,g=rx,o=
        if op.contains('=') {
            let mut new_mask = rt.options.borrow().umask;
            let mut valid = true;
            for clause in op.split(',') {
                let Some((who, perms)) = clause.split_once('=') else { valid = false; break; };
                if who.is_empty() || !who.chars().all(|c| matches!(c, 'u' | 'g' | 'o' | 'a')) {
                    valid = false;
                    break;
                }
                let mut bits = 0u32;
                for c in perms.chars() {
                    match c {
                        'r' => bits |= 4,
                        'w' => bits |= 2,
                        'x' => bits |= 1,
                        _ => { valid = false; }
                    }
                }
                if !valid { break; }
                for c in who.chars() {
                    let shifts: &[u32] = match c {
                        'u' => &[6],
                        'g' => &[3],
                        'o' => &[0],
                        'a' => &[6, 3, 0],
                        _ => &[],
                    };
                    for &shift in shifts {
                        let set_bits = bits << shift;
                        new_mask = (new_mask & !(7 << shift)) | ((!set_bits) & (7 << shift));
                    }
                }
            }
            if valid {
                rt.options.borrow_mut().umask = new_mask & 0o777;
                continue;
            }
        }
        let _ = emit(&io.err, format!("umask: {op}: invalid mode\n").as_bytes());
        return 1;
    }
    0
}

fn builtin_declare(rt: &Runtime, name: &str, words: &[Word], io: &Io) -> i32 {
    let mut assoc = false;
    let mut local = name == "local";
    let mut readonly = name == "readonly";
    let mut exported = name == "export";
    let mut unexport = false;
    let mut print_mode = false;
    let mut i = 0usize;
    // flags are literal words like -a, -A
    while i < words.len() {
        if let Some(p) = words[i].plain() {
            if p == "--" { i += 1; break; }
            if p.starts_with('-') && p.len() > 1 {
                for c in p[1..].chars() {
                    match c {
                        'A' => assoc = true,
                        'a' => assoc = false,
                        'g' => local = false,
                        'r' => readonly = true,
                        'x' => exported = true,
                        'p' if name == "export" || name == "readonly" => print_mode = true,
                        'n' if name == "export" => unexport = true,
                        _ => {
                            let _ = emit(&io.err, format!("{name}: invalid option -- '{c}'\n").as_bytes());
                            return 2;
                        }
                    }
                }
                i += 1;
                continue;
            }
        }
        break;
    }
    if print_mode && i >= words.len() {
        let vars = rt.vars.borrow();
        let mut names: Vec<&String> = if name == "readonly" {
            vars.readonly.iter().collect()
        } else {
            vars.exported.iter().collect()
        };
        names.sort();
        let mut out = String::new();
        for k in names {
            let v = vars.vars.get(k).cloned().unwrap_or_default();
            if name == "readonly" {
                out.push_str(&format!("declare -r {k}=\"{v}\"\n"));
            } else {
                out.push_str(&format!("declare -x {k}=\"{v}\"\n"));
            }
        }
        let _ = emit(&io.out, out.as_bytes());
        return 0;
    }
    for w in &words[i..] {
        if w.array_target.is_some() {
            let target = w.array_target.as_ref().unwrap().0.clone();
            if local {
                rt.vars.borrow_mut().locals.last_mut().map(|f| f.insert(target.clone(), String::new()));
            }
            apply_array_word(rt, w, assoc);
            continue;
        }
        let text = if is_assignment_word(w) {
            expand_assignment_word(rt, w)
        } else {
            expand_word_single(rt, w)
        };
        if let Some((k, _, v)) = split_assignment(&text) {
            if local {
                let mut v_borrow = rt.vars.borrow_mut();
                if let Some(frame) = v_borrow.locals.last_mut() {
                    frame.insert(k.clone(), v.clone());
                    if readonly { v_borrow.readonly.insert(k.clone()); }
                    if exported { v_borrow.exported.insert(k.clone()); }
                    continue;
                }
            }
            rt.set_var(&k, v);
            if readonly { rt.vars.borrow_mut().readonly.insert(k.clone()); }
            if unexport {
                rt.vars.borrow_mut().exported.remove(&k);
                rt.env.borrow_mut().retain(|(x, _)| x != &k);
            } else if exported {
                rt.vars.borrow_mut().exported.insert(k.clone());
                let val = rt.get_var(&k);
                let mut env = rt.env.borrow_mut();
                if let Some((_, ev)) = env.iter_mut().find(|(x, _)| x == &k) { *ev = val; }
                else { env.push((k.clone(), val)); }
            }
        } else if name == "export" && unexport {
            rt.vars.borrow_mut().exported.remove(&text);
            rt.env.borrow_mut().retain(|(x, _)| x != &text);
        } else if readonly {
            rt.vars.borrow_mut().readonly.insert(text.clone());
        } else if exported {
            rt.vars.borrow_mut().exported.insert(text.clone());
            let val = rt.get_var(&text);
            let mut env = rt.env.borrow_mut();
            if let Some((_, ev)) = env.iter_mut().find(|(x, _)| x == &text) { *ev = val; }
            else { env.push((text.clone(), val)); }
        } else if local {
            rt.vars.borrow_mut().locals.last_mut().map(|f| f.insert(text.clone(), String::new()));
        }
    }
    0
}

fn builtin_set(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            rt.set_positional(args[i + 1..].to_vec());
            return 0;
        }
        if a == "-" {
            if i + 1 < args.len() { rt.set_positional(args[i + 1..].to_vec()); }
            return 0;
        }
        if a.starts_with('-') || a.starts_with('+') {
            if a.len() == 1 {
                let _ = emit(&io.err, format!("set: {a}: invalid option\n").as_bytes());
                return 2;
            }
            let enable = a.starts_with('-');
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            while j < cs.len() {
                match cs[j] {
                    'e' => rt.options.borrow_mut().errexit = enable,
                    'u' => rt.options.borrow_mut().nounset = enable,
                    'o' => {
                        let opt = if j + 1 < cs.len() {
                            cs[j + 1..].iter().collect::<String>()
                        } else if i + 1 < args.len() {
                            i += 1;
                            args[i].clone()
                        } else {
                            return 0;
                        };
                        match opt.as_str() {
                            "pipefail" => rt.options.borrow_mut().pipefail = enable,
                            "errexit" => rt.options.borrow_mut().errexit = enable,
                            "nounset" => rt.options.borrow_mut().nounset = enable,
                            other => {
                                let _ = emit(&io.err, format!("set: {other}: invalid option name\n").as_bytes());
                                return 2;
                            }
                        }
                        break;
                    }
                    c => {
                        let _ = emit(&io.err, format!("set: {c}: invalid option\n").as_bytes());
                        return 2;
                    }
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        rt.set_positional(args[i..].to_vec());
        return 0;
    }
    0
}

fn builtin_read(rt: &Runtime, args: &[String], io: &Io) -> i32 {
    let mut raw = false;
    let mut array_name: Option<String> = None;
    let mut names: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" && names.is_empty() {
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            let mut consumed_next = false;
            while j < cs.len() {
                match cs[j] {
                    'r' => raw = true,
                    's' => {}
                    'a' | 'p' => {
                        let opt = cs[j];
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            consumed_next = true;
                            args[i + 1].clone()
                        } else {
                            let _ = emit(&io.err, format!("read: option requires an argument -- '{opt}'\n").as_bytes());
                            return 2;
                        };
                        if opt == 'a' { array_name = Some(val); }
                        break;
                    }
                    c => {
                        let _ = emit(&io.err, format!("read: invalid option -- '{c}'\n").as_bytes());
                        return 2;
                    }
                }
                j += 1;
            }
            i += if consumed_next { 2 } else { 1 };
            continue;
        }
        names.push(a.clone());
        i += 1;
    }
    if names.is_empty() && array_name.is_none() { names.push("REPLY".to_string()); }
    let ifs = rt.get_var("IFS");
    let ifs_was_set = rt.var_is_set("IFS");
    let ifs_effective = if ifs_was_set { ifs } else { " \t\n".to_string() };

    let mut line = match io.input.read_line_raw() {
        Some(b) => String::from_utf8_lossy(&b).trim_end_matches('\n').trim_end_matches('\r').to_string(),
        None => {
            // POSIX: on EOF the named variables are set to the empty string.
            if let Some(arr) = array_name { rt.set_array_all(&arr, Vec::new()); }
            for var in &names { rt.set_var(var, String::new()); }
            return 1;
        }
    };
    if !raw {
        let mut out = String::new();
        let cs: Vec<char> = line.chars().collect();
        let mut j = 0usize;
        while j < cs.len() {
            if cs[j] == '\\' {
                if j + 1 < cs.len() {
                    if cs[j + 1] == '\n' {
                        // line continuation
                        if let Some(next) = io.input.read_line_raw() {
                            let n = String::from_utf8_lossy(&next).trim_end_matches('\n').trim_end_matches('\r').to_string();
                            for c in n.chars() { out.push(c); }
                        }
                        j += 2;
                        continue;
                    }
                    out.push(cs[j + 1]);
                    j += 2;
                    continue;
                }
                j += 1;
            } else {
                out.push(cs[j]);
                j += 1;
            }
        }
        line = out;
    }
    let mut fields: Vec<String> = if ifs_effective.is_empty() {
        vec![line.clone()]
    } else {
        split_ifs(&line, &ifs_effective)
    };
    if let Some(arr) = array_name {
        rt.set_array_all(&arr, fields);
        return 0;
    }
    if names.len() == 1 {
        rt.set_var(&names[0], fields.into_iter().next().unwrap_or_default());
        return 0;
    }
    let n = names.len();
    for (k, var) in names.iter().enumerate() {
        if k + 1 == n {
            let val = fields.join(" ");
            rt.set_var(var, val);
        } else {
            let val = if !fields.is_empty() { fields.remove(0) } else { String::new() };
            rt.set_var(var, val);
        }
    }
    0
}

// ---------------------------------------------------------------------------
// test / [ builtin
// ---------------------------------------------------------------------------

fn test_eval(rt: &Runtime, args: &[String]) -> bool {
    let mut pos = 0usize;
    test_or(rt, args, &mut pos)
}

fn test_or(rt: &Runtime, args: &[String], pos: &mut usize) -> bool {
    let mut lhs = test_and(rt, args, pos);
    while *pos < args.len() && args[*pos] == "-o" {
        *pos += 1;
        let rhs = test_and(rt, args, pos);
        lhs = lhs || rhs;
    }
    lhs
}

fn test_and(rt: &Runtime, args: &[String], pos: &mut usize) -> bool {
    let mut lhs = test_not(rt, args, pos);
    while *pos < args.len() && args[*pos] == "-a" {
        *pos += 1;
        let rhs = test_not(rt, args, pos);
        lhs = lhs && rhs;
    }
    lhs
}

fn test_not(rt: &Runtime, args: &[String], pos: &mut usize) -> bool {
    if *pos < args.len() && args[*pos] == "!" {
        *pos += 1;
        return !test_not(rt, args, pos);
    }
    test_primary(rt, args, pos)
}

fn test_primary(rt: &Runtime, args: &[String], pos: &mut usize) -> bool {
    if *pos >= args.len() { return false; }
    if args[*pos] == "(" {
        *pos += 1;
        let v = test_or(rt, args, pos);
        if *pos < args.len() && args[*pos] == ")" { *pos += 1; }
        return v;
    }
    let a = &args[*pos];
    if a.starts_with('-') && a.len() == 2 && *pos + 1 < args.len() {
        let op = a.as_str();
        let operand = &args[*pos + 1];
        match op {
            "-n" => { *pos += 2; return !operand.is_empty(); }
            "-z" => { *pos += 2; return operand.is_empty(); }
            "-e" | "-f" | "-d" | "-r" | "-w" | "-x" | "-s" | "-L" | "-h" | "-b" | "-c" | "-p" => {
                *pos += 2;
                return file_test(rt, op, operand);
            }
            _ => {}
        }
    }
    if *pos + 2 < args.len() {
        let op = args[*pos + 1].as_str();
        if matches!(op, "=" | "==" | "!=" | "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" | "<" | ">") {
            let lhs = args[*pos].clone();
            let rhs = args[*pos + 2].clone();
            *pos += 3;
            return binary_test(op, &lhs, &rhs);
        }
    }
    *pos += 1;
    !a.is_empty()
}

fn file_test(rt: &Runtime, op: &str, path: &str) -> bool {
    let vfs = rt.vfs.borrow();
    match op {
        "-e" => vfs.exists(path),
        "-f" => vfs.metadata(path).map(|m| m.kind == "file").unwrap_or(false),
        "-d" => vfs.metadata(path).map(|m| m.kind == "dir").unwrap_or(false),
        "-L" | "-h" => vfs.lstat(path).map(|m| m.kind == "symlink").unwrap_or(false),
        "-s" => vfs.metadata(path).map(|m| m.size > 0).unwrap_or(false),
        "-r" | "-w" | "-x" => vfs.exists(path),
        _ => false,
    }
}

fn binary_test(op: &str, lhs: &str, rhs: &str) -> bool {
    match op {
        "=" | "==" => lhs == rhs,
        "!=" => lhs != rhs,
        "<" => lhs < rhs,
        ">" => lhs > rhs,
        "-eq" => lhs.parse::<i64>().unwrap_or(0) == rhs.parse::<i64>().unwrap_or(0),
        "-ne" => lhs.parse::<i64>().unwrap_or(0) != rhs.parse::<i64>().unwrap_or(0),
        "-lt" => lhs.parse::<i64>().unwrap_or(0) < rhs.parse::<i64>().unwrap_or(0),
        "-le" => lhs.parse::<i64>().unwrap_or(0) <= rhs.parse::<i64>().unwrap_or(0),
        "-gt" => lhs.parse::<i64>().unwrap_or(0) > rhs.parse::<i64>().unwrap_or(0),
        "-ge" => lhs.parse::<i64>().unwrap_or(0) >= rhs.parse::<i64>().unwrap_or(0),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// [[ ... ]] conditional expressions
// ---------------------------------------------------------------------------

struct CondVal {
    text: String,
    quoted: bool,
}

fn cond_word(rt: &Runtime, w: &Word) -> CondVal {
    let mut text = String::new();
    let mut quoted = false;
    for part in &w.parts {
        match part {
            Part::Lit(s, q) => {
                if *q { quoted = true; }
                text.push_str(s);
            }
            _ => match expand_part(rt, part) {
                ExpPiece::Text(t, q) => {
                    if q { quoted = true; }
                    text.push_str(&t);
                }
                ExpPiece::Multi(vals, q) => {
                    if q { quoted = true; }
                    text.push_str(&vals.join(" "));
                }
            },
        }
    }
    CondVal { text, quoted }
}

fn eval_cond(rt: &Runtime, toks: &[Tok]) -> bool {
    let mut pos = 0usize;
    cond_or(rt, toks, &mut pos)
}

fn cond_or(rt: &Runtime, toks: &[Tok], pos: &mut usize) -> bool {
    let mut lhs = cond_and(rt, toks, pos);
    while *pos < toks.len() {
        if let Tok::Op(o) = &toks[*pos] {
            if o == "||" {
                *pos += 1;
                let rhs = cond_and(rt, toks, pos);
                lhs = lhs || rhs;
                continue;
            }
        }
        break;
    }
    lhs
}

fn cond_and(rt: &Runtime, toks: &[Tok], pos: &mut usize) -> bool {
    let mut lhs = cond_not(rt, toks, pos);
    while *pos < toks.len() {
        if let Tok::Op(o) = &toks[*pos] {
            if o == "&&" {
                *pos += 1;
                let rhs = cond_not(rt, toks, pos);
                lhs = lhs && rhs;
                continue;
            }
        }
        break;
    }
    lhs
}

fn cond_not(rt: &Runtime, toks: &[Tok], pos: &mut usize) -> bool {
    if *pos < toks.len() {
        if let Tok::Op(o) = &toks[*pos] {
            if o == "!" {
                *pos += 1;
                return !cond_not(rt, toks, pos);
            }
        }
        if let Tok::Word(w) = &toks[*pos] {
            if w.plain() == Some("!") {
                *pos += 1;
                return !cond_not(rt, toks, pos);
            }
        }
    }
    cond_primary(rt, toks, pos)
}

fn cond_primary(rt: &Runtime, toks: &[Tok], pos: &mut usize) -> bool {
    if *pos >= toks.len() { return false; }
    if let Tok::Op(o) = &toks[*pos] {
        if o == "(" {
            *pos += 1;
            let v = cond_or(rt, toks, pos);
            if *pos < toks.len() {
                if let Tok::Op(o2) = &toks[*pos] {
                    if o2 == ")" { *pos += 1; }
                }
            }
            return v;
        }
    }
    let first = match &toks[*pos] {
        Tok::Word(w) => cond_word(rt, w),
        _ => { *pos += 1; return false; }
    };
    // unary operator?
    if !first.quoted && first.text.starts_with('-') && first.text.len() == 2 {
        let op = first.text.as_str();
        if matches!(op, "-n" | "-z" | "-e" | "-f" | "-d" | "-r" | "-w" | "-x" | "-s" | "-L" | "-h" | "-b" | "-c" | "-p") {
            if *pos + 1 < toks.len() {
                *pos += 1;
                let operand = match &toks[*pos] {
                    Tok::Word(w) => cond_word(rt, w),
                    _ => CondVal { text: String::new(), quoted: true },
                };
                *pos += 1;
                return match op {
                    "-n" => !operand.text.is_empty(),
                    "-z" => operand.text.is_empty(),
                    _ => file_test(rt, op, &operand.text),
                };
            }
        }
    }
    *pos += 1;
    // binary operator?
    if *pos < toks.len() {
        let op: Option<String> = match &toks[*pos] {
            Tok::Word(w) => w.plain().map(|s| s.to_string()),
            Tok::Op(o) if o == "<" || o == ">" || o == "==" || o == "!=" || o == "=~" => Some(o.clone()),
            _ => None,
        };
        if let Some(op) = op {
            if matches!(op.as_str(), "==" | "=" | "!=" | "=~" | "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" | "<" | ">") {
                *pos += 1;
                let rhs = match toks.get(*pos) {
                    Some(Tok::Word(w)) => cond_word(rt, w),
                    _ => CondVal { text: String::new(), quoted: true },
                };
                *pos += 1;
                return match op.as_str() {
                    "==" | "=" => {
                        if rhs.quoted { first.text == rhs.text } else { glob_match(&rhs.text, &first.text) }
                    }
                    "!=" => {
                        if rhs.quoted { first.text != rhs.text } else { !glob_match(&rhs.text, &first.text) }
                    }
                    "=~" => Regex::new(&rhs.text).map(|r| r.is_match(&first.text)).unwrap_or(false),
                    "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" | "<" | ">" => binary_test(&op, &first.text, &rhs.text),
                    _ => false,
                };
            }
        }
    }
    !first.text.is_empty()
}
