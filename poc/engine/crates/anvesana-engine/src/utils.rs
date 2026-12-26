//! In-process utility commands over the VFS and streams.

use crate::expr::{decode_escapes, glob_match, shell_printf};
use regex::{Regex, RegexBuilder};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use anvesana_vfs::{Vfs, VfsError};

pub type ExecCb<'a> = &'a mut dyn FnMut(&[String], &[u8]) -> (i32, Vec<u8>, Vec<u8>);

pub struct UtilCtx<'a> {
    pub vfs: Rc<RefCell<Vfs>>,
    pub env: &'a [(String, String)],
    pub stdin: Vec<u8>,
    pub exec: ExecCb<'a>,
    /// Bytes utilities explicitly wrote to `/dev/stdout`.
    pub stdout_out: Vec<u8>,
    /// Bytes utilities explicitly wrote to `/dev/stderr`.
    pub stderr_out: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct UtilOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: i32,
}

impl UtilOutput {
    fn ok() -> Self { Self { status: 0, ..Default::default() } }
    fn err(status: i32, msg: impl AsRef<str>) -> Self {
        Self { stdout: Vec::new(), stderr: msg.as_ref().as_bytes().to_vec(), status }
    }
}

pub fn is_utility(name: &str) -> bool {
    matches!(
        name,
        "grep" | "egrep" | "fgrep" | "sed" | "find" | "xargs" | "cat" | "wc" | "cut" | "sort"
            | "uniq" | "tr" | "head" | "tail" | "seq" | "echo" | "printf" | "tee" | "basename"
            | "dirname" | "ls" | "pwd" | "true" | "false" | "env" | "touch" | "mkdir" | "rm"
            | "cp" | "mv" | "ln" | "yes" | "awk" | "sleep" | "expr" | "test" | "[" | "chmod"
    )
}

pub fn run_utility(name: &str, args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    match name {
        "grep" | "egrep" | "fgrep" => grep(args, ctx, name),
        "sed" => sed(args, ctx),
        "find" => find(args, ctx),
        "xargs" => xargs(args, ctx),
        "cat" => cat(args, ctx),
        "wc" => wc(args, ctx),
        "cut" => cut(args, ctx),
        "sort" => sort(args, ctx),
        "uniq" => uniq(args, ctx),
        "tr" => tr(args, ctx),
        "head" => head_tail(args, ctx, true),
        "tail" => head_tail(args, ctx, false),
        "seq" => seq(args, ctx),
        "echo" => echo(args, ctx),
        "printf" => printf_util(args, ctx),
        "tee" => tee(args, ctx),
        "basename" => basename(args, ctx),
        "dirname" => dirname(args, ctx),
        "ls" => ls(args, ctx),
        "pwd" => pwd_util(args, ctx),
        "true" | ":" => UtilOutput::ok(),
        "false" => UtilOutput { status: 1, ..Default::default() },
        "env" => env_util(args, ctx),
        "touch" => touch(args, ctx),
        "mkdir" => mkdir(args, ctx),
        "rm" => rm(args, ctx),
        "cp" => cp(args, ctx),
        "mv" => mv(args, ctx),
        "ln" => ln(args, ctx),
        "yes" => yes(args, ctx),
        "sleep" => sleep(args),
        "expr" => expr_cmd(args),
        "chmod" => chmod(args, ctx),
        _ => UtilOutput::err(127, format!("{name}: command not found\n")),
    }
}

fn vfs_error_reason(e: &VfsError) -> String {
    match e {
        VfsError::NotFound(_) => "No such file or directory".to_string(),
        VfsError::AlreadyExists(_) => "File exists".to_string(),
        VfsError::NotDirectory(_) => "Not a directory".to_string(),
        VfsError::IsDirectory(_) => "Is a directory".to_string(),
        VfsError::NotEmpty(_) => "Directory not empty".to_string(),
        VfsError::PermissionDenied(_) => "Permission denied".to_string(),
        VfsError::InvalidPath(_) => "Invalid argument".to_string(),
        _ => e.to_string(),
    }
}

fn read_inputs(files: &[String], ctx: &mut UtilCtx) -> (Vec<(String, Vec<u8>)>, Vec<(String, String)>, i32) {
    if files.is_empty() {
        return (vec![("-".to_string(), ctx.stdin.clone())], Vec::new(), 0);
    }
    let mut out = Vec::new();
    let mut errors = Vec::new();
    let mut status = 0;
    for f in files {
        if f == "-" {
            out.push((f.clone(), ctx.stdin.clone()));
            continue;
        }
        match ctx.vfs.borrow().read_file(f) {
            Ok(data) => out.push((f.clone(), data)),
            Err(e) => {
                errors.push((f.clone(), vfs_error_reason(&e)));
                status = 1;
            }
        }
    }
    (out, errors, status)
}

// ===========================================================================
// grep
// ===========================================================================

#[derive(Default, Clone)]
struct GrepOpts {
    extended: bool,
    fixed: bool,
    patterns: Vec<String>,
    pattern_files: Vec<String>,
    ignore_case: bool,
    invert: bool,
    count: bool,
    line_no: bool,
    only_matching: bool,
    word: bool,
    whole_line: bool,
    files_with: bool,
    files_without: bool,
    quiet: bool,
    no_messages: bool,
    with_filename: bool,
    no_filename: bool,
    recursive: bool,
    max_count: Option<usize>,
    after: usize,
    before: usize,
    has_context: bool,
}

fn bre_to_regex(pat: &str) -> String {
    let cs: Vec<char> = pat.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_class = false;
    while i < cs.len() {
        let c = cs[i];
        if in_class {
            out.push(c);
            if c == ']' { in_class = false; }
            if c == '\\' && i + 1 < cs.len() { i += 1; out.push(cs[i]); }
            i += 1;
            continue;
        }
        match c {
            '[' => { in_class = true; out.push(c); i += 1; if i < cs.len() && cs[i] == '^' { out.push('^'); i += 1; } if i < cs.len() && cs[i] == ']' { out.push(']'); i += 1; } continue; }
            '\\' if i + 1 < cs.len() => {
                let n = cs[i + 1];
                match n {
                    '(' | ')' | '{' | '}' | '+' | '?' | '|' => out.push(n),
                    _ => { out.push('\\'); out.push(n); }
                }
                i += 2;
                continue;
            }
            '(' | ')' | '{' | '}' | '+' | '?' | '|' => { out.push('\\'); out.push(c); i += 1; continue; }
            _ => { out.push(c); i += 1; }
        }
    }
    out
}

/// Reorder top-level regex alternatives longest-first so that the regex
/// engine's leftmost-first choice approximates POSIX leftmost-longest.
fn reorder_alternatives(pat: &str) -> String {
    let cs: Vec<char> = pat.chars().collect();
    let mut depth = 0i32;
    let mut in_class = false;
    let mut escaped = false;
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut has_top_alt = false;
    for c in cs {
        if escaped { cur.push(c); escaped = false; continue; }
        if c == '\\' { cur.push(c); escaped = true; continue; }
        if in_class { cur.push(c); if c == ']' { in_class = false; } continue; }
        match c {
            '[' => { in_class = true; cur.push(c); }
            '(' => { depth += 1; cur.push(c); }
            ')' => { depth -= 1; cur.push(c); }
            '|' if depth == 0 => { has_top_alt = true; parts.push(std::mem::take(&mut cur)); }
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    if !has_top_alt { return pat.to_string(); }
    parts.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
    parts.join("|")
}

fn build_grep_regex(pattern: &str, o: &GrepOpts, force_extended: bool) -> Result<Regex, String> {
    let mut body = if o.fixed {
        regex::escape(pattern)
    } else if o.extended || force_extended {
        pattern.to_string()
    } else {
        bre_to_regex(pattern)
    };
    if o.only_matching && !o.fixed {
        body = reorder_alternatives(&body);
    }
    if o.whole_line {
        body = format!("^(?:{body})$");
    }
    if o.word {
        body = format!("(?:^|[^A-Za-z0-9_])({body})(?:$|[^A-Za-z0-9_])");
    }
    let mut b = RegexBuilder::new(&body);
    b.case_insensitive(o.ignore_case);
    b.size_limit(10 * 1024 * 1024);
    b.build().map_err(|e| e.to_string())
}

fn grep(args: &[String], ctx: &mut UtilCtx, invoked: &str) -> UtilOutput {
    let mut o = GrepOpts::default();
    if invoked == "egrep" { o.extended = true; }
    if invoked == "fgrep" { o.fixed = true; }
    let mut operands: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" { end_opts = true; i += 1; continue; }
        if !end_opts && a.starts_with('-') && a.len() > 1 {
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            let mut consumed_next = false;
            while j < cs.len() {
                let c = cs[j];
                match c {
                    'E' => o.extended = true,
                    'F' => o.fixed = true,
                    'G' => { o.extended = false; o.fixed = false; }
                    'i' => o.ignore_case = true,
                    'v' => o.invert = true,
                    'c' => o.count = true,
                    'n' => o.line_no = true,
                    'o' => o.only_matching = true,
                    'w' => o.word = true,
                    'x' => o.whole_line = true,
                    'l' => o.files_with = true,
                    'L' => o.files_without = true,
                    'q' => o.quiet = true,
                    's' => o.no_messages = true,
                    'H' => o.with_filename = true,
                    'h' => o.no_filename = true,
                    'r' | 'R' => o.recursive = true,
                    'e' | 'f' | 'm' | 'A' | 'B' | 'C' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            consumed_next = true;
                            args[i + 1].clone()
                        } else {
                            return UtilOutput::err(2, format!("grep: option requires an argument -- '{c}'\n"));
                        };
                        match c {
                            'e' => o.patterns.push(val),
                            'f' => o.pattern_files.push(val),
                            'm' => match val.parse::<usize>() {
                                Ok(n) => o.max_count = Some(n),
                                Err(_) => return UtilOutput::err(2, format!("grep: invalid max count: '{val}'\n")),
                            },
                            'A' | 'B' | 'C' => match val.parse::<usize>() {
                                Ok(n) => {
                                    if c == 'A' || c == 'C' { o.after = n; }
                                    if c == 'B' || c == 'C' { o.before = n; }
                                    o.has_context = true;
                                }
                                Err(_) => return UtilOutput::err(2, format!("grep: invalid context length argument: '{val}'\n")),
                            },
                            _ => {}
                        }
                        j = cs.len();
                        break;
                    }
                    _ => {
                        return UtilOutput::err(2, format!("grep: invalid option -- '{c}'\n"));
                    }
                }
                j += 1;
            }
            i += 1;
            if consumed_next { i += 1; }
            continue;
        }
        operands.push(a.clone());
        i += 1;
    }
    if o.patterns.is_empty() && o.pattern_files.is_empty() {
        if operands.is_empty() {
            return UtilOutput::err(2, "grep: no pattern\n");
        }
        o.patterns.push(operands.remove(0));
    }
    for pf in o.pattern_files.clone() {
        match ctx.vfs.borrow().read_file(&pf) {
            Ok(data) => {
                let text = String::from_utf8_lossy(&data);
                for line in text.lines() {
                    o.patterns.push(line.to_string());
                }
            }
            Err(e) => {
                let msg = if o.no_messages { String::new() } else { format!("grep: {pf}: {e}\n") };
                return UtilOutput { stdout: Vec::new(), stderr: msg.into_bytes(), status: 2 };
            }
        }
    }
    if o.patterns.is_empty() {
        // -f with empty file matches nothing
        o.patterns.push("(?!)".to_string());
        o.extended = true;
    }
    let mut regexes = Vec::new();
    for p in &o.patterns {
        match build_grep_regex(p, &o, false) {
            Ok(r) => regexes.push(r),
            Err(e) => return UtilOutput::err(2, format!("grep: invalid regular expression: {e}\n")),
        }
    }

    // Expand file operands (recursive traversal).
    let mut files: Vec<(String, bool)> = Vec::new(); // path, display
    let recursive = o.recursive;
    let mut had_dir = false;
    if operands.is_empty() {
        files.push(("-".to_string(), false));
    } else {
        for op in &operands {
            if recursive {
                match ctx.vfs.borrow().metadata(op) {
                    Ok(m) if m.kind == "dir" => {
                        had_dir = true;
                        collect_dir_files(&ctx.vfs.borrow(), op, &mut files);
                    }
                    Ok(_) => files.push((op.clone(), true)),
                    Err(_) => files.push((op.clone(), true)),
                }
            } else {
                files.push((op.clone(), false));
            }
        }
    }
    let multi_operand = operands.len() > 1 || had_dir || recursive;
    let show_name_default = multi_operand;
    let show_name = if o.no_filename { false } else if o.with_filename { true } else { show_name_default };

    let mut out: Vec<u8> = Vec::new();
    let mut err_out: Vec<u8> = Vec::new();
    let mut any_match = false;
    let mut any_error = false;
    let mut total_matches = 0usize;
    let mut printed_any_without = false;

    for (path, _display) in &files {
        if let Some(m) = o.max_count {
            if m > 0 && total_matches >= m && operands.len() > 1 { break; }
            if m == 0 { break; }
        }
        let data = if path == "-" {
            ctx.stdin.clone()
        } else {
            match ctx.vfs.borrow().read_file(path) {
                Ok(d) => d,
                Err(e) => {
                    any_error = true;
                    if !o.no_messages {
                        err_out.extend_from_slice(format!("grep: {path}: {e}\n").as_bytes());
                    }
                    continue;
                }
            }
        };
        let text = String::from_utf8_lossy(&data).into_owned();
        let mut lines: Vec<&str> = text.split('\n').collect();
        if text.ends_with('\n') { lines.pop(); }
        if text.is_empty() { lines.clear(); }
        let mut matched_idx: Vec<usize> = Vec::new();
        let mut per_file_matches = 0usize;
        for (idx, line) in lines.iter().enumerate() {
            if let Some(m) = o.max_count {
                if per_file_matches >= m { break; }
            }
            let is_match = regexes.iter().any(|r| r.is_match(line));
            let selected = if o.invert { !is_match } else { is_match };
            if selected {
                per_file_matches += 1;
                total_matches += 1;
                matched_idx.push(idx);
                any_match = true;
                if o.quiet {
                    return UtilOutput::ok();
                }
                if o.files_with || o.files_without { break; }
            }
        }
        if o.files_with {
            if !matched_idx.is_empty() {
                out.extend_from_slice(format!("{path}\n").as_bytes());
            }
            continue;
        }
        if o.files_without {
            if matched_idx.is_empty() {
                out.extend_from_slice(format!("{path}\n").as_bytes());
                printed_any_without = true;
            }
            continue;
        }
        if o.count {
            if show_name {
                out.extend_from_slice(format!("{path}:{}\n", matched_idx.len()).as_bytes());
            } else {
                out.extend_from_slice(format!("{}\n", matched_idx.len()).as_bytes());
            }
            continue;
        }
        if matched_idx.is_empty() { continue; }
        if o.only_matching {
            for &idx in &matched_idx {
                let line = lines[idx];
                if o.invert {
                    let prefix = grep_prefix(path, show_name, o.line_no, idx + 1, true, None);
                    out.extend_from_slice(prefix.as_bytes());
                    out.extend_from_slice(line.as_bytes());
                    out.push(b'\n');
                    continue;
                }
                let mut ranges: Vec<(usize, usize)> = Vec::new();
                for r in &regexes {
                    for m in r.find_iter(line) {
                        if m.end() > m.start() { ranges.push((m.start(), m.end())); }
                    }
                }
                ranges.sort_by_key(|&(s, e)| (s, std::cmp::Reverse(e)));
                let mut cur_end = 0usize;
                for (s, e) in ranges {
                    if s < cur_end { continue; }
                    cur_end = e;
                    let piece = &line[s..e];
                    if o.word && !o.fixed {
                        // The word regex consumed boundary characters; extract
                        // only the inner group by trimming non-word edges.
                        let trimmed = trim_nonword_edges(piece);
                        if trimmed.is_empty() { continue; }
                        let prefix = grep_prefix(path, show_name, o.line_no, idx + 1, true, None);
                        out.extend_from_slice(prefix.as_bytes());
                        out.extend_from_slice(trimmed.as_bytes());
                        out.push(b'\n');
                    } else {
                        let prefix = grep_prefix(path, show_name, o.line_no, idx + 1, true, None);
                        out.extend_from_slice(prefix.as_bytes());
                        out.extend_from_slice(piece.as_bytes());
                        out.push(b'\n');
                    }
                }
            }
            continue;
        }
        // Normal / context output.
        let ctx_before = o.before;
        let ctx_after = o.after;
        if !o.has_context && ctx_before == 0 && ctx_after == 0 {
            for &idx in &matched_idx {
                let prefix = grep_prefix(path, show_name, o.line_no, idx + 1, true, None);
                out.extend_from_slice(prefix.as_bytes());
                out.extend_from_slice(lines[idx].as_bytes());
                out.push(b'\n');
            }
        } else {
            // build groups
            let mut ranges: Vec<(usize, usize)> = matched_idx
                .iter()
                .map(|&i| (i.saturating_sub(ctx_before), (i + ctx_after).min(lines.len().saturating_sub(1))))
                .collect();
            let mut merged: Vec<(usize, usize)> = Vec::new();
            for (s, e) in ranges.drain(..) {
                if let Some(last) = merged.last_mut() {
                    if s <= last.1 + 1 {
                        if e > last.1 { last.1 = e; }
                        continue;
                    }
                }
                merged.push((s, e));
            }
            let mut first_group = true;
            for (s, e) in merged {
                if !first_group {
                    out.extend_from_slice(b"--\n");
                }
                first_group = false;
                for idx in s..=e {
                    let is_m = matched_idx.contains(&idx);
                    let prefix = grep_prefix(path, show_name, o.line_no, idx + 1, is_m, None);
                    out.extend_from_slice(prefix.as_bytes());
                    out.extend_from_slice(lines[idx].as_bytes());
                    out.push(b'\n');
                }
            }
        }
    }
    let status = if any_error && !any_match {
        2
    } else if any_error {
        2
    } else if any_match {
        0
    } else {
        1
    };
    UtilOutput { stdout: out, stderr: err_out, status }
}

