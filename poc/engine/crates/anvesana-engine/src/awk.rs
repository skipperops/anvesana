//! AWK integration: `AwkEngine` trait plus the eawk adapter.
//!
//! All file and command access is routed through the VFS and shell router;
//! the eawk crate never sees a host filesystem or process.

use crate::executor;
use crate::runtime::Runtime;
use crate::utils::UtilOutput;
use eawk::{AwkHost, Engine, Options, Value};
use std::cell::RefCell;
use std::rc::Rc;
use anvesana_vfs::Vfs;

/// One internal interface so the AWK backend stays swappable (plan 4.6).
pub trait AwkEngine {
    fn run(&self, prog: &str, options: WaitOptions, stdin: Vec<u8>, args: &[String], rt: &Runtime) -> UtilOutput;
}

#[derive(Default, Clone)]
pub struct WaitOptions {
    pub fs: Option<String>,
    pub assignments: Vec<(String, String)>,
}

pub struct EawkEngine;

/// Secondary candidate adapter (T16) for the frozen corpus comparison.
pub struct AwkRsEngine;

impl AwkEngine for EawkEngine {
    fn run(&self, prog: &str, options: WaitOptions, stdin: Vec<u8>, args: &[String], rt: &Runtime) -> UtilOutput {
        run_eawk(prog, options, stdin, args, rt)
    }
}

impl AwkEngine for AwkRsEngine {
    fn run(&self, prog: &str, options: WaitOptions, stdin: Vec<u8>, args: &[String], rt: &Runtime) -> UtilOutput {
        run_awk_rs(prog, options, stdin, args, rt)
    }
}

pub fn run_awk_rs(prog: &str, opts: WaitOptions, stdin: Vec<u8>, operands: &[String], rt: &Runtime) -> UtilOutput {
    use std::io::BufReader;
    let mut lexer = awk_rs::Lexer::new(prog);
    let tokens = match lexer.tokenize() {
        Ok(t) => t,
        Err(e) => return UtilOutput { stdout: Vec::new(), stderr: format!("gawk: {e}\n").into_bytes(), status: 2 },
    };
    let mut parser = awk_rs::Parser::new(tokens);
    let program = match parser.parse() {
        Ok(p) => p,
        Err(e) => return UtilOutput { stdout: Vec::new(), stderr: format!("gawk: {e}\n").into_bytes(), status: 2 },
    };
    let mut interp = awk_rs::Interpreter::new(&program);
    if let Some(fs) = &opts.fs {
        interp.set_fs(fs);
    }
    for (k, v) in &opts.assignments {
        interp.set_variable(k, v);
    }
    // Resolve operands through the VFS; awk-rs takes readers.
    let mut blobs: Vec<(String, Vec<u8>)> = Vec::new();
    let mut sources = operands.to_vec();
    if sources.is_empty() {
        sources.push("-".to_string());
    }
    for op in &sources {
        if op == "-" {
            blobs.push(("-".to_string(), stdin.clone()));
        } else if is_operand_assignment(op).is_none() {
            match rt.vfs.borrow().read_file(op) {
                Ok(bytes) => blobs.push((op.clone(), bytes)),
                Err(_) => return UtilOutput { stdout: Vec::new(), stderr: gawk_missing(op).into_bytes(), status: 2 },
            }
        }
    }
    let names: Vec<String> = blobs.iter().map(|(n, _)| n.clone()).collect();
    if !names.is_empty() {
        interp.set_filenames(names);
    }
    let readers: Vec<BufReader<&[u8]>> = blobs.iter_mut().map(|(_, b)| BufReader::new(b.as_slice())).collect();
    let mut output = Vec::new();
    let status = match interp.run(readers, &mut output) {
        Ok(s) => s,
        Err(e) => return UtilOutput { stdout: output, stderr: format!("gawk: {e}\n").into_bytes(), status: 2 },
    };
    UtilOutput { stdout: output, stderr: Vec::new(), status }
}

struct HostImpl {
    rt: Runtime,
    vfs: Rc<RefCell<Vfs>>,
    stderr: Rc<RefCell<Vec<u8>>>,
}

impl AwkHost for HostImpl {
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        let v = self.vfs.borrow();
        let resolved = v.resolve(path).ok()?;
        if resolved == "/dev/stdin" {
            return None;
        }
        v.read_file(&resolved).ok()
    }

    fn write_file(&mut self, path: &str, append: bool, data: &[u8]) {
        let resolved = self.vfs.borrow().resolve(path).ok();
        if let Some(p) = resolved {
            let _ = self.vfs.borrow_mut().write_file(&p, data, append);
        }
    }

    fn write_stderr(&mut self, data: &[u8]) {
        self.stderr.borrow_mut().extend_from_slice(data);
    }

    fn run_command(&mut self, cmd: &str, stdin: &[u8]) -> (i32, Vec<u8>, Vec<u8>) {
        let res = executor::run_script(&self.rt, cmd, stdin.to_vec());
        (res.status, res.stdout, res.stderr)
    }

    fn cancelled(&self) -> bool {
        if self.rt.is_cancelled() {
            self.rt.limit_hit.set(true);
            return true;
        }
        self.rt.tick().is_err()
    }
}