fn trim_nonword_edges(s: &str) -> &str {
    s.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
}

fn grep_prefix(path: &str, show_name: bool, line_no: bool, n: usize, is_match: bool, _x: Option<()>) -> String {
    let sep = if is_match { ':' } else { '-' };
    let mut s = String::new();
    if show_name {
        s.push_str(path);
        s.push(sep);
    }
    if line_no {
        s.push_str(&n.to_string());
        s.push(sep);
    }
    s
}

fn collect_dir_files(vfs: &Vfs, dir: &str, out: &mut Vec<(String, bool)>) {
    if let Ok(entries) = vfs.readdir(dir) {
        for e in entries {
            let child = if dir.ends_with('/') { format!("{dir}{}", e.name) } else { format!("{dir}/{}", e.name) };
            if e.kind == "dir" {
                collect_dir_files(vfs, &child, out);
            } else {
                out.push((child, true));
            }
        }
    }
}

// ===========================================================================
// sed
// ===========================================================================

#[derive(Clone, Debug)]
enum SedAddr {
    None,
    Line(usize),
    Last,
    Regex(String),
}

#[derive(Clone, Debug)]
struct SedCmd {
    id: usize,
    addr1: SedAddr,
    addr2: Option<SedAddr>,
    negate: bool,
    kind: SedKind,
}

#[derive(Clone, Debug)]
enum SedKind {
    Print,
    Delete,
    Sub { pat: String, rep: String, global: bool, nth: Option<usize>, print: bool, write: Option<String> },
    Translit { from: String, to: String },
    Append(String),
    Insert(String),
    Change(String),
    Quit,
    LineNo,
    Block(Vec<SedCmd>),
}

fn sed_bre_to_regex(pat: &str, extended: bool) -> String {
    if extended {
        pat.to_string()
    } else {
        bre_to_regex(pat)
    }
}

fn split_sed_parts(s: &str) -> Vec<String> {
    // split on unescaped ';' outside of s/y commands? We parse scripts
    // command by command instead; this helper splits simple sequences.
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in s.chars() {
        if esc { cur.push(c); esc = false; continue; }
        if c == '\\' { cur.push(c); esc = true; continue; }
        if c == ';' { out.push(std::mem::take(&mut cur)); } else { cur.push(c); }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

fn parse_sed_script(script: &str) -> Result<Vec<SedCmd>, String> {
    let cs: Vec<char> = script.chars().collect();
    let mut pos = 0usize;
    let mut next_id = 0usize;
    let cmds = parse_sed_block(&cs, &mut pos, false, &mut next_id)?;
    Ok(cmds)
}

fn skip_ws(cs: &[char], pos: &mut usize) {
    while *pos < cs.len() && (cs[*pos] == ' ' || cs[*pos] == '\t' || cs[*pos] == '\n' || cs[*pos] == ';') {
        *pos += 1;
    }
}

fn parse_addr(cs: &[char], pos: &mut usize) -> SedAddr {
    if *pos >= cs.len() { return SedAddr::None; }
    let c = cs[*pos];
    if c.is_ascii_digit() {
        let mut n = 0usize;
        while *pos < cs.len() && cs[*pos].is_ascii_digit() {
            n = n * 10 + cs[*pos].to_digit(10).unwrap() as usize;
            *pos += 1;
        }
        return SedAddr::Line(n);
    }
    if c == '$' { *pos += 1; return SedAddr::Last; }
    if c == '/' {
        *pos += 1;
        let mut pat = String::new();
        let mut esc = false;
        while *pos < cs.len() {
            let x = cs[*pos];
            *pos += 1;
            if esc { pat.push('\\'); pat.push(x); esc = false; continue; }
            if x == '\\' { esc = true; continue; }
            if x == '/' { break; }
            pat.push(x);
        }
        return SedAddr::Regex(pat);
    }
    SedAddr::None
}

fn parse_sed_block(cs: &[char], pos: &mut usize, in_brace: bool, next_id: &mut usize) -> Result<Vec<SedCmd>, String> {
    let mut cmds = Vec::new();
    loop {
        skip_ws(cs, pos);
        if *pos >= cs.len() { break; }
        if cs[*pos] == '}' {
            if in_brace { *pos += 1; }
            break;
        }
        let addr1 = parse_addr(cs, pos);
        let mut addr2 = None;
        if *pos < cs.len() && cs[*pos] == ',' {
            if matches!(addr1, SedAddr::None) {
                return Err("unexpected `,'".into());
            }
            *pos += 1;
            let second = parse_addr(cs, pos);
            if matches!(second, SedAddr::None) {
                return Err("missing address after `,'".into());
            }
            addr2 = Some(second);
        }
        let mut negate = false;
        if *pos < cs.len() && cs[*pos] == '!' {
            negate = true;
            *pos += 1;
        }
        skip_ws(cs, pos);
        if *pos >= cs.len() { break; }
        let cmd = cs[*pos];
        *pos += 1;
        let kind = match cmd {
            'p' => SedKind::Print,
            'd' => SedKind::Delete,
            'q' => SedKind::Quit,
            '=' => SedKind::LineNo,
            'a' | 'i' | 'c' => {
                let mut text = String::new();
                if *pos < cs.len() && cs[*pos] == '\\' { *pos += 1; }
                while *pos < cs.len() && cs[*pos] != '\n' {
                    if cs[*pos] == '\\' && *pos + 1 < cs.len() && cs[*pos + 1] == '\n' { *pos += 2; continue; }
                    text.push(cs[*pos]);
                    *pos += 1;
                }
                match cmd {
                    'a' => SedKind::Append(text),
                    'i' => SedKind::Insert(text),
                    _ => SedKind::Change(text),
                }
            }
            '{' => {
                let inner = parse_sed_block(cs, pos, true, next_id)?;
                SedKind::Block(inner)
            }
            's' => {
                if *pos >= cs.len() { return Err("unterminated s command".into()); }
                let delim = cs[*pos];
                *pos += 1;
                let mut pat = String::new();
                let mut esc = false;
                while *pos < cs.len() {
                    let x = cs[*pos];
                    *pos += 1;
                    if esc {
                        if x == delim { pat.push(x); } else { pat.push('\\'); pat.push(x); }
                        esc = false;
                        continue;
                    }
                    if x == '\\' { esc = true; continue; }
                    if x == delim { break; }
                    pat.push(x);
                }
                let mut rep = String::new();
                let mut esc = false;
                while *pos < cs.len() {
                    let x = cs[*pos];
                    *pos += 1;
                    if esc {
                        if x == delim { rep.push(x); } else { rep.push('\\'); rep.push(x); }
                        esc = false;
                        continue;
                    }
                    if x == '\\' { esc = true; continue; }
                    if x == delim { break; }
                    rep.push(x);
                }
                let mut global = false;
                let mut print = false;
                let mut nth = None;
                let mut write = None;
                while *pos < cs.len() {
                    let f = cs[*pos];
                    if f == 'g' { global = true; *pos += 1; }
                    else if f == 'p' { print = true; *pos += 1; }
                    else if f.is_ascii_digit() {
                        let mut n = 0usize;
                        while *pos < cs.len() && cs[*pos].is_ascii_digit() { n = n * 10 + cs[*pos].to_digit(10).unwrap() as usize; *pos += 1; }
                        nth = Some(n);
                    } else if f == 'w' {
                        *pos += 1;
                        while *pos < cs.len() && cs[*pos] == ' ' { *pos += 1; }
                        let mut path = String::new();
                        while *pos < cs.len() && cs[*pos] != '\n' && cs[*pos] != ';' { path.push(cs[*pos]); *pos += 1; }
                        write = Some(path.trim().to_string());
                    } else { break; }
                }
                SedKind::Sub { pat, rep, global, nth, print, write }
            }
            'y' => {
                if *pos >= cs.len() { return Err("unterminated y command".into()); }
                let delim = cs[*pos];
                *pos += 1;
                let mut from = String::new();
                while *pos < cs.len() && cs[*pos] != delim {
                    if cs[*pos] == '\\' && *pos + 1 < cs.len() { *pos += 1; }
                    from.push(cs[*pos]); *pos += 1;
                }
                if *pos < cs.len() { *pos += 1; }
                let mut to = String::new();
                while *pos < cs.len() && cs[*pos] != delim {
                    if cs[*pos] == '\\' && *pos + 1 < cs.len() { *pos += 1; }
                    to.push(cs[*pos]); *pos += 1;
                }
                if *pos < cs.len() { *pos += 1; }
                SedKind::Translit { from, to }
            }
            _ => return Err(format!("unknown sed command: {cmd}")),
        };
        let id = *next_id;
        *next_id += 1;
        cmds.push(SedCmd { id, addr1, addr2, negate, kind });
    }
    Ok(cmds)
}

fn sed_addr_matches(addr: &SedAddr, line: &str, idx: usize, total: usize) -> bool {
    match addr {
        SedAddr::None => true,
        SedAddr::Line(n) => *n == idx,
        SedAddr::Last => idx == total,
        SedAddr::Regex(pat) => {
            let re = Regex::new(&sed_bre_to_regex(pat, false)).ok();
            re.map(|r| r.is_match(line)).unwrap_or(false)
        }
    }
}

fn sed_cmd_selected(cmd: &SedCmd, line: &str, idx: usize, total: usize, range_active: &mut HashMap<usize, bool>) -> bool {
    let mut sel = match (&cmd.addr1, &cmd.addr2) {
        (SedAddr::None, _) => true,
        (a1, None) => sed_addr_matches(a1, line, idx, total),
        (a1, Some(a2)) => {
            let active = *range_active.get(&cmd.id).unwrap_or(&false);
            if !active {
                if !sed_addr_matches(a1, line, idx, total) {
                    false
                } else {
                    // A range starts here. GNU sed does not test a regex
                    // ending address on the line that started the range, but a
                    // numeric or `$` address at or before this line closes it
                    // immediately.
                    let ends_same_line = match a2 {
                        SedAddr::Line(e) => idx >= *e,
                        SedAddr::Last => idx == total,
                        SedAddr::Regex(_) => false,
                        SedAddr::None => true,
                    };
                    if !ends_same_line {
                        range_active.insert(cmd.id, true);
                    }
                    true
                }
            } else {
                // Active range: every line is selected until the ending
                // address matches (inclusive).
                if sed_addr_matches(a2, line, idx, total) {
                    range_active.insert(cmd.id, false);
                }
                true
            }
        }
    };
    if cmd.negate { sel = !sel; }
    sel
}

fn sed_apply_sub(line: &str, pat: &str, rep: &str, extended: bool, global: bool, nth: Option<usize>) -> (String, bool, Vec<String>) {
    let pattern = sed_bre_to_regex(pat, extended);
    let re = match RegexBuilder::new(&pattern).size_limit(10 * 1024 * 1024).build() {
        Ok(r) => r,
        Err(_) => return (line.to_string(), false, Vec::new()),
    };
    let convert_rep = |m: &regex::Captures| -> String {
        let mut out = String::new();
        let cs: Vec<char> = rep.chars().collect();
        let mut i = 0usize;
        while i < cs.len() {
            let c = cs[i];
            if c == '&' {
                out.push_str(m.get(0).map(|x| x.as_str()).unwrap_or(""));
                i += 1;
            } else if c == '\\' && i + 1 < cs.len() {
                let n = cs[i + 1];
                if n.is_ascii_digit() {
                    let idx = n.to_digit(10).unwrap() as usize;
                    if let Some(g) = m.get(idx) { out.push_str(g.as_str()); }
                    i += 2;
                } else if n == '&' {
                    out.push('&'); i += 2;
                } else if n == '\\' {
                    out.push('\\'); i += 2;
                } else if n == 'n' {
                    out.push('\n'); i += 2;
                } else if n == 't' {
                    out.push('\t'); i += 2;
                } else {
                    out.push(n); i += 2;
                }
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    };
    let mut changed = false;
    let mut written = Vec::new();
    let result: String;
    if global {
        let mut out = String::new();
        let mut last = 0usize;
        for caps in re.captures_iter(line) {
            let m = caps.get(0).unwrap();
            out.push_str(&line[last..m.start()]);
            let piece = convert_rep(&caps);
            out.push_str(&piece);
            written.push(line[last..m.end()].to_string());
            last = m.end();
            changed = true;
        }
        out.push_str(&line[last..]);
        result = out;
    } else if let Some(n) = nth {
        let mut target: Option<(usize, usize, String)> = None;
        let mut count = 0usize;
        for caps in re.captures_iter(line) {
            count += 1;
            if count == n {
                let m = caps.get(0).unwrap();
                target = Some((m.start(), m.end(), convert_rep(&caps)));
                break;
            }
        }
        if let Some((s, e, piece)) = target {
            result = format!("{}{}{}", &line[..s], piece, &line[e..]);
            changed = true;
            written.push(line[s..e].to_string());
        } else {
            result = line.to_string();
        }
    } else if let Some(caps) = re.captures(line) {
        let m = caps.get(0).unwrap();
        let piece = convert_rep(&caps);
        result = format!("{}{}{}", &line[..m.start()], piece, &line[m.end()..]);
        changed = true;
        written.push(line[m.start()..m.end()].to_string());
    } else {
        result = line.to_string();
    }
    (result, changed, written)
}

fn sed(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut quiet = false;
    let mut extended = false;
    let mut separate = false;
    let mut scripts: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" { end_opts = true; i += 1; continue; }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            while j < cs.len() {
                match cs[j] {
                    'n' => quiet = true,
                    'E' | 'r' => extended = true,
                    's' => separate = true,
                    'e' | 'f' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() { rest } else if i + 1 < args.len() { i += 1; args[i].clone() } else { return UtilOutput::err(1, "sed: option requires an argument\n"); };
                        if cs[j] == 'e' {
                            scripts.push(val);
                        } else {
                            match ctx.vfs.borrow().read_file(&val) {
                                Ok(d) => scripts.push(String::from_utf8_lossy(&d).into_owned()),
                                Err(e) => return UtilOutput::err(1, format!("sed: can't read {val}: {e}\n")),
                            }
                        }
                        j = cs.len();
                        break;
                    }
                    _ => return UtilOutput::err(1, format!("sed: invalid option -- '{}'\n", cs[j])),
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        files.push(a.clone());
        i += 1;
    }
    if scripts.is_empty() {
        if files.is_empty() {
            return UtilOutput::err(1, "sed: no script\n");
        }
        scripts.push(files.remove(0));
    }
    let script = scripts.join("\n");
    let cmds = match parse_sed_script(&script) {
        Ok(c) => c,
        Err(e) => return UtilOutput::err(1, format!("sed: {e}\n")),
    };
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut out = String::new();
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("sed: can't read {f}: {msg}\n"));
    }
    let mut final_status = if status != 0 { 2 } else { 0 };
    let mut all_lines: Vec<(String, bool)> = Vec::new();
    if separate && inputs.len() > 1 {
        // process each file with independent line numbering
        let mut combined = String::new();
        for (name, data) in &inputs {
            let text = String::from_utf8_lossy(data).into_owned();
            let res = sed_process(&cmds, &text, quiet, extended, ctx);
            combined.push_str(&res.0);
            err.push_str(&res.1);
        }
        return UtilOutput { stdout: combined.into_bytes(), stderr: err.into_bytes(), status: final_status };
    }
    for (name, data) in &inputs {
        if name != "-" && data.is_empty() && files.contains(name) {
            // still valid empty file
        }
        let text = String::from_utf8_lossy(data).into_owned();
        all_lines.push((text, true));
    }
    for (text, _) in &all_lines {
        let res = sed_process(&cmds, text, quiet, extended, ctx);
        out.push_str(&res.0);
        err.push_str(&res.1);
    }
    let _ = &mut final_status;
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status: final_status }
}

#[allow(clippy::too_many_arguments)]
fn sed_run_cmds(ctx: &mut UtilCtx, cmds: &[SedCmd], line_idx: usize, total: usize, extended: bool, out: &mut String, pattern: &mut String, deleted: &mut bool, printed_manual: &mut bool, changed: &mut bool, extra_after: &mut Vec<String>, extra_before: &mut Vec<String>, quit: &mut bool, range_active: &mut HashMap<usize, bool>) {
    for cmd in cmds {
        if *quit || *deleted { break; }
        if !sed_cmd_selected(cmd, pattern, line_idx, total, range_active) { continue; }
        match &cmd.kind {
            SedKind::Print => { out.push_str(pattern); out.push('\n'); *printed_manual = true; }
            SedKind::Delete => { *deleted = true; }
            SedKind::Quit => { *quit = true; }
            SedKind::LineNo => { out.push_str(&format!("{line_idx}\n")); }
            SedKind::Append(t) => extra_after.push(t.clone()),
            SedKind::Insert(t) => extra_before.push(t.clone()),
            SedKind::Change(t) => { extra_before.push(t.clone()); *deleted = true; }
            SedKind::Translit { from, to } => {
                let f: Vec<char> = from.chars().collect();
                let t: Vec<char> = to.chars().collect();
                let mut s = String::new();
                for c in pattern.chars() {
                    if let Some(pos) = f.iter().position(|&x| x == c) {
                        s.push(*t.get(pos).or_else(|| t.last()).unwrap_or(&c));
                    } else { s.push(c); }
                }
                if s != *pattern { *pattern = s; *changed = true; }
            }
            SedKind::Sub { pat, rep, global, nth, print, write } => {
                let (newp, ch, _w) = sed_apply_sub(pattern, pat, rep, extended, *global, *nth);
                if ch {
                    *pattern = newp;
                    *changed = true;
                    if *print { out.push_str(pattern); out.push('\n'); *printed_manual = true; }
                    if let Some(path) = write {
                        let _ = ctx.vfs.borrow_mut().write_file(path, format!("{}\n", pattern).as_bytes(), true);
                    }
                }
            }
            SedKind::Block(inner) => {
                let mut inner_deleted = false;
                let mut inner_printed = false;
                let mut inner_changed = false;
                let mut inner_after = Vec::new();
                let mut inner_before = Vec::new();
                sed_run_cmds(ctx, inner, line_idx, total, extended, out, pattern, &mut inner_deleted, &mut inner_printed, &mut inner_changed, &mut inner_after, &mut inner_before, quit, range_active);
                if inner_deleted { *deleted = true; }
                if inner_printed { *printed_manual = true; }
                if inner_changed { *changed = true; }
                extra_after.extend(inner_after);
                extra_before.extend(inner_before);
            }
        }
    }
}

fn sed_process(cmds: &[SedCmd], text: &str, quiet: bool, extended: bool, ctx: &mut UtilCtx) -> (String, String) {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let trailing_nl = text.ends_with('\n');
    if trailing_nl || text.is_empty() { lines.pop(); }
    let total = lines.len();
    let mut out = String::new();
    let mut err = String::new();
    let mut quit = false;
    let mut range_active: HashMap<usize, bool> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        let idx = i + 1;
        let mut pattern = line.clone();
        let mut deleted = false;
        let mut printed_manual = false;
        let mut changed = false;
        let mut extra_after: Vec<String> = Vec::new();
        let mut extra_before: Vec<String> = Vec::new();
        sed_run_cmds(ctx, cmds, idx, total, extended, &mut out, &mut pattern, &mut deleted, &mut printed_manual, &mut changed, &mut extra_after, &mut extra_before, &mut quit, &mut range_active);

        let _ = changed;
        let is_unterminated_last = idx == total && !trailing_nl;
        let nl = if is_unterminated_last { "" } else { "\n" };
        for t in extra_before { out.push_str(&t); out.push_str(nl); }
        if !deleted {
            if !quiet {
                out.push_str(&pattern);
                out.push_str(nl);
            }
        }
        for t in extra_after { out.push_str(&t); out.push_str(nl); }
        if quit { break; }
    }
    (out, err)
}

// ===========================================================================
// cat
// ===========================================================================

fn cat(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut number = false;
    let mut number_nonblank = false;
    let mut squeeze = false;
    let mut show_ends = false;
    let mut show_tabs = false;
    let mut files = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" { end_opts = true; continue; }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'n' => number = true,
                    'b' => number_nonblank = true,
                    's' => squeeze = true,
                    'E' => show_ends = true,
                    'T' => show_tabs = true,
                    'A' => { show_ends = true; show_tabs = true; }
                    'u' => {}
                    _ => return UtilOutput::err(1, format!("cat: invalid option -- '{c}'\n")),
                }
            }
        } else { files.push(a.clone()); }
    }
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("cat: {f}: {msg}\n"));
    }
    let mut out = String::new();
    let mut line_no = 0usize;
    let mut prev_blank = false;
    for (_name, data) in inputs {
        let text = String::from_utf8_lossy(&data);
        let ends_nl = text.ends_with('\n');
        let mut parts: Vec<&str> = text.split('\n').collect();
        if ends_nl { parts.pop(); }
        if text.is_empty() { parts.clear(); }
        let nparts = parts.len();
        for (pi, part) in parts.into_iter().enumerate() {
            let blank = part.is_empty();
            if squeeze && blank && prev_blank { continue; }
            prev_blank = blank;
            let mut line = part.to_string();
            if show_tabs { line = line.replace('\t', "^I"); }
            if show_ends { line.push('$'); }
            let nl = if pi + 1 == nparts && !ends_nl { "" } else { "\n" };
            if number || (number_nonblank && !blank) {
                line_no += 1;
                out.push_str(&format!("{:6}\t{}{}", line_no, line, nl));
            } else {
                out.push_str(&line);
                out.push_str(nl);
            }
        }
    }
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status }
}

// ===========================================================================
// wc
// ===========================================================================

fn wc(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut show_l = false;
    let mut show_w = false;
    let mut show_c = false;
    let mut show_m = false;
    let mut files = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" { end_opts = true; continue; }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'l' => show_l = true,
                    'w' => show_w = true,
                    'c' => show_c = true,
                    'm' => show_m = true,
                    _ => return UtilOutput::err(1, format!("wc: invalid option -- '{c}'\n")),
                }
            }
        } else { files.push(a.clone()); }
    }
    if !show_l && !show_w && !show_c && !show_m {
        show_l = true; show_w = true; show_c = true;
    }
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("wc: {f}: {msg}\n"));
    }
    let mut rows: Vec<(usize, usize, usize, usize, String)> = Vec::new();
    let mut total = (0usize, 0usize, 0usize, 0usize);
    for (name, data) in &inputs {
        let text = String::from_utf8_lossy(data);
        let lines = data.iter().filter(|&&b| b == b'\n').count();
        let words = text.split_whitespace().count();
        let bytes = data.len();
        let chars = text.chars().count();
        rows.push((lines, words, chars, bytes, name.clone()));
        total.0 += lines; total.1 += words; total.2 += chars; total.3 += bytes;
    }
    let counts_len = [show_l, show_w, show_m, show_c].iter().filter(|x| **x).count();
    let files_given = !files.is_empty();
    let show_total = files_given && files.len() > 1;
    let width: usize = if !files_given && counts_len > 1 {
        7
    } else if rows.len() <= 1 && counts_len == 1 {
        0
    } else {
        let mut maxv = 1usize;
        for (l, w, ch, b, _) in &rows {
            for v in [*l, *w, *ch, *b] { maxv = maxv.max(v); }
        }
        if show_total {
            for v in [total.0, total.1, total.2, total.3] { maxv = maxv.max(v); }
        }
        maxv.to_string().len()
    };
    let fmt_row = |vals: &[usize], name: Option<&str>| -> String {
        let mut fields: Vec<String> = Vec::new();
        for (i, v) in vals.iter().enumerate() {
            let _ = i;
            if width == 0 { fields.push(v.to_string()); } else { fields.push(format!("{:>width$}", v, width = width)); }
        }
        let mut s = fields.join(" ");
        if let Some(n) = name { s.push(' '); s.push_str(n); }
        s.push('\n');
        s
    };
    let mut out = String::new();
    for (l, w, ch, b, name) in &rows {
        let mut vals = Vec::new();
        if show_l { vals.push(*l); }
        if show_w { vals.push(*w); }
        if show_m { vals.push(*ch); }
        if show_c { vals.push(*b); }
        let name_opt = if name == "-" { None } else { Some(name.as_str()) };
        out.push_str(&fmt_row(&vals, name_opt));
    }
    if show_total {
        let mut vals = Vec::new();
        if show_l { vals.push(total.0); }
        if show_w { vals.push(total.1); }
        if show_m { vals.push(total.2); }
        if show_c { vals.push(total.3); }
        out.push_str(&fmt_row(&vals, Some("total")));
    }
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status }
}

// ===========================================================================
// cut
// ===========================================================================

fn parse_cut_list(spec: &str) -> Vec<(usize, Option<usize>)> {
    let mut out = Vec::new();
    if spec.is_empty() { return out; }
    for part in spec.split(',') {
        if part.is_empty() { return Vec::new(); }
        if let Some(pos) = part.find('-') {
            let a = &part[..pos];
            let b = &part[pos + 1..];
            if b.contains('-') { return Vec::new(); }
            if a.is_empty() && b.is_empty() { return Vec::new(); }
            let start = if a.is_empty() {
                1
            } else {
                match a.parse::<usize>() {
                    Ok(n) if n >= 1 => n,
                    _ => return Vec::new(),
                }
            };
            let end = if b.is_empty() {
                None
            } else {
                match b.parse::<usize>() {
                    Ok(n) if n >= start => Some(n),
                    _ => return Vec::new(),
                }
            };
            out.push((start, end));
        } else {
            match part.parse::<usize>() {
                Ok(n) if n >= 1 => out.push((n, Some(n))),
                _ => return Vec::new(),
            }
        }
    }
    out
}
fn cut_selected(specs: &[(usize, Option<usize>)], idx: usize, complement: bool) -> bool {
    let mut sel = false;
    for (s, e) in specs {
        match e {
            Some(end) => if idx >= *s && idx <= *end { sel = true; },
            None => if idx >= *s { sel = true; },
        }
    }
    if complement { !sel } else { sel }
}

fn cut(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut mode_chars = false;
    let mut list_kind: Option<char> = None;
    let mut spec: Option<String> = None;
    let mut delim: Option<char> = None;
    let mut suppress = false;
    let mut complement = false;
    let mut files = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            if a == "--complement" {
                complement = true;
                i += 1;
                continue;
            }
            if a.starts_with("--") {
                return UtilOutput::err(1, format!("cut: unrecognized option '{a}'\n"));
            }
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            let mut consumed_next = false;
            while j < cs.len() {
                match cs[j] {
                    's' => suppress = true,
                    'c' | 'f' => {
                        if let Some(prev) = list_kind {
                            if prev != cs[j] {
                                return UtilOutput::err(1, "cut: only one type of list may be specified\n");
                            }
                        }
                        list_kind = Some(cs[j]);
                        mode_chars = cs[j] == 'c';
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            consumed_next = true;
                            args[i + 1].clone()
                        } else {
                            return UtilOutput::err(1, format!("cut: option requires an argument -- '{}'\n", cs[j]));
                        };
                        spec = Some(val);
                        j = cs.len();
                        break;
                    }
                    'd' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            consumed_next = true;
                            args[i + 1].clone()
                        } else {
                            return UtilOutput::err(1, "cut: option requires an argument -- 'd'\n");
                        };
                        let mut chars = val.chars();
                        match (chars.next(), chars.next()) {
                            (Some(c), None) => delim = Some(c),
                            _ => return UtilOutput::err(1, "cut: the delimiter must be a single character\n"),
                        }
                        j = cs.len();
                        break;
                    }
                    c => return UtilOutput::err(1, format!("cut: invalid option -- '{c}'\n")),
                }
                j += 1;
            }
            i += 1;
            if consumed_next { i += 1; }
            continue;
        }
        files.push(a.clone());
        i += 1;
    }
    let Some(spec) = spec else { return UtilOutput::err(1, "cut: you must specify a list of bytes, characters, or fields\n"); };
    if delim.is_some() && list_kind != Some('f') {
        return UtilOutput::err(1, "cut: an input delimiter may be specified only when operating on fields\n");
    }
    if suppress && list_kind != Some('f') {
        return UtilOutput::err(1, "cut: suppressing non-delimited lines makes sense only when operating on fields\n");
    }
    let specs = parse_cut_list(&spec);
    if specs.is_empty() {
        return UtilOutput::err(1, format!("cut: invalid byte, character or field list\n"));
    }
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("cut: {f}: {msg}\n"));
    }
    let mut out = String::new();
    for (_name, data) in inputs {
        let text = String::from_utf8_lossy(&data);
        let ends = text.ends_with('\n');
        let mut lines: Vec<&str> = text.split('\n').collect();
        if ends { lines.pop(); }
        if text.is_empty() { lines.clear(); }
        for line in lines {
            if mode_chars {
                let chars: Vec<char> = line.chars().collect();
                let s: String = chars.iter().enumerate().filter(|(i, _)| cut_selected(&specs, i + 1, complement)).map(|(_, c)| *c).collect();
                out.push_str(&s);
                out.push('\n');
            } else {
                let d = delim.unwrap_or('\t');
                if !line.contains(d) {
                    if !suppress { out.push_str(line); out.push('\n'); }
                    continue;
                }
                let fields: Vec<&str> = line.split(d).collect();
                let sel: Vec<&str> = fields.iter().enumerate().filter(|(i, _)| cut_selected(&specs, i + 1, complement)).map(|(_, f)| *f).collect();
                out.push_str(&sel.join(&d.to_string()));
                out.push('\n');
            }
        }
    }
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status }
}

// ===========================================================================
// sort
// ===========================================================================

fn sort_key_fields<'a>(line: &'a str, delim: Option<char>, start: usize, end: Option<usize>) -> String {
    let s = start.saturating_sub(1);
    if let Some(d) = delim {
        let fields: Vec<&str> = line.split(d).collect();
        if s >= fields.len() { return String::new(); }
        let e = end.unwrap_or(fields.len()).min(fields.len());
        if s >= e { return String::new(); }
        return fields[s..e].join(&d.to_string());
    }
    let fields: Vec<&str> = line.split_whitespace().collect();
    if s >= fields.len() { return String::new(); }
    let e = end.unwrap_or(fields.len()).min(fields.len());
    if s >= e { return String::new(); }
    fields[s..e].join(" ")
}

fn leading_number(s: &str) -> f64 {
    let t = s.trim_start();
    let mut end = 0usize;
    let b = t.as_bytes();
    if end < b.len() && (b[end] == b'-' || b[end] == b'+') { end += 1; }
    let mut has_digit = false;
    while end < b.len() && b[end].is_ascii_digit() { end += 1; has_digit = true; }
    if end < b.len() && b[end] == b'.' {
        let mut e2 = end + 1;
        while e2 < b.len() && b[e2].is_ascii_digit() { e2 += 1; has_digit = true; }
        end = e2;
    }
    if !has_digit { return 0.0; }
    t[..end].parse::<f64>().unwrap_or(0.0)
}

#[derive(Clone, Debug)]
struct SortKey {
    start: usize,
    end: Option<usize>,
    numeric: bool,
    reverse: Option<bool>,
    fold: bool,
    ignore_blanks: bool,
}

fn parse_sort_pos(spec: &str) -> Result<(usize, String), String> {
    let bytes = spec.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; }
    if i == 0 {
        return Err(format!("invalid field specification `{spec}'"));
    }
    let field: usize = spec[..i].parse().map_err(|_| format!("invalid field specification `{spec}'"))?;
    if field == 0 {
        return Err(format!("invalid field specification `{spec}'"));
    }
    if i < bytes.len() && bytes[i] == b'.' {
        return Err(format!("character offsets are not supported in `{spec}'"));
    }
    Ok((field, spec[i..].to_string()))
}

fn parse_sort_key(s: &str) -> Result<SortKey, String> {
    let mut parts = s.split(',');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    if parts.next().is_some() {
        return Err(format!("invalid field specification `{s}'"));
    }
    let (start, mut opts) = parse_sort_pos(first)?;
    let end = if let Some(espec) = second {
        let (e, eopts) = parse_sort_pos(espec)?;
        opts.push_str(&eopts);
        Some(e)
    } else {
        None
    };
    let mut key = SortKey {
        start,
        end,
        numeric: false,
        reverse: None,
        fold: false,
        ignore_blanks: false,
    };
    for c in opts.chars() {
        match c {
            'n' => key.numeric = true,
            'r' => key.reverse = Some(true),
            'f' => key.fold = true,
            'b' => key.ignore_blanks = true,
            _ => return Err(format!("invalid field specification `{s}'")),
        }
    }
    Ok(key)
}