/// Parse `awk` command line arguments, returning (options, program, operands).
pub fn parse_awk_args(args: &[String], vfs: &Rc<RefCell<Vfs>>) -> Result<(WaitOptions, String, Vec<String>), String> {
    let mut opts = WaitOptions::default();
    let mut program: Option<String> = None;
    let mut files: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            if program.is_none() {
                if i < args.len() { program = Some(args[i].clone()); i += 1; }
            }
            files.extend(args[i..].iter().cloned());
            break;
        }
        if a == "-F" {
            if i + 1 >= args.len() { return Err("awk: option requires an argument -- 'F'".into()); }
            opts.fs = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("-F") {
            opts.fs = Some(rest.to_string());
            i += 1;
            continue;
        }
        if a == "-v" {
            if i + 1 >= args.len() { return Err("awk: option requires an argument -- 'v'".into()); }
            let arg = &args[i + 1];
            let (k, v) = arg.split_once('=').ok_or_else(|| format!("awk: invalid -v option argument: `{arg}'"))?;
            if k.is_empty() { return Err(format!("awk: invalid -v option argument: `{arg}'")); }
            opts.assignments.push((k.to_string(), v.to_string()));
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("-v") {
            let (k, v) = rest.split_once('=').ok_or_else(|| format!("awk: invalid -v option argument: `{rest}'"))?;
            if k.is_empty() { return Err(format!("awk: invalid -v option argument: `{rest}'")); }
            opts.assignments.push((k.to_string(), v.to_string()));
            i += 1;
            continue;
        }
        if a == "-f" {
            if i + 1 >= args.len() { return Err("awk: -f requires an argument".into()); }
            let path = &args[i + 1];
            let data = vfs.borrow().read_file(path).map_err(|e| format!("awk: can't open file {path}: {e}"))?;
            let src = String::from_utf8_lossy(&data).into_owned();
            match &mut program {
                Some(p) => { p.push('\n'); p.push_str(&src); }
                None => program = Some(src),
            }
            i += 2;
            continue;
        }
        if a == "-e" {
            if i + 1 >= args.len() { return Err("awk: -e requires an argument".into()); }
            let src = args[i + 1].clone();
            match &mut program {
                Some(p) => { p.push('\n'); p.push_str(&src); }
                None => program = Some(src),
            }
            i += 2;
            continue;
        }
        if program.is_none() {
            if a.starts_with('-') && a.len() > 1 && a != "-" {
                let ch = a[1..].chars().next().unwrap_or('-');
                return Err(format!("awk: invalid option -- '{ch}'"));
            }
            program = Some(a.clone());
            i += 1;
            continue;
        }
        files.push(a.clone());
        i += 1;
    }
    let prog = program.ok_or_else(|| "awk: no program given".to_string())?;
    Ok((opts, prog, files))
}

fn is_operand_assignment(s: &str) -> Option<(&str, &str)> {
    let (k, v) = s.split_once('=')?;
    let mut chars = k.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return None,
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some((k, v))
    } else {
        None
    }
}

pub fn run_awk(rt: &Runtime, args: &[String], stdin: &[u8]) -> UtilOutput {
    run_awk_engine(&EawkEngine, rt, args, stdin)
}

/// Whether this awk invocation reads standard input (no file operands).
pub fn args_use_stdin(args: &[String], vfs: &std::rc::Rc<std::cell::RefCell<anvesana_vfs::Vfs>>) -> bool {
    match parse_awk_args(args, vfs) {
        Ok((_, _, operands)) => operands.iter().all(|o| is_operand_assignment(o).is_some()),
        Err(_) => false,
    }
}

pub fn run_awk_engine(engine_impl: &dyn AwkEngine, rt: &Runtime, args: &[String], stdin: &[u8]) -> UtilOutput {
    let (opts, prog, operands) = match parse_awk_args(args, &rt.vfs) {
        Ok(x) => x,
        Err(e) => {
            let status = if e.contains("can't open file") { 2 } else { 1 };
            return UtilOutput { stdout: Vec::new(), stderr: format!("{e}\n").into_bytes(), status };
        }
    };
    engine_impl.run(&prog, opts, stdin.to_vec(), &operands, rt)
}