fn sort(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut reverse = false;
    let mut numeric = false;
    let mut unique = false;
    let mut check = false;
    let mut fold = false;
    let mut ignore_blanks = false;
    let mut stable = false;
    let mut delim: Option<char> = None;
    let mut keys: Vec<SortKey> = Vec::new();
    let mut files = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" { end_opts = true; i += 1; continue; }
        if !end_opts && (a == "-t" || a == "-k" || a == "-o") {
            let opt = a.clone();
            if opt == "-o" {
                return UtilOutput::err(2, "sort: option '-o' is not supported\n");
            }
            i += 1;
            if i >= args.len() {
                return UtilOutput::err(2, format!("sort: option requires an argument -- '{}'\n", &opt[1..]));
            }
            let val = args[i].clone();
            match opt.as_str() {
                "-t" => match val.chars().next() {
                    Some(c) => delim = Some(c),
                    None => return UtilOutput::err(2, "sort: empty tab\n"),
                },
                "-k" => match parse_sort_key(&val) {
                    Ok(k) => keys.push(k),
                    Err(e) => return UtilOutput::err(2, format!("sort: {e}\n")),
                },
                _ => return UtilOutput::err(2, format!("sort: option requires an argument -- '{}'\n", &opt[1..])),
            }
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("-k") && a.len() > 2 {
            match parse_sort_key(&a[2..]) {
                Ok(k) => keys.push(k),
                Err(e) => return UtilOutput::err(2, format!("sort: {e}\n")),
            }
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("-t") && a.len() > 2 {
            delim = a[2..].chars().next();
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(2, format!("sort: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'r' => reverse = true,
                    'n' => numeric = true,
                    'u' => unique = true,
                    'c' => check = true,
                    'f' => fold = true,
                    'b' => ignore_blanks = true,
                    's' => stable = true,
                    _ => return UtilOutput::err(2, format!("sort: invalid option -- '{c}'\n")),
                }
            }
            i += 1;
            continue;
        }
        files.push(a.clone());
        i += 1;
    }
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("sort: cannot read: {f}: {msg}\n"));
    }
    let status = if status != 0 { 2 } else { 0 };
    if !err.is_empty() {
        return UtilOutput { stdout: Vec::new(), stderr: err.into_bytes(), status: 2 };
    }
    let mut lines: Vec<String> = Vec::new();
    for (_name, data) in inputs {
        let text = String::from_utf8_lossy(&data);
        let ends = text.ends_with('\n');
        let mut parts: Vec<&str> = text.split('\n').collect();
        if ends { parts.pop(); }
        if text.is_empty() { parts.clear(); }
        for p in parts { lines.push(p.to_string()); }
    }

    let transform = |k: &str, fold_key: bool, blanks_key: bool| -> String {
        let mut k = k.to_string();
        if blanks_key { k = k.trim_start().to_string(); }
        if fold_key { k = k.to_lowercase(); }
        k
    };
    let key_text = |line: &str, key: &SortKey| -> String {
        sort_key_fields(line, delim, key.start, key.end)
    };
    let compare_key = |a: &str, b: &str, key: &SortKey| -> std::cmp::Ordering {
        let sa = transform(&key_text(a, key), key.fold || fold, key.ignore_blanks || ignore_blanks);
        let sb = transform(&key_text(b, key), key.fold || fold, key.ignore_blanks || ignore_blanks);
        let mut ord = if key.numeric || numeric {
            let na = leading_number(&sa);
            let nb = leading_number(&sb);
            na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            sa.cmp(&sb)
        };
        if key.reverse.unwrap_or(reverse) {
            ord = ord.reverse();
        }
        ord
    };
    let compare_primary = |a: &str, b: &str| -> std::cmp::Ordering {
        if keys.is_empty() {
            let sa = transform(a, fold, ignore_blanks);
            let sb = transform(b, fold, ignore_blanks);
            let mut ord = if numeric {
                let na = leading_number(&sa);
                let nb = leading_number(&sb);
                na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                sa.cmp(&sb)
            };
            if reverse { ord = ord.reverse(); }
            return ord;
        }
        for key in &keys {
            let ord = compare_key(a, b, key);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        std::cmp::Ordering::Equal
    };
    let cmp = |a: &str, b: &str| -> std::cmp::Ordering {
        let ord = compare_primary(a, b);
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
        if stable {
            return std::cmp::Ordering::Equal;
        }
        let mut tail = a.cmp(b);
        if reverse { tail = tail.reverse(); }
        tail
    };
    if check {
        if !err.is_empty() {
            return UtilOutput { stdout: Vec::new(), stderr: err.into_bytes(), status: 2 };
        }
        let sorted = lines.windows(2).all(|w| cmp(&w[0], &w[1]) != std::cmp::Ordering::Greater);
        return UtilOutput { stdout: Vec::new(), stderr: if sorted { Vec::new() } else { b"sort: disorder\n".to_vec() }, status: if sorted { 0 } else { 1 } };
    }
    lines.sort_by(|a, b| cmp(a, b));
    if unique {
        let mut out: Vec<String> = Vec::new();
        for l in lines {
            if let Some(last) = out.last() {
                if compare_primary(last, &l) == std::cmp::Ordering::Equal { continue; }
            }
            out.push(l);
        }
        lines = out;
    }
    let mut out = String::new();
    for l in lines { out.push_str(&l); out.push('\n'); }
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status }
}

// ===========================================================================
// uniq
// ===========================================================================

fn uniq(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut count = false;
    let mut repeated = false;
    let mut unique_only = false;
    let mut ignore_case = false;
    let mut skip_fields = 0usize;
    let mut skip_chars = 0usize;
    let mut files = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && (a == "-f" || a == "-s" || a.starts_with("-f") || a.starts_with("-s")) && a.len() > 1 {
            if a.starts_with("--") {
                return UtilOutput::err(1, format!("uniq: unrecognized option '{a}'\n"));
            }
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            while j < cs.len() {
                match cs[j] {
                    'c' => count = true,
                    'd' => repeated = true,
                    'u' => unique_only = true,
                    'i' => ignore_case = true,
                    'f' | 's' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            i += 1;
                            args[i].clone()
                        } else {
                            return UtilOutput::err(1, format!("uniq: option requires an argument -- '{}'\n", cs[j]));
                        };
                        let n = match val.parse::<usize>() {
                            Ok(n) => n,
                            Err(_) => return UtilOutput::err(1, format!("uniq: invalid number of fields to skip: '{val}'\n")),
                        };
                        if cs[j] == 'f' { skip_fields = n; } else { skip_chars = n; }
                        j = cs.len();
                        break;
                    }
                    c => return UtilOutput::err(1, format!("uniq: invalid option -- '{c}'\n")),
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'c' => count = true,
                    'd' => repeated = true,
                    'u' => unique_only = true,
                    'i' => ignore_case = true,
                    _ => return UtilOutput::err(1, format!("uniq: invalid option -- '{c}'\n")),
                }
            }
            i += 1;
            continue;
        }
        files.push(a.clone());
        i += 1;
    }
    if files.len() > 2 {
        return UtilOutput::err(1, format!("uniq: extra operand '{}'\n", files[2]));
    }
    let output_file = if files.len() == 2 { Some(files.remove(1)) } else { None };
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("uniq: {f}: {msg}\n"));
    }
    let mut lines: Vec<String> = Vec::new();
    for (_n, data) in inputs {
        let text = String::from_utf8_lossy(&data);
        let ends = text.ends_with('\n');
        let mut parts: Vec<&str> = text.split('\n').collect();
        if ends { parts.pop(); }
        if text.is_empty() { parts.clear(); }
        for p in parts { lines.push(p.to_string()); }
    }
    let key_of = |line: &str| -> String {
        let mut s = line;
        for _ in 0..skip_fields {
            s = s.trim_start();
            if let Some(pos) = s.find(|c: char| c.is_whitespace()) { s = &s[pos..]; } else { s = ""; break; }
        }
        if skip_chars > 0 {
            let cs: Vec<char> = s.chars().collect();
            s = &s[s.len() - cs[skip_chars.min(cs.len())..].iter().collect::<String>().len()..];
        }
        if ignore_case { s.to_lowercase() } else { s.to_string() }
    };
    let mut out = String::new();
    let mut idx = 0usize;
    while idx < lines.len() {
        let key = key_of(&lines[idx]);
        let mut end = idx + 1;
        while end < lines.len() && key_of(&lines[end]) == key { end += 1; }
        let n = end - idx;
        let emit = if repeated && unique_only { false } else if repeated { n > 1 } else if unique_only { n == 1 } else { true };
        if emit {
            if count {
                out.push_str(&format!("{:7} {}\n", n, lines[idx]));
            } else {
                out.push_str(&lines[idx]);
                out.push('\n');
            }
        }
        idx = end;
    }
    if let Some(path) = output_file {
        if let Err(e) = ctx.vfs.borrow_mut().write_file(&path, out.as_bytes(), false) {
            err.push_str(&format!("uniq: {path}: {e}\n"));
            return UtilOutput { stdout: Vec::new(), stderr: err.into_bytes(), status: 1 };
        }
        return UtilOutput { stdout: Vec::new(), stderr: err.into_bytes(), status };
    }
    UtilOutput { stdout: out.into_bytes(), stderr: err.into_bytes(), status }
}

// ===========================================================================
// tr
// ===========================================================================

fn tr_expand_set(spec: &str) -> Vec<u8> {
    let decoded = decode_escapes(spec);
    let cs: Vec<char> = decoded.chars().collect();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0usize;
    while i < cs.len() {
        if i + 2 < cs.len() && cs[i + 1] == '-' && cs[i] <= cs[i + 2] {
            let a = cs[i] as u8;
            let b = cs[i + 2] as u8;
            let mut x = a;
            while x <= b { out.push(x); if x == 255 { break; } x += 1; }
            i += 3;
        } else {
            let mut buf = [0u8; 4];
            let enc = cs[i].encode_utf8(&mut buf);
            out.extend_from_slice(enc.as_bytes());
            i += 1;
        }
    }
    out
}

fn tr(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut delete = false;
    let mut squeeze = false;
    let mut complement = false;
    let mut truncate = false;
    let mut sets = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" && sets.is_empty() {
            for c in a[1..].chars() {
                match c {
                    'd' => delete = true,
                    's' => squeeze = true,
                    'c' | 'C' => complement = true,
                    't' => truncate = true,
                    _ => return UtilOutput::err(1, format!("tr: invalid option -- '{c}'\n")),
                }
            }
        } else { sets.push(a.clone()); }
    }
    if sets.is_empty() {
        return UtilOutput::err(1, "tr: missing operand\n");
    }
    if sets.len() > 2 {
        return UtilOutput::err(1, format!("tr: extra operand '{}'\n", sets[2]));
    }
    if delete && squeeze {
        if sets.len() < 2 {
            return UtilOutput::err(1, "tr: missing operand\n");
        }
    } else if delete {
        if sets.len() > 1 {
            return UtilOutput::err(1, format!("tr: extra operand '{}'\n", sets[1]));
        }
    } else if !squeeze && sets.len() < 2 {
        return UtilOutput::err(1, "tr: missing operand\n");
    }
    let set1 = sets.get(0).map(|s| tr_expand_set(s)).unwrap_or_default();
    let set2 = sets.get(1).map(|s| tr_expand_set(s)).unwrap_or_default();
    let mut map: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut in_set: [bool; 256] = [false; 256];
    for &b in &set1 { in_set[b as usize] = true; }
    if complement {
        for i in 0..256 { in_set[i] = !in_set[i]; }
    }
    let input = ctx.stdin.clone();
    let mut out: Vec<u8> = Vec::new();
    if delete {
        for &b in &input {
            if !in_set[b as usize] { out.push(b); }
        }
        if squeeze {
            let mut squeeze_set = [false; 256];
            for &b in &set2 { squeeze_set[b as usize] = true; }
            let mut squeezed: Vec<u8> = Vec::with_capacity(out.len());
            let mut prev: Option<u8> = None;
            for b in out {
                if prev == Some(b) && squeeze_set[b as usize] { continue; }
                squeezed.push(b);
                prev = Some(b);
            }
            out = squeezed;
        }
    } else if sets.len() >= 2 && !squeeze {
        // mapping
        let mut idx = 0usize;
        for i in 0..256 {
            if in_set[i] {
                if idx < set2.len() {
                    map[i] = set2[idx];
                } else if !truncate {
                    map[i] = *set2.last().unwrap_or(&(i as u8));
                }
                idx += 1;
            }
        }
        for &b in &input { out.push(map[b as usize]); }
    } else if sets.len() >= 2 && squeeze {
        // map then squeeze
        let mut idx = 0usize;
        for i in 0..256 {
            if in_set[i] {
                if idx < set2.len() { map[i] = set2[idx]; } else { map[i] = *set2.last().unwrap_or(&(i as u8)); }
                idx += 1;
            }
        }
        let squeeze_set: [bool; 256] = {
            let mut s = [false; 256];
            for &b in &set2 { s[b as usize] = true; }
            s
        };
        let mut prev: Option<u8> = None;
        for &b in &input {
            let m = map[b as usize];
            if squeeze_set[m as usize] && prev == Some(m) { continue; }
            out.push(m);
            prev = Some(m);
        }
    } else if squeeze {
        let mut prev: Option<u8> = None;
        for &b in &input {
            if in_set[b as usize] && prev == Some(b) { continue; }
            out.push(b);
            prev = Some(b);
        }
    } else {
        out = input;
    }
    UtilOutput { stdout: out, stderr: Vec::new(), status: 0 }
}

// ===========================================================================
// head / tail
// ===========================================================================

fn head_tail(args: &[String], ctx: &mut UtilCtx, is_head: bool) -> UtilOutput {
    let prog = if is_head { "head" } else { "tail" };
    let mut lines: Option<usize> = Some(10);
    let mut bytes: Option<usize> = None;
    let mut from_start: Option<usize> = None;
    let mut quiet = false;
    let mut verbose = false;
    let mut files = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    let mut apply_lines = |val: &str, lines: &mut Option<usize>, bytes: &mut Option<usize>, from_start: &mut Option<usize>| -> Result<(), String> {
        if let Some(rest) = val.strip_prefix('+') {
            let n = rest.parse::<usize>().map_err(|_| format!("{prog}: invalid number of lines: '{val}'"))?;
            *from_start = Some(n);
            *lines = None;
            *bytes = None;
        } else if val.starts_with('-') && val.len() > 1 {
            return Err(format!("{prog}: invalid number of lines: '{val}'"));
        } else {
            let n = val.parse::<usize>().map_err(|_| format!("{prog}: invalid number of lines: '{val}'"))?;
            *lines = Some(n);
            *bytes = None;
            *from_start = None;
        }
        Ok(())
    };
    let mut apply_bytes = |val: &str, lines: &mut Option<usize>, bytes: &mut Option<usize>, from_start: &mut Option<usize>| -> Result<(), String> {
        let raw = val.strip_prefix('+').unwrap_or(val);
        if raw.starts_with('-') && raw.len() > 1 {
            return Err(format!("{prog}: invalid number of bytes: '{val}'"));
        }
        let n = raw.parse::<usize>().map_err(|_| format!("{prog}: invalid number of bytes: '{val}'"))?;
        *bytes = Some(n);
        *lines = None;
        *from_start = None;
        Ok(())
    };
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && (a == "-n" || a == "-c") {
            let opt = a.clone();
            if i + 1 >= args.len() {
                return UtilOutput::err(1, format!("{prog}: option requires an argument -- '{}'\n", &opt[1..]));
            }
            let val = args[i + 1].clone();
            let res = if opt == "-n" {
                apply_lines(&val, &mut lines, &mut bytes, &mut from_start)
            } else {
                apply_bytes(&val, &mut lines, &mut bytes, &mut from_start)
            };
            if let Err(e) = res { return UtilOutput::err(1, format!("{e}\n")); }
            i += 2;
            continue;
        }
        if !end_opts && a.starts_with("-n") && a.len() > 2 {
            let val = &a[2..];
            if let Err(e) = apply_lines(val, &mut lines, &mut bytes, &mut from_start) {
                return UtilOutput::err(1, format!("{e}\n"));
            }
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("-c") && a.len() > 2 {
            let val = &a[2..];
            if let Err(e) = apply_bytes(val, &mut lines, &mut bytes, &mut from_start) {
                return UtilOutput::err(1, format!("{e}\n"));
            }
            i += 1;
            continue;
        }
        if !end_opts && (a == "-q" || a == "--quiet" || a == "--silent") {
            quiet = true;
            i += 1;
            continue;
        }
        if !end_opts && (a == "-v" || a == "--verbose") {
            verbose = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("{prog}: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let ch = a[1..].chars().next().unwrap_or('-');
            return UtilOutput::err(1, format!("{prog}: invalid option -- '{ch}'\n"));
        }
        files.push(a.clone());
        i += 1;
    }
    let (inputs, read_errors, status) = read_inputs(&files, ctx);
    let mut err = String::new();
    for (f, msg) in &read_errors {
        err.push_str(&format!("{prog}: cannot open '{f}' for reading: {msg}\n"));
    }
    let mut out: Vec<u8> = Vec::new();
    let show_headers = !quiet && (verbose || files.len() > 1);
    let mut first = true;
    for (name, data) in inputs {
        if show_headers {
            if !first { out.extend_from_slice(b"\n"); }
            out.extend_from_slice(format!("==> {} <==\n", name).as_bytes());
        }
        first = false;
        if let Some(n) = bytes {
            if is_head {
                out.extend_from_slice(&data[..n.min(data.len())]);
            } else {
                let start = data.len().saturating_sub(n);
                out.extend_from_slice(&data[start..]);
            }
        } else {
            let text = String::from_utf8_lossy(&data);
            let ends = text.ends_with('\n');
            let mut parts: Vec<&str> = text.split('\n').collect();
            if ends { parts.pop(); }
            if text.is_empty() { parts.clear(); }
            let plen = parts.len();
            let emit_line = |out: &mut Vec<u8>, idx: usize, p: &str| {
                out.extend_from_slice(p.as_bytes());
                if !(idx + 1 == plen && !ends && plen > 0) { out.push(b'\n'); }
            };
            if let Some(n) = from_start {
                let start = n.saturating_sub(1).min(parts.len());
                for (idx, p) in parts.iter().enumerate().skip(start) { emit_line(&mut out, idx, p); }
            } else {
                let n = lines.unwrap_or(10);
                if is_head {
                    for (idx, p) in parts.iter().enumerate().take(n) { emit_line(&mut out, idx, p); }
                } else {
                    let start = parts.len().saturating_sub(n);
                    for (idx, p) in parts.iter().enumerate().skip(start) { emit_line(&mut out, idx, p); }
                }
            }
        }
    }
    UtilOutput { stdout: out, stderr: err.into_bytes(), status }
}

// ===========================================================================
// seq
// ===========================================================================

fn seq(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
    let mut equal_width = false;
    let mut sep = "\n".to_string();
    let mut nums = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let numeric_operand = a.parse::<f64>().map(|v| v.is_finite()).unwrap_or(false);
            if !numeric_operand {
                if a == "-w" || a == "--equal-width" {
                    equal_width = true;
                    i += 1;
                    continue;
                }
                if a == "-s" || a == "--separator" {
                    i += 1;
                    if i >= args.len() {
                        return UtilOutput::err(1, "seq: option requires an argument -- 's'\n");
                    }
                    sep = args[i].clone();
                    i += 1;
                    continue;
                }
                if let Some(rest) = a.strip_prefix("-s") {
                    sep = rest.to_string();
                    i += 1;
                    continue;
                }
                if let Some(rest) = a.strip_prefix("--separator=") {
                    sep = rest.to_string();
                    i += 1;
                    continue;
                }
                if a.starts_with("--") {
                    return UtilOutput::err(1, format!("seq: unrecognized option '{a}'\n"));
                }
                let ch = a[1..].chars().next().unwrap_or('-');
                return UtilOutput::err(1, format!("seq: invalid option -- '{ch}'\n"));
            }
        }
        nums.push(a.clone());
        i += 1;
    }
    if nums.is_empty() {
        return UtilOutput::err(1, "seq: missing operand\n");
    }
    if nums.len() > 3 {
        return UtilOutput::err(1, format!("seq: extra operand '{}'\n", nums[3]));
    }
    for n in &nums {
        if n.parse::<f64>().map(|v| v.is_finite()).unwrap_or(false) == false {
            return UtilOutput::err(1, format!("seq: invalid floating point argument: '{n}'\n"));
        }
    }
    let (first, step, last): (f64, f64, f64) = match nums.len() {
        1 => (1.0, 1.0, nums[0].parse().unwrap_or(0.0)),
        2 => (nums[0].parse().unwrap_or(0.0), 1.0, nums[1].parse().unwrap_or(0.0)),
        _ => (nums[0].parse().unwrap_or(0.0), nums[1].parse().unwrap_or(1.0), nums[2].parse().unwrap_or(0.0)),
    };
    if step == 0.0 { return UtilOutput::err(1, "seq: invalid zero increment value: '0'\n"); }
    let is_int = nums.iter().all(|n| !n.contains('.') && !n.contains('e') && !n.contains('E'));
    let mut vals: Vec<String> = Vec::new();
    let mut x = first;
    let mut guard = 0usize;
    if step > 0.0 {
        while x <= last + 1e-9 && guard < 2_000_000 {
            vals.push(if is_int { format!("{}", x.round() as i64) } else { format!("{}", x) });
            x += step;
            guard += 1;
        }
    } else {
        while x >= last - 1e-9 && guard < 2_000_000 {
            vals.push(if is_int { format!("{}", x.round() as i64) } else { format!("{}", x) });
            x += step;
            guard += 1;
        }
    }
    if equal_width && !vals.is_empty() {
        let width = vals.iter().map(|s| s.trim_start_matches('-').len()).max().unwrap_or(1);
        vals = vals.into_iter().map(|s| {
            if let Some(rest) = s.strip_prefix('-') { format!("-{:0>width$}", rest, width = width) } else { format!("{:0>width$}", s, width = width) }
        }).collect();
    }
    let out = if vals.is_empty() { String::new() } else { format!("{}{}", vals.join(&sep), "\n") };
    UtilOutput { stdout: out.into_bytes(), stderr: Vec::new(), status: 0 }
}

// ===========================================================================
// echo / printf
// ===========================================================================

fn echo(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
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
        let decoded = decode_escapes(&text);
        // \c suppresses further output and the trailing newline
        if text.contains("\\c") {
            newline = false;
        }
        text = decoded;
    }
    let mut out = text.into_bytes();
    if newline { out.push(b'\n'); }
    UtilOutput { stdout: out, stderr: Vec::new(), status: 0 }
}

fn printf_util(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
    if args.is_empty() {
        return UtilOutput::err(2, "printf: usage: printf [-v var] format [arguments]\n");
    }
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            break;
        }
        if a.starts_with('-') && a.len() > 1 && a != "-" {
            if a == "-v" {
                return UtilOutput::err(2, "printf: option '-v' is not supported by this utility\n");
            }
            return UtilOutput::err(2, format!("printf: {a}: invalid option\n"));
        }
        break;
    }
    if i >= args.len() {
        return UtilOutput::err(2, "printf: usage: printf [-v var] format [arguments]\n");
    }
    let fmt = args[i].clone();
    let rest = &args[i + 1..];
    let out = shell_printf(&fmt, rest);
    UtilOutput { stdout: out.into_bytes(), stderr: Vec::new(), status: 0 }
}

fn pwd_util(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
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
            return UtilOutput::err(2, format!("pwd: invalid option -- '{ch}'\n"));
        }
        // GNU pwd accepts and ignores operands.
        break;
    }
    let p = ctx.vfs.borrow().cwd().to_string();
    UtilOutput { stdout: format!("{p}\n").into_bytes(), ..Default::default() }
}

fn sleep(args: &[String]) -> UtilOutput {
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let ch = a[1..].chars().next().unwrap_or('-');
            return UtilOutput::err(1, format!("sleep: invalid option -- '{ch}'\n"));
        }
        break;
    }
    if i >= args.len() {
        return UtilOutput::err(1, "sleep: missing operand\n");
    }
    for a in &args[i..] {
        let (num, mult) = match a.chars().last() {
            Some('s') => (&a[..a.len() - 1], 1.0),
            Some('m') => (&a[..a.len() - 1], 60.0),
            Some('h') => (&a[..a.len() - 1], 3600.0),
            Some('d') => (&a[..a.len() - 1], 86400.0),
            _ => (a.as_str(), 1.0),
        };
        match num.parse::<f64>() {
            Ok(v) if v.is_finite() && v >= 0.0 && v * mult >= 0.0 => {}
            _ => return UtilOutput::err(1, format!("sleep: invalid time interval '{a}'\n")),
        }
    }
    UtilOutput::ok()
}

// ===========================================================================
// tee
// ===========================================================================

fn tee(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut append = false;
    let mut files = Vec::new();
    let mut output_error = "warn-nopipe".to_string();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--append" {
            append = true;
            continue;
        }
        if !end_opts && a == "--ignore-interrupts" {
            continue;
        }
        if !end_opts && a == "--output-error" {
            output_error = "warn-nopipe".to_string();
            continue;
        }
        if !end_opts {
            if let Some(mode) = a.strip_prefix("--output-error=") {
                match mode {
                    "warn" | "warn-nopipe" | "exit" | "exit-nopipe" => {
                        output_error = mode.to_string();
                        continue;
                    }
                    _ => {
                        return UtilOutput::err(
                            1,
                            format!(
                                "tee: invalid argument '{mode}' for '--output-error'\nValid arguments are:\n  - 'warn'\n  - 'warn-nopipe'\n  - 'exit'\n  - 'exit-nopipe'\n"
                            ),
                        );
                    }
                }
            }
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("tee: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'a' => append = true,
                    'i' => {}
                    'p' => output_error = "warn-nopipe".to_string(),
                    _ => return UtilOutput::err(1, format!("tee: invalid option -- '{c}'\n")),
                }
            }
        } else {
            files.push(a.clone());
        }
    }
    let data = ctx.stdin.clone();
    let mut err = Vec::new();
    let mut status = 0;
    let fail_fast = output_error.starts_with("exit");
    for f in &files {
        if f == "/dev/stdout" {
            ctx.stdout_out.extend_from_slice(&data);
            continue;
        }
        if f == "/dev/stderr" {
            ctx.stderr_out.extend_from_slice(&data);
            continue;
        }
        if let Err(e) = ctx.vfs.borrow_mut().write_file(f, &data, append) {
            err.extend_from_slice(format!("tee: {f}: {e}\n").as_bytes());
            status = 1;
            if fail_fast {
                return UtilOutput { stdout: Vec::new(), stderr: err, status };
            }
        }
    }
    UtilOutput { stdout: data, stderr: err, status }
}

// ===========================================================================
// basename / dirname
// ===========================================================================

fn basename(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
    let mut multiple = false;
    let mut suffix: Option<String> = None;
    let mut zero = false;
    let mut operands = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a == "--multiple" {
            multiple = true;
            i += 1;
            continue;
        }
        if !end_opts && a == "--zero" {
            zero = true;
            i += 1;
            continue;
        }
        if !end_opts && a == "--suffix" {
            i += 1;
            if i >= args.len() {
                return UtilOutput::err(1, "basename: option '--suffix' requires an argument\n");
            }
            suffix = Some(args[i].clone());
            multiple = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--suffix=") {
            suffix = Some(a["--suffix=".len()..].to_string());
            multiple = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("basename: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            while j < cs.len() {
                match cs[j] {
                    'a' => multiple = true,
                    'z' => zero = true,
                    's' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        if !rest.is_empty() {
                            suffix = Some(rest);
                        } else if i + 1 < args.len() {
                            i += 1;
                            suffix = Some(args[i].clone());
                        } else {
                            return UtilOutput::err(1, "basename: option requires an argument -- 's'\n");
                        }
                        multiple = true;
                        j = cs.len();
                        break;
                    }
                    c => return UtilOutput::err(1, format!("basename: invalid option -- '{c}'\n")),
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        operands.push(a.clone());
        i += 1;
    }
    if operands.is_empty() {
        return UtilOutput::err(1, "basename: missing operand\n");
    }
    let (names, final_suffix) = if multiple {
        (operands, suffix)
    } else if operands.len() == 1 {
        (operands, suffix)
    } else if operands.len() == 2 {
        if suffix.is_some() {
            return UtilOutput::err(1, format!("basename: extra operand '{}'\n", operands[1]));
        }
        (vec![operands[0].clone()], Some(operands[1].clone()))
    } else {
        return UtilOutput::err(1, format!("basename: extra operand '{}'\n", operands[2]));
    };
    let term = if zero { '\0' } else { '\n' };
    let mut out = String::new();
    for operand in names {
        let mut s = operand.trim_end_matches('/').to_string();
        if s.is_empty() {
            s = "/".to_string();
        }
        let mut name = if s == "/" {
            "/".to_string()
        } else {
            s.rsplit('/').next().unwrap_or(&s).to_string()
        };
        if let Some(suf) = &final_suffix {
            if name != *suf && name.ends_with(suf) {
                let new_len = name.len() - suf.len();
                name.truncate(new_len);
            }
        }
        out.push_str(&name);
        out.push(term);
    }
    UtilOutput { stdout: out.into_bytes(), ..Default::default() }
}

fn dirname(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
    let mut zero = false;
    let mut operands = Vec::new();
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && a == "--zero" {
            zero = true;
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("dirname: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'z' => zero = true,
                    _ => return UtilOutput::err(1, format!("dirname: invalid option -- '{c}'\n")),
                }
            }
            i += 1;
            continue;
        }
        operands.push(a.clone());
        i += 1;
    }
    if operands.is_empty() {
        return UtilOutput::err(1, "dirname: missing operand\n");
    }
    let term = if zero { '\0' } else { '\n' };
    let mut out = String::new();
    for orig in operands {
        let trimmed = orig.trim_end_matches('/');
        let result = if trimmed.is_empty() {
            "/".to_string()
        } else if let Some(pos) = trimmed.rfind('/') {
            let prefix = trimmed[..pos].trim_end_matches('/');
            if prefix.is_empty() { "/".to_string() } else { prefix.to_string() }
        } else {
            ".".to_string()
        };
        out.push_str(&result);
        out.push(term);
    }
    UtilOutput { stdout: out.into_bytes(), ..Default::default() }
}

// ===========================================================================
// ls / filesystem utilities
// ===========================================================================

fn ls_mode_string(kind: &str, mode: u32) -> String {
    let mut out = String::with_capacity(10);
    out.push(match kind {
        "dir" => 'd',
        "symlink" => 'l',
        _ => '-',
    });
    for shift in [6u32, 3, 0] {
        out.push(if mode & (4 << shift) != 0 { 'r' } else { '-' });
        out.push(if mode & (2 << shift) != 0 { 'w' } else { '-' });
        out.push(if mode & (1 << shift) != 0 { 'x' } else { '-' });
    }
    out
}

fn ls_epoch_parts(secs: u64) -> (i64, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32, (rem / 3_600) as u32, ((rem % 3_600) / 60) as u32)
}

fn ls_format_time(secs: u64, now: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d, hh, mm) = ls_epoch_parts(secs);
    let (now_y, _, _, _, _) = ls_epoch_parts(now);
    let mon = MONTHS[(m.saturating_sub(1) as usize).min(11)];
    if y == now_y {
        format!("{mon} {d:>2} {hh:02}:{mm:02}")
    } else {
        format!("{mon} {d:>2}  {y}")
    }
}

#[derive(Clone)]
struct LsRow {
    name: String,
    kind: String,
    mode: u32,
    size: usize,
    mtime: u64,
}

fn ls_long_lines(rows: &[LsRow], now: u64) -> Vec<String> {
    let width = rows.iter().map(|r| r.size.to_string().len()).max().unwrap_or(1);
    rows.iter()
        .map(|r| {
            format!(
                "{} 1 user user {:>width$} {} {}",
                ls_mode_string(&r.kind, r.mode),
                r.size,
                ls_format_time(r.mtime, now),
                r.name,
                width = width
            )
        })
        .collect()
}