fn gawk_missing(path: &str) -> String {
    format!("gawk: fatal: cannot open file `{path}' for reading: No such file or directory\n")
}

pub fn run_eawk(prog: &str, opts: WaitOptions, stdin: Vec<u8>, operands: &[String], rt: &Runtime) -> UtilOutput {
    let eopts = Options {
        fs: opts.fs.clone(),
        ofs: None,
        assignments: opts.assignments.clone(),
        ..Default::default()
    };
    let mut engine = match Engine::with_options(prog, eopts) {
        Ok(e) => e,
        Err(e) => {
            return UtilOutput {
                stdout: Vec::new(),
                stderr: format!("gawk: {e}\n").into_bytes(),
                status: 2,
            }
        }
    };
    let stderr = Rc::new(RefCell::new(Vec::new()));
    let host: Rc<RefCell<Box<dyn AwkHost>>> = Rc::new(RefCell::new(Box::new(HostImpl {
        rt: rt.clone(),
        vfs: rt.vfs.clone(),
        stderr: stderr.clone(),
    })));
    engine.set_host_io(host);
    // ENVIRON array.
    let env = rt.env.borrow().clone();
    for (k, v) in env {
        engine.set_elem("ENVIRON", k, v);
    }
    // ARGV/ARGC use numeric array subscripts, as in AWK itself.
    engine.set_elem("ARGV", Value::Num(0.0), "awk");
    for (i, a) in operands.iter().enumerate() {
        engine.set_elem("ARGV", Value::Num((i + 1) as f64), a.clone());
    }
    engine.set_var("ARGC", Value::Num((operands.len() + 1) as f64));
    engine.set_elem("PROCINFO", "pid", Value::Num(1.0));
    engine.capture_output();
    let mut status = 0i32;
    let mut fatal_err: Option<String> = None;
    let mut stdin_pushed = false;

    // With no file operands, standard input is available to `getline` inside
    // BEGIN, so make it visible before running BEGIN.
    if operands.is_empty() {
        let text = String::from_utf8_lossy(&stdin).into_owned();
        let _ = engine.push_input_named("-", &text);
        stdin_pushed = true;
    }

    // Run BEGIN blocks first so edits to ARGV are observed.
    if let Err(e) = engine.begin() {
        if let Some(n) = e.exit_status() {
            status = n;
        } else {
            fatal_err = Some(format!("{e}\n"));
            status = 2;
        }
    }
    if fatal_err.is_none() {
        // Determine operands from ARGV/ARGC after BEGIN.
        let argc = engine.get_var("ARGC").to_num() as i64;
        let mut argv_operands: Vec<String> = Vec::new();
        for i in 1..argc.max(1) {
            let v = engine.get_elem("ARGV", Value::Num(i as f64));
            argv_operands.push(v.to_string());
        }
        let argv_operands = if argc <= 1 && operands.is_empty() { Vec::new() } else { argv_operands };
        // Determine whether the program has main rules. Programs that only
        // have BEGIN blocks never touch the input operands (gawk behavior).
        let has_main = engine.has_main_rules();
        let mut read_error: Option<String> = None;
        let mut have_input = false;
        for op in &argv_operands {
            if op.is_empty() { continue; }
            if let Some((k, v)) = is_operand_assignment(op) {
                engine.set_var(k, Value::str(v));
                continue;
            }
            if op == "-" {
                if has_main {
                    let text = String::from_utf8_lossy(&stdin).into_owned();
                    let _ = engine.push_input_named("-", &text);
                    have_input = true;
                }
                continue;
            }
            let data = rt.vfs.borrow().read_file(op);
            match data {
                Ok(bytes) => {
                    if has_main {
                        let text = String::from_utf8_lossy(&bytes).into_owned();
                        let _ = engine.push_input_named(op, &text);
                        have_input = true;
                    }
                }
                Err(_) => {
                    if has_main {
                        read_error = Some(gawk_missing(op));
                    }
                }
            }
        }
        if let Some(err) = read_error {
            fatal_err = Some(err);
            status = 2;
        } else {
            if has_main && !have_input && argv_operands.is_empty() && !stdin_pushed {
                let text = String::from_utf8_lossy(&stdin).into_owned();
                let _ = engine.push_input_named("-", &text);
            }
            match engine.run() {
                Ok(()) => {}
                Err(e) => {
                    if let Some(n) = e.exit_status() {
                        status = n;
                    } else {
                        fatal_err = Some(format!("gawk: {e}\n"));
                        status = 2;
                    }
                }
            }
        }
    }
    let stdout = engine.captured().unwrap_or_default().into_bytes();
    let mut err = stderr.borrow().clone();
    if let Some(f) = fatal_err {
        err.extend_from_slice(f.as_bytes());
    }
    UtilOutput { stdout, stderr: err, status }
}