fn ls(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut show_all = false;
    let mut long = false;
    let mut one_per_line = false;
    let mut operands = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'a' => show_all = true,
                    'l' => long = true,
                    '1' => one_per_line = true,
                    _ => return UtilOutput::err(2, format!("ls: invalid option -- '{c}'\n")),
                }
            }
        } else {
            operands.push(a.clone());
        }
    }
    let _ = one_per_line;
    if operands.is_empty() {
        operands.push(".".to_string());
    }

    let mut err = Vec::new();
    let mut status = 0;
    let mut file_operands: Vec<(String, LsRow)> = Vec::new();
    let mut dir_operands: Vec<(String, Vec<LsRow>)> = Vec::new();
    for p in &operands {
        match ctx.vfs.borrow().metadata(p) {
            Ok(m) if m.kind == "dir" => {
                let mut rows: Vec<LsRow> = Vec::new();
                if show_all {
                    for name in [".", ".."] {
                        let child = join_path(p, name);
                        let meta = ctx.vfs.borrow().metadata(&child).ok();
                        rows.push(LsRow {
                            name: name.to_string(),
                            kind: "dir".to_string(),
                            mode: meta.as_ref().map(|m| m.mode).unwrap_or(0o755),
                            size: meta.as_ref().map(|m| m.size).unwrap_or(0),
                            mtime: meta.as_ref().map(|m| m.mtime).unwrap_or(0),
                        });
                    }
                }
                match ctx.vfs.borrow().readdir(p) {
                    Ok(entries) => {
                        for e in entries {
                            if !show_all && e.name.starts_with('.') {
                                continue;
                            }
                            let child = join_path(p, &e.name);
                            let meta = ctx.vfs.borrow().lstat(&child).ok();
                            rows.push(LsRow {
                                name: e.name.clone(),
                                kind: meta.as_ref().map(|m| m.kind.to_string()).unwrap_or_else(|| e.kind.to_string()),
                                mode: meta.as_ref().map(|m| m.mode).unwrap_or(if e.kind == "dir" { 0o755 } else { 0o644 }),
                                size: meta.as_ref().map(|m| m.size).unwrap_or(e.size),
                                mtime: meta.as_ref().map(|m| m.mtime).unwrap_or(e.mtime),
                            });
                        }
                    }
                    Err(e) => {
                        err.extend_from_slice(format!("ls: cannot access '{p}': {}\n", vfs_error_reason(&e)).as_bytes());
                        status = 2;
                        continue;
                    }
                }
                dir_operands.push((p.clone(), rows));
            }
            Ok(m) => {
                let lm = ctx.vfs.borrow().lstat(p).ok();
                file_operands.push((
                    p.clone(),
                    LsRow {
                        name: p.clone(),
                        kind: lm.as_ref().map(|x| x.kind.to_string()).unwrap_or_else(|| m.kind.to_string()),
                        mode: lm.as_ref().map(|x| x.mode).unwrap_or(m.mode),
                        size: lm.as_ref().map(|x| x.size).unwrap_or(m.size),
                        mtime: lm.as_ref().map(|x| x.mtime).unwrap_or(m.mtime),
                    },
                ));
            }
            Err(e) => {
                err.extend_from_slice(format!("ls: cannot access '{p}': {}\n", vfs_error_reason(&e)).as_bytes());
                status = 2;
            }
        }
    }

    file_operands.sort_by(|a, b| a.0.cmp(&b.0));
    dir_operands.sort_by(|a, b| a.0.cmp(&b.0));
    let valid_count = file_operands.len() + dir_operands.len();
    let show_headers = valid_count > 1;
    let now = ctx.vfs.borrow().now();
    let mut sections: Vec<String> = Vec::new();

    if !file_operands.is_empty() {
        let rows: Vec<LsRow> = file_operands.into_iter().map(|(_, r)| r).collect();
        let mut section = String::new();
        if long {
            for line in ls_long_lines(&rows, now) {
                section.push_str(&line);
                section.push('\n');
            }
        } else {
            for r in rows {
                section.push_str(&r.name);
                section.push('\n');
            }
        }
        sections.push(section);
    }
    for (p, mut rows) in dir_operands {
        rows.sort_by(|a, b| {
            if a.name == "." {
                std::cmp::Ordering::Less
            } else if b.name == "." {
                std::cmp::Ordering::Greater
            } else if a.name == ".." {
                std::cmp::Ordering::Less
            } else if b.name == ".." {
                std::cmp::Ordering::Greater
            } else {
                a.name.cmp(&b.name)
            }
        });
        let mut section = String::new();
        if show_headers {
            section.push_str(&format!("{p}:\n"));
        }
        if long {
            let total: usize = rows.iter().map(|r| (r.size + 1023) / 1024).sum();
            section.push_str(&format!("total {total}\n"));
            for line in ls_long_lines(&rows, now) {
                section.push_str(&line);
                section.push('\n');
            }
        } else {
            for r in rows {
                section.push_str(&r.name);
                section.push('\n');
            }
        }
        sections.push(section);
    }
    let mut out = sections.join("\n");
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    UtilOutput { stdout: out.into_bytes(), stderr: err, status }
}

fn env_util(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    if args.is_empty() {
        let mut out = String::new();
        for (k, v) in ctx.env { out.push_str(&format!("{k}={v}\n")); }
        return UtilOutput { stdout: out.into_bytes(), ..Default::default() };
    }
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            break;
        }
        if a.starts_with('-') && a.len() > 1 && a != "-" {
            if a.starts_with("--") {
                return UtilOutput::err(125, format!("env: unrecognized option '{a}'\n"));
            }
            let ch = a[1..].chars().next().unwrap_or('-');
            return UtilOutput::err(125, format!("env: invalid option -- '{ch}'\n"));
        }
        break;
    }
    // env VAR=val cmd...
    let mut extra: Vec<(String, String)> = Vec::new();
    while i < args.len() && args[i].contains('=') {
        let mut sp = args[i].splitn(2, '=');
        extra.push((sp.next().unwrap().to_string(), sp.next().unwrap_or("").to_string()));
        i += 1;
    }
    if i >= args.len() {
        let mut out = String::new();
        for (k, v) in ctx.env { out.push_str(&format!("{k}={v}\n")); }
        for (k, v) in extra { out.push_str(&format!("{k}={v}\n")); }
        return UtilOutput { stdout: out.into_bytes(), ..Default::default() };
    }
    let cmd = args[i..].to_vec();
    let (status, out, err) = (ctx.exec)(&cmd, &[]);
    UtilOutput { stdout: out, stderr: err, status }
}

fn parse_chmod_mode(spec: &str, current: u32, is_dir: bool) -> Result<u32, String> {
    if spec.is_empty() {
        return Err("invalid mode: ''".to_string());
    }
    if spec.chars().all(|c| c.is_ascii_digit()) {
        let val = u32::from_str_radix(spec, 8)
            .map_err(|_| format!("invalid mode: '{spec}'"))?;
        if val > 0o7777 {
            return Err(format!("invalid mode: '{spec}'"));
        }
        return Ok(val);
    }
    let mut mode = current;
    for clause in spec.split(',') {
        if clause.is_empty() {
            return Err(format!("invalid mode: '{spec}'"));
        }
        let chars: Vec<char> = clause.chars().collect();
        let mut i = 0usize;
        let mut who = 0u8;
        while i < chars.len() {
            match chars[i] {
                'u' => { who |= 1; i += 1; }
                'g' => { who |= 2; i += 1; }
                'o' => { who |= 4; i += 1; }
                'a' => { who |= 7; i += 1; }
                _ => break,
            }
        }
        if who == 0 {
            who = 7;
        }
        if i >= chars.len() {
            return Err(format!("invalid mode: '{spec}'"));
        }
        while i < chars.len() {
            let op = chars[i];
            if !matches!(op, '+' | '-' | '=') {
                return Err(format!("invalid mode: '{spec}'"));
            }
            i += 1;
            let mut perms = Vec::new();
            while i < chars.len() && !matches!(chars[i], '+' | '-' | '=') {
                perms.push(chars[i]);
                i += 1;
            }
            let mut bits = 0u32;
            let shifts: [(u8, u32); 3] = [(1, 6), (2, 3), (4, 0)];
            for &(wbit, shift) in &shifts {
                if who & wbit == 0 {
                    continue;
                }
                for &p in &perms {
                    match p {
                        'r' => bits |= 4 << shift,
                        'w' => bits |= 2 << shift,
                        'x' => bits |= 1 << shift,
                        'X' => {
                            if is_dir || mode & 0o111 != 0 {
                                bits |= 1 << shift;
                            }
                        }
                        's' => {
                            if wbit == 1 {
                                bits |= 0o4000;
                            } else if wbit == 2 {
                                bits |= 0o2000;
                            }
                        }
                        't' => bits |= 0o1000,
                        _ => return Err(format!("invalid mode: '{spec}'")),
                    }
                }
            }
            match op {
                '+' => mode |= bits,
                '-' => mode &= !bits,
                '=' => {
                    let mut clear = 0u32;
                    for &(wbit, shift) in &shifts {
                        if who & wbit != 0 {
                            clear |= 0o7 << shift;
                            if wbit == 1 {
                                clear |= 0o4000;
                            } else if wbit == 2 {
                                clear |= 0o2000;
                            }
                        }
                    }
                    if who & 4 != 0 {
                        clear |= 0o1000;
                    }
                    mode = (mode & !clear) | bits;
                }
                _ => {}
            }
        }
    }
    Ok(mode & 0o7777)
}

fn chmod(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut recursive = false;
    let mut operands: Vec<String> = Vec::new();
    let mut end_opts = false;
    for a in args {
        if operands.is_empty() && !end_opts {
            if a == "--" {
                end_opts = true;
                continue;
            }
            if a == "-R" || a == "--recursive" {
                recursive = true;
                continue;
            }
            if a == "-f" || a == "--silent" || a == "--quiet"
                || a == "-v" || a == "--verbose"
            {
                continue;
            }
        }
        operands.push(a.clone());
    }
    if operands.len() < 2 {
        return UtilOutput::err(1, "chmod: missing operand\n");
    }
    let spec = operands[0].clone();
    let paths = &operands[1..];
    let mut out_paths: Vec<(String, bool)> = Vec::new();
    let mut err = Vec::new();
    let mut status = 0;

    fn collect(vfs: &Vfs, path: &str, recursive: bool, out: &mut Vec<(String, bool)>) -> Result<(), VfsError> {
        let meta = vfs.metadata(path)?;
        let is_dir = meta.kind == "dir";
        out.push((path.to_string(), is_dir));
        if recursive && is_dir {
            let entries = vfs.readdir(path)?;
            for e in entries {
                if e.name == "." || e.name == ".." {
                    continue;
                }
                let child = join_path(path, &e.name);
                let child_is_dir = vfs.lstat(&child).map(|m| m.kind == "dir").unwrap_or(false);
                if child_is_dir {
                    collect(vfs, &child, true, out)?;
                } else {
                    out.push((child, false));
                }
            }
        }
        Ok(())
    }

    for p in paths {
        match collect(&ctx.vfs.borrow(), p, recursive, &mut out_paths) {
            Ok(()) => {}
            Err(e) => {
                err.extend_from_slice(format!("chmod: cannot access '{p}': {}\n", vfs_error_reason(&e)).as_bytes());
                status = 1;
            }
        }
    }
    for (path, is_dir) in out_paths {
        let meta = match ctx.vfs.borrow().metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                err.extend_from_slice(format!("chmod: cannot access '{path}': {}\n", vfs_error_reason(&e)).as_bytes());
                status = 1;
                continue;
            }
        };
        let mode = match parse_chmod_mode(&spec, meta.mode, is_dir) {
            Ok(m) => m,
            Err(e) => {
                return UtilOutput::err(1, format!("chmod: {e}\n"));
            }
        };
        if let Err(e) = ctx.vfs.borrow_mut().set_mode(&path, mode) {
            err.extend_from_slice(format!("chmod: changing permissions of '{path}': {}\n", vfs_error_reason(&e)).as_bytes());
            status = 1;
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn touch(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut no_create = false;
    let mut paths = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--no-create" {
            no_create = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("touch: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'c' => no_create = true,
                    _ => return UtilOutput::err(1, format!("touch: invalid option -- '{c}'\n")),
                }
            }
        } else {
            paths.push(a.clone());
        }
    }
    if paths.is_empty() {
        return UtilOutput::err(1, "touch: missing file operand\n");
    }
    let mut err = Vec::new();
    let mut status = 0;
    for a in paths {
        if no_create && !ctx.vfs.borrow().lexists(&a) {
            continue;
        }
        if let Err(e) = ctx.vfs.borrow_mut().touch(&a) {
            err.extend_from_slice(format!("touch: cannot touch '{a}': {e}\n").as_bytes());
            status = 1;
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn mkdir(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut parents = false;
    let mut paths = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--parents" {
            parents = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("mkdir: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'p' => parents = true,
                    _ => return UtilOutput::err(1, format!("mkdir: invalid option -- '{c}'\n")),
                }
            }
        } else { paths.push(a.clone()); }
    }
    if paths.is_empty() {
        return UtilOutput::err(1, "mkdir: missing operand\n");
    }
    let mut err = Vec::new();
    let mut status = 0;
    for p in paths {
        if let Err(e) = ctx.vfs.borrow_mut().mkdir(&p, parents) {
            err.extend_from_slice(format!("mkdir: cannot create directory '{p}': {e}\n").as_bytes());
            status = 1;
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn rm(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut force = false;
    let mut recursive = false;
    let mut paths = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--force" {
            force = true;
            continue;
        }
        if !end_opts && a == "--recursive" {
            recursive = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("rm: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'f' => force = true,
                    'r' | 'R' => recursive = true,
                    _ => return UtilOutput::err(1, format!("rm: invalid option -- '{c}'\n")),
                }
            }
        } else { paths.push(a.clone()); }
    }
    if paths.is_empty() && !force {
        return UtilOutput::err(1, "rm: missing operand\n");
    }
    let mut err = Vec::new();
    let mut status = 0;
    for p in paths {
        let is_dir = ctx.vfs.borrow().lstat(&p).map(|m| m.kind == "dir").unwrap_or(false);
        if is_dir && !recursive {
            err.extend_from_slice(format!("rm: cannot remove '{p}': Is a directory\n").as_bytes());
            status = 1;
            continue;
        }
        match ctx.vfs.borrow_mut().remove(&p, recursive) {
            Ok(()) => {}
            Err(e) => {
                if force { continue; }
                err.extend_from_slice(format!("rm: cannot remove '{p}': {e}\n").as_bytes());
                status = 1;
            }
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn join_path(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{base}{name}")
    } else {
        format!("{base}/{name}")
    }
}

fn copy_entry(vfs: &mut Vfs, src: &str, dst: &str, recursive: bool) -> Result<(), String> {
    let meta = vfs.metadata(src).map_err(|e| e.to_string())?;
    if meta.kind == "dir" {
        if !recursive {
            return Err(format!("-r not specified; omitting directory '{src}'"));
        }
        let src_abs = vfs.resolve(src).map_err(|e| e.to_string())?;
        let dst_abs = vfs.resolve_nofollow(dst).map_err(|e| e.to_string())?;
        let src_prefix = format!("{src_abs}/");
        if dst_abs == src_abs || dst_abs.starts_with(&src_prefix) {
            return Err(format!("cannot copy a directory, '{src}', into itself, '{dst}'"));
        }
        if let Ok(dm) = vfs.metadata(dst) {
            if dm.kind != "dir" {
                return Err(format!("cannot overwrite non-directory '{dst}' with directory '{src}'"));
            }
        }
        vfs.mkdir(dst, true).map_err(|e| e.to_string())?;
        for entry in vfs.readdir(src).map_err(|e| e.to_string())? {
            copy_entry(vfs, &join_path(src, &entry.name), &join_path(dst, &entry.name), true)?;
        }
        Ok(())
    } else if meta.kind == "file" {
        let data = vfs.read_file(src).map_err(|e| e.to_string())?;
        vfs.write_file(dst, &data, false).map_err(|e| e.to_string())
    } else {
        Err(format!("cannot copy '{src}': unsupported file type"))
    }
}

fn cp(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut recursive = false;
    let mut paths = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--recursive" {
            recursive = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("cp: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'r' | 'R' => recursive = true,
                    _ => return UtilOutput::err(1, format!("cp: invalid option -- '{c}'\n")),
                }
            }
        } else {
            paths.push(a.clone());
        }
    }
    if paths.len() < 2 { return UtilOutput::err(1, "cp: missing file operand\n"); }
    let dest = paths.pop().unwrap();
    let dest_is_dir = ctx.vfs.borrow().metadata(&dest).map(|m| m.kind == "dir").unwrap_or(false);
    if paths.len() > 1 && !dest_is_dir {
        return UtilOutput::err(1, format!("cp: target '{dest}' is not a directory\n"));
    }
    let mut err = Vec::new();
    let mut status = 0;
    for src in paths {
        let src_meta = match ctx.vfs.borrow().metadata(&src) {
            Ok(m) => m,
            Err(e) => {
                err.extend_from_slice(format!("cp: cannot stat '{src}': {e}\n").as_bytes());
                status = 1;
                continue;
            }
        };
        let target = if dest_is_dir {
            let base = src_meta.path.rsplit('/').next().unwrap_or("");
            if base.is_empty() {
                err.extend_from_slice(format!("cp: cannot copy '{src}' to '{dest}'\n").as_bytes());
                status = 1;
                continue;
            }
            join_path(&dest, base)
        } else {
            dest.clone()
        };
        let result = {
            let mut vfs = ctx.vfs.borrow_mut();
            copy_entry(&mut vfs, &src, &target, recursive)
        };
        if let Err(e) = result {
            err.extend_from_slice(format!("cp: {e}\n").as_bytes());
            status = 1;
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn mv(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut no_clobber = false;
    let mut paths: Vec<String> = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--force" {
            continue;
        }
        if !end_opts && a == "--no-clobber" {
            no_clobber = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("mv: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    'f' => {}
                    'n' => no_clobber = true,
                    _ => return UtilOutput::err(1, format!("mv: invalid option -- '{c}'\n")),
                }
            }
        } else {
            paths.push(a.clone());
        }
    }
    if paths.len() < 2 { return UtilOutput::err(1, "mv: missing file operand\n"); }
    let dest = paths.pop().unwrap();
    let dest_is_dir = ctx.vfs.borrow().metadata(&dest).map(|m| m.kind == "dir").unwrap_or(false);
    if paths.len() > 1 && !dest_is_dir {
        return UtilOutput::err(1, format!("mv: target '{dest}' is not a directory\n"));
    }
    let mut err = Vec::new();
    let mut status = 0;
    for src in paths {
        let target = if dest_is_dir {
            let meta = match ctx.vfs.borrow().lstat(&src) {
                Ok(m) => m,
                Err(e) => {
                    err.extend_from_slice(format!("mv: cannot stat '{src}': {e}\n").as_bytes());
                    status = 1;
                    continue;
                }
            };
            let base = meta.path.rsplit('/').next().unwrap_or("");
            if base.is_empty() {
                err.extend_from_slice(format!("mv: cannot move '{src}' to '{dest}'\n").as_bytes());
                status = 1;
                continue;
            }
            join_path(&dest, base)
        } else {
            dest.clone()
        };
        if no_clobber && ctx.vfs.borrow().lexists(&target) {
            continue;
        }
        if let Err(e) = ctx.vfs.borrow_mut().rename(&src, &target) {
            err.extend_from_slice(format!("mv: cannot move '{src}' to '{target}': {e}\n").as_bytes());
            status = 1;
        }
    }
    UtilOutput { stdout: Vec::new(), stderr: err, status }
}

fn ln(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut symbolic = false;
    let mut paths = Vec::new();
    let mut end_opts = false;
    for a in args {
        if !end_opts && a == "--" {
            end_opts = true;
            continue;
        }
        if !end_opts && a == "--symbolic" {
            symbolic = true;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("ln: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            for c in a[1..].chars() {
                match c {
                    's' => symbolic = true,
                    _ => return UtilOutput::err(1, format!("ln: invalid option -- '{c}'\n")),
                }
            }
        } else {
            paths.push(a.clone());
        }
    }
    if paths.len() < 2 { return UtilOutput::err(1, "ln: missing file operand\n"); }
    if paths.len() > 2 {
        return UtilOutput::err(1, format!("ln: extra operand '{}'\n", paths[2]));
    }
    if !symbolic {
        return UtilOutput::err(1, "ln: hard links are not supported; use -s for a symbolic link\n");
    }
    match ctx.vfs.borrow_mut().symlink(&paths[0], &paths[1]) {
        Ok(()) => UtilOutput::ok(),
        Err(e) => UtilOutput::err(1, format!("ln: failed to create symbolic link '{}': {e}\n", paths[1])),
    }
}

fn yes(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let _ = ctx;
    let mut i = 0usize;
    if i < args.len() && args[i] == "--" {
        i += 1;
    } else if i < args.len() && args[i].starts_with('-') && args[i].len() > 1 && args[i] != "-" {
        let ch = args[i][1..].chars().next().unwrap_or('-');
        return UtilOutput::err(1, format!("yes: invalid option -- '{ch}'\n"));
    }
    let text = if i < args.len() { args[i..].join(" ") } else { "y".to_string() };
    let mut line = text.into_bytes();
    line.push(b'\n');
    UtilOutput { stdout: line.repeat(1000), ..Default::default() }
}

// ===========================================================================
// find
// ===========================================================================

#[derive(Clone, Debug)]
enum FindCmp {
    Exact(u64),
    Greater(u64),
    Less(u64),
}

impl FindCmp {
    fn parse(spec: &str) -> Result<FindCmp, String> {
        let (kind, rest) = if let Some(r) = spec.strip_prefix('+') {
            (0, r)
        } else if let Some(r) = spec.strip_prefix('-') {
            (1, r)
        } else {
            (2, spec)
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("invalid number `{spec}'"));
        }
        let n: u64 = rest.parse().map_err(|_| format!("invalid number `{spec}'"))?;
        Ok(match kind {
            0 => FindCmp::Greater(n),
            1 => FindCmp::Less(n),
            _ => FindCmp::Exact(n),
        })
    }

    fn matches(&self, value: u64) -> bool {
        match self {
            FindCmp::Exact(n) => value == *n,
            FindCmp::Greater(n) => value > *n,
            FindCmp::Less(n) => value < *n,
        }
    }
}

#[derive(Clone, Debug)]
enum FindExpr {
    Name(String, bool),
    Path(String),
    Type(char),
    Empty,
    Size(FindCmp, u64),
    Mtime(FindCmp),
    Newer(String),
    MaxDepth(usize),
    MinDepth(usize),
    Print,
    Print0,
    Printf(String),
    Exec(Vec<String>),
    Not(Box<FindExpr>),
    And(Box<FindExpr>, Box<FindExpr>),
    Or(Box<FindExpr>, Box<FindExpr>),
    True,
}

struct FindParser<'a> {
    args: &'a [String],
    pos: usize,
}

impl<'a> FindParser<'a> {
    fn peek(&self) -> Option<&str> { self.args.get(self.pos).map(|s| s.as_str()) }
    fn bump(&mut self) -> Option<String> { let v = self.args.get(self.pos).cloned(); if v.is_some() { self.pos += 1; } v }
    fn parse(&mut self) -> Result<FindExpr, String> {
        if self.pos >= self.args.len() { return Ok(FindExpr::True); }
        self.parse_or()
    }
    fn parse_or(&mut self) -> Result<FindExpr, String> {
        let mut left = self.parse_and()?;
        while self.peek() == Some("-o") {
            self.pos += 1;
            let right = self.parse_and()?;
            left = FindExpr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn parse_and(&mut self) -> Result<FindExpr, String> {
        let mut left = self.parse_not()?;
        loop {
            match self.peek() {
                None | Some("-o") | Some(")") => break,
                Some("-a") => { self.pos += 1; let right = self.parse_not()?; left = FindExpr::And(Box::new(left), Box::new(right)); }
                Some(_) => { let right = self.parse_not()?; left = FindExpr::And(Box::new(left), Box::new(right)); }
            }
        }
        Ok(left)
    }
    fn parse_not(&mut self) -> Result<FindExpr, String> {
        if self.peek() == Some("!") || self.peek() == Some("-not") {
            self.pos += 1;
            let inner = self.parse_not()?;
            return Ok(FindExpr::Not(Box::new(inner)));
        }
        self.parse_primary()
    }
    fn parse_primary(&mut self) -> Result<FindExpr, String> {
        let tok = self.bump().ok_or_else(|| "unexpected end of find expression".to_string())?;
        match tok.as_str() {
            "-name" | "-iname" => {
                let pat = self.bump().ok_or("missing pattern")?;
                Ok(FindExpr::Name(pat, tok == "-iname"))
            }
            "-path" => {
                let pat = self.bump().ok_or("missing path pattern")?;
                Ok(FindExpr::Path(pat))
            }
            "-type" => {
                let t = self.bump().ok_or("missing type")?;
                if t.len() != 1 || !matches!(t.chars().next().unwrap(), 'f' | 'd' | 'l' | 'b' | 'c' | 'p' | 's') {
                    return Err(format!("invalid argument `{t}' to -type"));
                }
                Ok(FindExpr::Type(t.chars().next().unwrap()))
            }
            "-empty" => Ok(FindExpr::Empty),
            "-size" => {
                let spec = self.bump().ok_or("missing argument to -size")?;
                let (cmp_spec, unit) = if let Some(last) = spec.chars().last() {
                    match last {
                        'c' => (&spec[..spec.len() - 1], 1u64),
                        'b' => (&spec[..spec.len() - 1], 512u64),
                        'w' => (&spec[..spec.len() - 1], 2u64),
                        'k' | 'K' => (&spec[..spec.len() - 1], 1024u64),
                        'M' => (&spec[..spec.len() - 1], 1024u64 * 1024),
                        'G' => (&spec[..spec.len() - 1], 1024u64 * 1024 * 1024),
                        _ => (spec.as_str(), 512u64),
                    }
                } else {
                    (spec.as_str(), 512u64)
                };
                let cmp = FindCmp::parse(cmp_spec)?;
                Ok(FindExpr::Size(cmp, unit))
            }
            "-mtime" => {
                let spec = self.bump().ok_or("missing argument to -mtime")?;
                Ok(FindExpr::Mtime(FindCmp::parse(&spec)?))
            }
            "-newer" => {
                let reference = self.bump().ok_or("missing argument to -newer")?;
                Ok(FindExpr::Newer(reference))
            }
            "-maxdepth" => {
                let raw = self.bump().ok_or("missing maxdepth")?;
                let n = raw.parse().map_err(|_| format!("invalid argument `{raw}' to -maxdepth"))?;
                Ok(FindExpr::MaxDepth(n))
            }
            "-mindepth" => {
                let raw = self.bump().ok_or("missing mindepth")?;
                let n = raw.parse().map_err(|_| format!("invalid argument `{raw}' to -mindepth"))?;
                Ok(FindExpr::MinDepth(n))
            }
            "-print" => Ok(FindExpr::Print),
            "-print0" => Ok(FindExpr::Print0),
            "-delete" => Err("unsupported action `-delete'".to_string()),
            "-printf" => {
                let f = self.bump().ok_or("missing printf format")?;
                Ok(FindExpr::Printf(f))
            }
            "-exec" => {
                let mut cmd = Vec::new();
                let mut terminated = false;
                while let Some(x) = self.bump() {
                    if x == ";" || x == "+" { terminated = true; break; }
                    cmd.push(x);
                }
                if !terminated {
                    return Err("missing argument to `-exec'".to_string());
                }
                Ok(FindExpr::Exec(cmd))
            }
            "(" => {
                let e = self.parse_or()?;
                if self.peek() == Some(")") { self.pos += 1; }
                Ok(e)
            }
            "-a" | "-and" | ")" => Err(format!("unexpected token `{tok}'")),
            _ => Err(format!("unknown predicate `{tok}'")),
        }
    }
}

#[derive(Clone)]
struct FindEntry {
    path: String,
    depth: usize,
    kind: char,
    size: usize,
    mtime: u64,
}

fn find_has_action(e: &FindExpr) -> bool {
    match e {
        FindExpr::Print | FindExpr::Print0 | FindExpr::Printf(_) | FindExpr::Exec(_) => true,
        FindExpr::Not(x) => find_has_action(x),
        FindExpr::And(a, b) | FindExpr::Or(a, b) => find_has_action(a) || find_has_action(b),
        _ => false,
    }
}

fn find_eval(e: &FindExpr, ent: &FindEntry, ctx: &mut UtilCtx, out: &mut Vec<u8>, print_default: bool, maxdepth: usize, mindepth: usize) -> Result<bool, String> {
    Ok(match e {
        FindExpr::True => true,
        FindExpr::Name(pat, insensitive) => {
            let base = ent.path.rsplit('/').next().unwrap_or(&ent.path);
            if *insensitive {
                glob_match(&pat.to_lowercase(), &base.to_lowercase())
            } else {
                glob_match(pat, base)
            }
        }
        FindExpr::Path(pat) => glob_match(pat, &ent.path),
        FindExpr::Type(t) => ent.kind == *t,
        FindExpr::Empty => ent.size == 0 && (ent.kind == 'f' || ent.kind == 'd'),
        FindExpr::Size(cmp, unit) => {
            if ent.kind == 'd' {
                return Err(format!(
                    "-size cannot be evaluated for directory '{}' (directory sizes are not supported)",
                    ent.path
                ));
            }
            let units = if ent.size == 0 {
                0
            } else {
                ((ent.size as u64) + unit - 1) / unit
            };
            cmp.matches(units)
        }
        FindExpr::Mtime(cmp) => {
            let now = ctx.vfs.borrow().now();
            let age = now.saturating_sub(ent.mtime) / 86_400;
            cmp.matches(age)
        }
        FindExpr::Newer(reference) => {
            let ref_mtime = ctx.vfs.borrow().metadata(reference).map(|m| m.mtime).unwrap_or(0);
            ent.mtime > ref_mtime
        }
        FindExpr::MaxDepth(_) | FindExpr::MinDepth(_) => true,
        FindExpr::Print => {
            if ent.depth <= maxdepth && ent.depth >= mindepth {
                out.extend_from_slice(ent.path.as_bytes());
                out.push(b'\n');
            }
            true
        }
        FindExpr::Print0 => {
            if ent.depth <= maxdepth && ent.depth >= mindepth {
                out.extend_from_slice(ent.path.as_bytes());
                out.push(0);
            }
            true
        }
        FindExpr::Printf(fmt) => {
            if ent.depth <= maxdepth && ent.depth >= mindepth {
                let base = ent.path.rsplit('/').next().unwrap_or(&ent.path);
                let mut s = String::new();
                let cs: Vec<char> = fmt.chars().collect();
                let mut i = 0usize;
                while i < cs.len() {
                    if cs[i] == '%' && i + 1 < cs.len() {
                        match cs[i + 1] {
                            'p' => s.push_str(&ent.path),
                            'f' => s.push_str(base),
                            'y' => s.push(ent.kind),
                            's' => s.push_str(&ent.size.to_string()),
                            'h' => {
                                let p = ent.path.rsplit_once('/').map(|(h, _)| h).unwrap_or("");
                                s.push_str(if p.is_empty() { "/" } else { p });
                            }
                            '%' => s.push('%'),
                            other => { s.push('%'); s.push(other); }
                        }
                        i += 2;
                    } else if cs[i] == '\\' && i + 1 < cs.len() {
                        match cs[i + 1] {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            '\\' => s.push('\\'),
                            other => { s.push('\\'); s.push(other); }
                        }
                        i += 2;
                    } else {
                        s.push(cs[i]);
                        i += 1;
                    }
                }
                out.extend_from_slice(s.as_bytes());
            }
            true
        }
        FindExpr::Exec(cmd) => {
            if ent.depth <= maxdepth && ent.depth >= mindepth {
                let replaced: Vec<String> = cmd.iter().map(|a| a.replace("{}", &ent.path)).collect();
                let (status, o, e) = (ctx.exec)(&replaced, &[]);
                out.extend_from_slice(&o);
                if !e.is_empty() { /* stderr handled by caller? append to out is wrong */ }
                return Ok(status == 0);
            }
            true
        }
        FindExpr::Not(x) => !find_eval(x, ent, ctx, out, print_default, maxdepth, mindepth)?,
        FindExpr::And(a, b) => {
            let ra = find_eval(a, ent, ctx, out, print_default, maxdepth, mindepth)?;
            if !ra { return Ok(false); }
            find_eval(b, ent, ctx, out, print_default, maxdepth, mindepth)?
        }
        FindExpr::Or(a, b) => {
            let ra = find_eval(a, ent, ctx, out, print_default, maxdepth, mindepth)?;
            if ra { return Ok(true); }
            find_eval(b, ent, ctx, out, print_default, maxdepth, mindepth)?
        }
    })
}

fn find(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut roots: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() && !args[i].starts_with('-') && args[i] != "!" && args[i] != "(" {
        roots.push(args[i].clone());
        i += 1;
    }
    if roots.is_empty() { roots.push(".".to_string()); }
    let mut parser = FindParser { args: &args[i..], pos: 0 };
    let expr = match parser.parse() {
        Ok(e) => e,
        Err(e) => return UtilOutput::err(1, format!("find: {e}\n")),
    };
    let has_action = find_has_action(&expr);
    fn collect_newer_refs<'a>(e: &'a FindExpr, out: &mut Vec<&'a str>) {
        match e {
            FindExpr::Newer(path) => out.push(path),
            FindExpr::Not(x) => collect_newer_refs(x, out),
            FindExpr::And(a, b) | FindExpr::Or(a, b) => {
                collect_newer_refs(a, out);
                collect_newer_refs(b, out);
            }
            _ => {}
        }
    }
    let mut newer_refs = Vec::new();
    collect_newer_refs(&expr, &mut newer_refs);
    for reference in newer_refs {
        if let Err(e) = ctx.vfs.borrow().metadata(reference) {
            return UtilOutput::err(
                1,
                format!("find: '{reference}': {}\n", vfs_error_reason(&e)),
            );
        }
    }
    let mut maxdepth = usize::MAX;
    let mut mindepth = 0usize;
    fn scan_depths(e: &FindExpr, maxd: &mut usize, mind: &mut usize) {
        match e {
            FindExpr::MaxDepth(n) => *maxd = (*maxd).min(*n),
            FindExpr::MinDepth(n) => *mind = (*mind).max(*n),
            FindExpr::Not(x) => scan_depths(x, maxd, mind),
            FindExpr::And(a, b) | FindExpr::Or(a, b) => { scan_depths(a, maxd, mind); scan_depths(b, maxd, mind); }
            _ => {}
        }
    }
    scan_depths(&expr, &mut maxdepth, &mut mindepth);
    let mut entries: Vec<FindEntry> = Vec::new();
    for root in &roots {
        match ctx.vfs.borrow().metadata(root) {
            Ok(m) => {
                let kind = if m.kind == "dir" { 'd' } else if m.kind == "symlink" { 'l' } else { 'f' };
                entries.push(FindEntry {
                    path: root.trim_end_matches('/').to_string(),
                    depth: 0,
                    kind,
                    size: m.size,
                    mtime: m.mtime,
                });
                if kind == 'd' && maxdepth > 0 {
                    collect_find(&ctx.vfs.borrow(), root.trim_end_matches('/'), 1, maxdepth, &mut entries);
                }
            }
            Err(e) => {
                return UtilOutput::err(1, format!("find: '{root}': {e}\n"));
            }
        }
    }
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let _ = &mut err;
    for ent in &entries {
        if ent.depth < mindepth || ent.depth > maxdepth { continue; }
        match find_eval(&expr, ent, ctx, &mut out, true, maxdepth, mindepth) {
            Ok(matched) => {
                if matched && !has_action {
                    out.extend_from_slice(ent.path.as_bytes());
                    out.push(b'\n');
                }
            }
            Err(e) => return UtilOutput::err(1, format!("find: {e}\n")),
        }
    }
    UtilOutput { stdout: out, stderr: Vec::new(), status: 0 }
}

fn collect_find(vfs: &Vfs, dir: &str, depth: usize, maxdepth: usize, out: &mut Vec<FindEntry>) {
    if depth > maxdepth { return; }
    if let Ok(entries) = vfs.readdir(dir) {
        for e in entries {
            let child = if dir == "/" { format!("/{}", e.name) } else { format!("{dir}/{}", e.name) };
            let kind = if e.kind == "dir" { 'd' } else if e.kind == "symlink" { 'l' } else { 'f' };
            out.push(FindEntry { path: child.clone(), depth, kind, size: e.size, mtime: e.mtime });
            if kind == 'd' && depth < maxdepth {
                collect_find(vfs, &child, depth + 1, maxdepth, out);
            }
        }
    }
}

// ===========================================================================
// xargs
// ===========================================================================


// ---------------------------------------------------------------------------
// expr
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct ExprError {
    msg: String,
}

impl ExprError {
    fn new(msg: impl Into<String>) -> Self {
        Self { msg: msg.into() }
    }
}

#[derive(Clone, Debug)]
struct ExprValue {
    text: String,
    int: Option<i64>,
}

impl ExprValue {
    fn new(text: String) -> Self {
        let int = parse_expr_int(&text);
        Self { text, int }
    }

    fn int(n: i64) -> Self {
        Self { text: n.to_string(), int: Some(n) }
    }

    fn truthy(&self) -> bool {
        !self.text.is_empty() && self.int != Some(0)
    }

    fn require_int(&self) -> Result<i64, ExprError> {
        self.int.ok_or_else(|| ExprError::new("non-integer argument"))
    }
}

fn parse_expr_int(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let start = if b[0] == b'+' || b[0] == b'-' { 1 } else { 0 };
    if start == b.len() || !b[start..].iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<i64>().ok()
}

fn expr_match_value(text: &str, pattern: &str) -> Result<ExprValue, ExprError> {
    let body = bre_to_regex(pattern);
    let re = RegexBuilder::new(&format!("^(?:{body})"))
        .size_limit(10 * 1024 * 1024)
        .build()
        .map_err(|_| ExprError::new("Invalid regular expression"))?;
    let has_capture = re.captures_len() > 1;
    if let Some(caps) = re.captures(text) {
        if has_capture {
            let captured = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            Ok(ExprValue::new(captured.to_string()))
        } else {
            let len = caps.get(0).map(|m| m.len()).unwrap_or(0);
            Ok(ExprValue::int(len as i64))
        }
    } else if has_capture {
        Ok(ExprValue::new(String::new()))
    } else {
        Ok(ExprValue::int(0))
    }
}

struct ExprParser<'a> {
    toks: &'a [String],
    pos: usize,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.toks.get(self.pos).map(|s| s.as_str())
    }

    fn bump(&mut self) -> Option<&'a str> {
        let t = self.toks.get(self.pos).map(|s| s.as_str());
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_or(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some("|") {
            self.pos += 1;
            let rhs = self.parse_and()?;
            if !lhs.truthy() {
                lhs = rhs;
            }
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_cmp()?;
        while self.peek() == Some("&") {
            self.pos += 1;
            let rhs = self.parse_cmp()?;
            let keep = lhs.truthy() && rhs.truthy();
            lhs = if keep { lhs } else { ExprValue::int(0) };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(o @ ("<" | "<=" | "=" | "==" | "!=" | ">=" | ">")) => o.to_string(),
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_add()?;
            let ord = match (lhs.int, rhs.int) {
                (Some(a), Some(b)) => a.cmp(&b),
                _ => lhs.text.as_bytes().cmp(rhs.text.as_bytes()),
            };
            let result = match op.as_str() {
                "<" => ord.is_lt(),
                "<=" => ord.is_le(),
                "=" | "==" => ord.is_eq(),
                "!=" => ord.is_ne(),
                ">=" => ord.is_ge(),
                ">" => ord.is_gt(),
                _ => false,
            };
            lhs = ExprValue::int(if result { 1 } else { 0 });
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(o @ ("+" | "-")) => o.to_string(),
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul()?;
            let a = lhs.require_int()?;
            let b = rhs.require_int()?;
            let n = if op == "+" {
                a.checked_add(b).ok_or_else(|| ExprError::new("integer overflow"))?
            } else {
                a.checked_sub(b).ok_or_else(|| ExprError::new("integer overflow"))?
            };
            lhs = ExprValue::int(n);
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_colon()?;
        loop {
            let op = match self.peek() {
                Some(o @ ("*" | "/" | "%")) => o.to_string(),
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_colon()?;
            let a = lhs.require_int()?;
            let b = rhs.require_int()?;
            let n = match op.as_str() {
                "*" => a.checked_mul(b).ok_or_else(|| ExprError::new("integer overflow"))?,
                "/" => {
                    if b == 0 {
                        return Err(ExprError::new("division by zero"));
                    }
                    a.checked_div(b).ok_or_else(|| ExprError::new("integer overflow"))?
                }
                _ => {
                    if b == 0 {
                        return Err(ExprError::new("division by zero"));
                    }
                    a.checked_rem(b).ok_or_else(|| ExprError::new("integer overflow"))?
                }
            };
            lhs = ExprValue::int(n);
        }
        Ok(lhs)
    }

    fn parse_colon(&mut self) -> Result<ExprValue, ExprError> {
        let mut lhs = self.parse_primary()?;
        while self.peek() == Some(":") {
            self.pos += 1;
            let rhs = self.parse_primary()?;
            lhs = expr_match_value(&lhs.text, &rhs.text)?;
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<ExprValue, ExprError> {
        let tok = self
            .peek()
            .ok_or_else(|| ExprError::new("syntax error: missing operand"))?;
        match tok {
            "(" => {
                self.pos += 1;
                let value = self.parse_or()?;
                if self.peek() != Some(")") {
                    return Err(ExprError::new("syntax error: missing ')'"));
                }
                self.pos += 1;
                Ok(value)
            }
            ")" => Err(ExprError::new("syntax error: unexpected argument ')'")),
            "+" => {
                self.pos += 1;
                let raw = self
                    .bump()
                    .ok_or_else(|| ExprError::new("syntax error: missing argument after '+'"))?;
                Ok(ExprValue::new(raw.to_string()))
            }
            "length" => {
                self.pos += 1;
                let value = self.parse_primary()?;
                Ok(ExprValue::int(value.text.len() as i64))
            }
            "match" => {
                self.pos += 1;
                let text = self.parse_primary()?;
                let pattern = self.parse_primary()?;
                expr_match_value(&text.text, &pattern.text)
            }
            "substr" => {
                self.pos += 1;
                let text = self.parse_primary()?;
                let pos = self.parse_primary()?.require_int()?;
                let len = self.parse_primary()?.require_int()?;
                let bytes = text.text.as_bytes();
                let piece = if pos <= 0 || len <= 0 || pos as usize > bytes.len() {
                    String::new()
                } else {
                    let start = (pos - 1) as usize;
                    let end = start.saturating_add(len as usize).min(bytes.len());
                    String::from_utf8_lossy(&bytes[start..end]).into_owned()
                };
                Ok(ExprValue::new(piece))
            }
            "index" => {
                self.pos += 1;
                let text = self.parse_primary()?;
                let chars = self.parse_primary()?;
                let set = chars.text.as_bytes();
                let mut found = 0i64;
                if !set.is_empty() {
                    for (i, b) in text.text.as_bytes().iter().enumerate() {
                        if set.contains(b) {
                            found = (i + 1) as i64;
                            break;
                        }
                    }
                }
                Ok(ExprValue::int(found))
            }
            _ => {
                let raw = self.bump().unwrap();
                Ok(ExprValue::new(raw.to_string()))
            }
        }
    }
}

fn expr_cmd(args: &[String]) -> UtilOutput {
    let toks: &[String] = if args.first().map(|s| s.as_str()) == Some("--") {
        &args[1..]
    } else {
        if args.len() == 1 {
            match args[0].as_str() {
                "--help" => {
                    return UtilOutput {
                        stdout: b"Usage: expr EXPRESSION\n  or:  expr OPTION\n\n      --help\n         display this help and exit\n      --version\n         output version information and exit\n".to_vec(),
                        stderr: Vec::new(),
                        status: 0,
                    };
                }
                "--version" => {
                    return UtilOutput {
                        stdout: b"expr (GNU coreutils)\n".to_vec(),
                        stderr: Vec::new(),
                        status: 0,
                    };
                }
                _ => {}
            }
        }
        args
    };
    if toks.is_empty() {
        return UtilOutput::err(2, "expr: missing operand\n");
    }
    let mut parser = ExprParser { toks, pos: 0 };
    let value = match parser.parse_or() {
        Ok(v) => v,
        Err(e) => return UtilOutput::err(2, format!("expr: {}\n", e.msg)),
    };
    if let Some(extra) = toks.get(parser.pos) {
        return UtilOutput::err(
            2,
            format!("expr: syntax error: unexpected argument '{extra}'\n"),
        );
    }
    let status = if value.truthy() { 0 } else { 1 };
    let mut stdout = value.text.into_bytes();
    stdout.push(b'\n');
    UtilOutput { stdout, stderr: Vec::new(), status }
}

fn xargs(args: &[String], ctx: &mut UtilCtx) -> UtilOutput {
    let mut max_args: Option<usize> = None;
    let mut replace: Option<String> = None;
    let mut nul = false;
    let mut no_run_empty = false;
    let mut trace = false;
    let mut max_lines: Option<usize> = None;
    let mut i = 0usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if !end_opts && a == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if !end_opts && (a == "--null" || a == "--no-run-if-empty" || a == "--verbose") {
            match a.as_str() {
                "--null" => nul = true,
                "--no-run-if-empty" => no_run_empty = true,
                "--verbose" => trace = true,
                _ => {}
            }
            i += 1;
            continue;
        }
        if !end_opts && (a == "--max-args" || a == "--replace" || a == "--max-lines") {
            let opt = a.clone();
            i += 1;
            if i >= args.len() {
                return UtilOutput::err(1, format!("xargs: option '{opt}' requires an argument\n"));
            }
            let val = args[i].clone();
            match opt.as_str() {
                "--max-args" => match val.parse::<usize>() {
                    Ok(n) if n > 0 => max_args = Some(n),
                    _ => return UtilOutput::err(1, format!("xargs: invalid number for -n option: '{val}'\n")),
                },
                "--max-lines" => match val.parse::<usize>() {
                    Ok(n) if n > 0 => max_lines = Some(n),
                    _ => return UtilOutput::err(1, format!("xargs: invalid number for -L option: '{val}'\n")),
                },
                _ => replace = Some(val),
            }
            i += 1;
            continue;
        }
        if !end_opts && (a.starts_with("--max-args=") || a.starts_with("--max-lines=") || a.starts_with("--replace=")) {
            if let Some(val) = a.strip_prefix("--max-args=") {
                match val.parse::<usize>() {
                    Ok(n) if n > 0 => max_args = Some(n),
                    _ => return UtilOutput::err(1, format!("xargs: invalid number for -n option: '{val}'\n")),
                }
            } else if let Some(val) = a.strip_prefix("--max-lines=") {
                match val.parse::<usize>() {
                    Ok(n) if n > 0 => max_lines = Some(n),
                    _ => return UtilOutput::err(1, format!("xargs: invalid number for -L option: '{val}'\n")),
                }
            } else if let Some(val) = a.strip_prefix("--replace=") {
                replace = Some(val.to_string());
            }
            i += 1;
            continue;
        }
        if !end_opts && a.starts_with("--") {
            return UtilOutput::err(1, format!("xargs: unrecognized option '{a}'\n"));
        }
        if !end_opts && a.starts_with('-') && a.len() > 1 && a != "-" {
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            let mut consumed_next = false;
            while j < cs.len() {
                match cs[j] {
                    '0' => nul = true,
                    'r' => no_run_empty = true,
                    't' => trace = true,
                    'n' | 'L' | 'I' => {
                        let opt = cs[j];
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() {
                            rest
                        } else if i + 1 < args.len() {
                            consumed_next = true;
                            args[i + 1].clone()
                        } else {
                            return UtilOutput::err(1, format!("xargs: option requires an argument -- '{opt}'\n"));
                        };
                        match opt {
                            'n' => match val.parse::<usize>() {
                                Ok(n) if n > 0 => max_args = Some(n),
                                _ => return UtilOutput::err(1, format!("xargs: invalid number for -n option: '{val}'\n")),
                            },
                            'L' => match val.parse::<usize>() {
                                Ok(n) if n > 0 => max_lines = Some(n),
                                _ => return UtilOutput::err(1, format!("xargs: invalid number for -L option: '{val}'\n")),
                            },
                            _ => replace = Some(val),
                        }
                        break;
                    }
                    c => return UtilOutput::err(1, format!("xargs: invalid option -- '{c}'\n")),
                }
                j += 1;
            }
            i += if consumed_next { 2 } else { 1 };
            continue;
        }
        break;
    }
    let cmd: Vec<String> = if i < args.len() { args[i..].to_vec() } else { vec!["echo".to_string()] };
    let input = String::from_utf8_lossy(&ctx.stdin).into_owned();
    let tokens: Vec<String> = if nul {
        input.split('\0').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
    } else if replace.is_some() || max_lines.is_some() {
        input.lines().filter(|l| !l.trim().is_empty()).map(|l| l.to_string()).collect()
    } else {
        input.split_whitespace().map(|s| s.to_string()).collect()
    };
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let mut status = 0;
    let run = |cmd_args: Vec<String>, ctx: &mut UtilCtx, out: &mut Vec<u8>, err: &mut Vec<u8>, status: &mut i32| {
        if trace {
            err.extend_from_slice(cmd_args.join(" ").as_bytes());
            err.push(b'\n');
        }
        let (st, o, e) = (ctx.exec)(&cmd_args, &[]);
        out.extend_from_slice(&o);
        err.extend_from_slice(&e);
        if st != 0 { *status = st; }
    };
    if let Some(rep) = replace {
        for tok in tokens {
            let c: Vec<String> = cmd.iter().map(|a| a.replace(&rep, &tok)).collect();
            run(c, ctx, &mut out, &mut err, &mut status);
        }
        return UtilOutput { stdout: out, stderr: err, status };
    }
    if let Some(l) = max_lines {
        let lines: Vec<String> = if nul {
            input.split('\0').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
        } else {
            input.lines().map(|s| s.to_string()).collect()
        };
        for chunk in lines.chunks(l.max(1)) {
            let mut c = cmd.clone();
            for line in chunk { c.extend(line.split_whitespace().map(|s| s.to_string())); }
            run(c, ctx, &mut out, &mut err, &mut status);
        }
        return UtilOutput { stdout: out, stderr: err, status };
    }
    if tokens.is_empty() {
        if no_run_empty { return UtilOutput::ok(); }
        run(cmd, ctx, &mut out, &mut err, &mut status);
        return UtilOutput { stdout: out, stderr: err, status };
    }
    let chunk_size = max_args.unwrap_or(tokens.len().max(1));
    for chunk in tokens.chunks(chunk_size.max(1)) {
        let mut c = cmd.clone();
        c.extend(chunk.iter().cloned());
        run(c, ctx, &mut out, &mut err, &mut status);
    }
    UtilOutput { stdout: out, stderr: err, status }
}
