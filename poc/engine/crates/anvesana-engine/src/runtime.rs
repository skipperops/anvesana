use crate::syntax::Stmt;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use anvesana_vfs::{Vfs, VfsError};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Limits {
    pub max_output_bytes: usize,
    pub max_steps: u64,
    pub max_pipe_bytes: usize,
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_output_bytes: 4 * 1024 * 1024,
            max_steps: 5_000_000,
            max_pipe_bytes: 16 * 1024 * 1024,
            max_depth: 64,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ShellOptions {
    pub pipefail: bool,
    pub errexit: bool,
    pub nounset: bool,
    pub extglob: bool,
    pub umask: u32,
}

impl Default for ShellOptions {
    fn default() -> Self {
        Self { pipefail: false, errexit: false, nounset: false, extglob: false, umask: 0o022 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VarStore {
    pub vars: HashMap<String, String>,
    /// Current `$0` value for the running shell or script.
    pub arg0: String,
    pub arrays: HashMap<String, BTreeMap<String, String>>,
    pub locals: Vec<HashMap<String, String>>,
    pub readonly: HashSet<String>,
    pub exported: HashSet<String>,
    pub positional: Vec<String>,
    pub pos_stack: Vec<Vec<String>>,
    pub func_stack: Vec<String>,
    pub last_status: i32,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub body: Vec<Stmt>,
}

#[derive(Clone)]
pub struct Runtime {
    pub vfs: Rc<RefCell<Vfs>>,
    pub vars: Rc<RefCell<VarStore>>,
    pub funcs: Rc<RefCell<HashMap<String, Function>>>,
    pub options: Rc<RefCell<ShellOptions>>,
    pub env: Rc<RefCell<Vec<(String, String)>>>,
    pub limits: Limits,
    pub steps: Rc<Cell<u64>>,
    pub cancel: Arc<AtomicBool>,
    pub limit_hit: Rc<Cell<bool>>,
    pub last_pipeline_stats: Rc<RefCell<Option<crate::stream::PipelineStats>>>,
    /// Nesting count of contexts where errexit must not apply (if/while
    /// conditions, non-final &&/|| operands, non-final pipeline stages).
    pub errexit_suppressed: Rc<Cell<u32>>,
    /// Set when a statement's non-zero status is exempt from errexit.
    pub errexit_exempt: Rc<Cell<bool>>,
    /// First nounset violation encountered while expanding a word.
    pub nounset_error: Rc<RefCell<Option<String>>>,
    /// Number of nested script/shell invocations currently executing.
    pub script_depth: Rc<Cell<usize>>,
    /// Shared latch so a recursion-limit failure unwinds every nested script.
    pub script_recursion_hit: Rc<Cell<bool>>,
}

impl Runtime {
    pub fn new(vfs: Rc<RefCell<Vfs>>, limits: Limits) -> Self {
        let mut vars = VarStore::default();
        vars.arg0 = "sh".into();
        vars.vars.insert("PATH".into(), "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into());
        vars.vars.insert("LC_ALL".into(), "C".into());
        vars.vars.insert("TZ".into(), "UTC".into());
        vars.vars.insert("HOME".into(), "/work".into());
        vars.vars.insert("IFS".into(), " \t\n".into());
        vars.vars.insert("BASH_VERSION".into(), "5.2.0".into());
        vars.vars.insert("BASH_VERSINFO".into(), "5 2 0 1 release x86_64-pc-linux-gnu".into());
        let env = vec![
            ("PATH".to_string(), "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string()),
            ("LC_ALL".to_string(), "C".to_string()),
            ("TZ".to_string(), "UTC".to_string()),
            ("HOME".to_string(), "/work".to_string()),
        ];
        Self {
            vfs,
            vars: Rc::new(RefCell::new(vars)),
            funcs: Rc::new(RefCell::new(HashMap::new())),
            options: Rc::new(RefCell::new(ShellOptions::default())),
            env: Rc::new(RefCell::new(env)),
            limits,
            steps: Rc::new(Cell::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            limit_hit: Rc::new(Cell::new(false)),
            last_pipeline_stats: Rc::new(RefCell::new(None)),
            errexit_suppressed: Rc::new(Cell::new(0)),
            errexit_exempt: Rc::new(Cell::new(false)),
            nounset_error: Rc::new(RefCell::new(None)),
            script_depth: Rc::new(Cell::new(0)),
            script_recursion_hit: Rc::new(Cell::new(false)),
        }
    }

    /// Clone a subshell: shared VFS writes, isolated cwd and shell state.
    pub fn subshell(&self) -> Runtime {
        let vfs = Rc::new(RefCell::new(self.vfs.borrow().fork()));
        Runtime {
            vfs,
            vars: Rc::new(RefCell::new(self.vars.borrow().clone())),
            funcs: Rc::new(RefCell::new(self.funcs.borrow().clone())),
            options: Rc::new(RefCell::new(self.options.borrow().clone())),
            env: Rc::new(RefCell::new(self.env.borrow().clone())),
            limits: self.limits.clone(),
            steps: self.steps.clone(),
            cancel: self.cancel.clone(),
            limit_hit: self.limit_hit.clone(),
            last_pipeline_stats: self.last_pipeline_stats.clone(),
            errexit_suppressed: Rc::new(Cell::new(self.errexit_suppressed.get())),
            errexit_exempt: Rc::new(Cell::new(false)),
            nounset_error: Rc::new(RefCell::new(None)),
            script_depth: self.script_depth.clone(),
            script_recursion_hit: self.script_recursion_hit.clone(),
        }
    }

    pub fn push_errexit_suppression(&self) -> u32 {
        let prev = self.errexit_suppressed.get();
        self.errexit_suppressed.set(prev + 1);
        prev
    }

    pub fn set_errexit_suppression(&self, value: u32) {
        self.errexit_suppressed.set(value);
    }

    pub fn errexit_is_suppressed(&self) -> bool {
        self.errexit_suppressed.get() > 0
    }

    pub fn mark_errexit_exempt(&self) {
        self.errexit_exempt.set(true);
    }

    pub fn take_errexit_exempt(&self) -> bool {
        self.errexit_exempt.replace(false)
    }

    pub fn nounset_violation(&self, display: &str) {
        if !self.options.borrow().nounset {
            return;
        }
        let mut slot = self.nounset_error.borrow_mut();
        if slot.is_none() {
            *slot = Some(format!("{display}: unbound variable"));
        }
    }

    pub fn nounset_error_message(&self) -> Option<String> {
        self.nounset_error.borrow().clone()
    }

    pub fn take_nounset_error(&self) -> Option<String> {
        self.nounset_error.borrow_mut().take()
    }

    pub fn tick(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            self.limit_hit.set(true);
            return Err("cancelled".into());
        }
        let n = self.steps.get() + 1;
        self.steps.set(n);
        if n > self.limits.max_steps {
            self.limit_hit.set(true);
            Err("step limit exceeded".into())
        } else {
            Ok(())
        }
    }

    pub fn cancel_handle(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn limit_exceeded(&self) -> bool {
        self.limit_hit.get()
    }

    pub fn get_var(&self, name: &str) -> String {
        if let Ok(idx) = name.parse::<usize>() {
            let v = self.vars.borrow();
            return if idx == 0 { v.arg0.clone() } else { v.positional.get(idx - 1).cloned().unwrap_or_default() };
        }
        match name {
            "?" => return self.vars.borrow().last_status.to_string(),
            "#" => return self.vars.borrow().positional.len().to_string(),
            "@" | "*" => {
                let v = self.vars.borrow();
                let ifs = v.vars.get("IFS").cloned().unwrap_or_else(|| " \t\n".into());
                let sep = ifs.chars().next().unwrap_or(' ');
                return v.positional.join(&sep.to_string());
            }
            "PWD" => return self.vfs.borrow().cwd().to_string(),
            "FUNCNAME" => {
                let v = self.vars.borrow();
                return v.func_stack.last().cloned().unwrap_or_default();
            }
            _ => {}
        }
        {
            let v = self.vars.borrow();
            for frame in v.locals.iter().rev() {
                if let Some(val) = frame.get(name) { return val.clone(); }
            }
            if let Some(val) = v.vars.get(name) { return val.clone(); }
        }
        let env = self.env.borrow();
        env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    pub fn var_is_set(&self, name: &str) -> bool {
        if let Ok(idx) = name.parse::<usize>() {
            return idx == 0 || idx <= self.vars.borrow().positional.len();
        }
        match name {
            "?" | "#" | "$" | "!" | "-" | "@" | "*" | "PWD" | "FUNCNAME" => return true,
            _ => {}
        }
        let v = self.vars.borrow();
        if v.locals.iter().any(|f| f.contains_key(name)) { return true; }
        if v.vars.contains_key(name) { return true; }
        drop(v);
        self.env.borrow().iter().any(|(k, _)| k == name)
    }

    pub fn set_var(&self, name: &str, value: impl Into<String>) {
        let value = value.into();
        let mut v = self.vars.borrow_mut();
        if v.readonly.contains(name) { return; }
        if let Some(frame) = v.locals.last_mut() {
            if frame.contains_key(name) {
                frame.insert(name.to_string(), value.clone());
                return;
            }
        }
        if name == "IFS" || name == "PATH" || name == "LC_ALL" || name == "TZ" || name == "HOME" {
            drop(v);
            let mut env = self.env.borrow_mut();
            if let Some((_, val)) = env.iter_mut().find(|(k, _)| k == name) {
                *val = value.clone();
            } else {
                env.push((name.to_string(), value.clone()));
            }
            self.vars.borrow_mut().vars.insert(name.to_string(), value);
            return;
        }
        v.vars.insert(name.to_string(), value);
    }

    pub fn unset_var(&self, name: &str) {
        let mut v = self.vars.borrow_mut();
        for frame in v.locals.iter_mut().rev() {
            if frame.remove(name).is_some() { return; }
        }
        v.vars.remove(name);
        v.arrays.remove(name);
    }

    pub fn array_get(&self, name: &str, key: &str) -> Option<String> {
        if name == "FUNCNAME" {
            let v = self.vars.borrow();
            if key == "0" { return v.func_stack.last().cloned(); }
            return None;
        }
        if name == "BASH_SOURCE" { return None; }
        self.vars.borrow().arrays.get(name).and_then(|a| a.get(key)).cloned()
    }

    pub fn array_set(&self, name: &str, key: &str, value: impl Into<String>) {
        self.vars.borrow_mut().arrays.entry(name.to_string()).or_default().insert(key.to_string(), value.into());
    }

    pub fn array_keys(&self, name: &str) -> Vec<String> {
        let v = self.vars.borrow();
        if name == "FUNCNAME" {
            return if v.func_stack.is_empty() { vec![] } else { vec!["0".into()] };
        }
        if name == "BASH_SOURCE" { return vec![]; }
        let Some(a) = v.arrays.get(name) else { return vec![] };
        let mut keys: Vec<String> = a.keys().cloned().collect();
        keys.sort_by(|x, y| match (x.parse::<i64>(), y.parse::<i64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            _ => x.cmp(y),
        });
        keys
    }

    pub fn array_values(&self, name: &str) -> Vec<String> {
        self.array_keys(name).into_iter().filter_map(|k| self.array_get(name, &k)).collect()
    }

    pub fn array_len(&self, name: &str) -> usize {
        self.array_keys(name).len()
    }

    pub fn set_array_all(&self, name: &str, values: Vec<String>) {
        let mut v = self.vars.borrow_mut();
        let mut map = BTreeMap::new();
        for (i, val) in values.into_iter().enumerate() {
            map.insert(i.to_string(), val);
        }
        v.arrays.insert(name.to_string(), map);
    }

    pub fn array_append(&self, name: &str, values: Vec<String>) {
        let mut v = self.vars.borrow_mut();
        let map = v.arrays.entry(name.to_string()).or_default();
        let max_idx = map.keys().filter_map(|k| k.parse::<i64>().ok()).max().unwrap_or(-1);
        let mut idx = max_idx + 1;
        for val in values {
            map.insert(idx.to_string(), val);
            idx += 1;
        }
    }

    pub fn positional_snapshot(&self) -> Vec<String> {
        self.vars.borrow().positional.clone()
    }

    pub fn set_positional(&self, args: Vec<String>) {
        self.vars.borrow_mut().positional = args;
    }

    pub fn set_arg0(&self, arg0: impl Into<String>) {
        self.vars.borrow_mut().arg0 = arg0.into();
    }
}

#[derive(Clone)]
pub enum OutInner {
    Buf(Vec<u8>),
    File { vfs: Rc<RefCell<Vfs>>, path: String, data: Vec<u8> },
    Null,
}

#[derive(Clone)]
pub struct OutSink {
    pub inner: Rc<RefCell<OutInner>>,
    pub limit: usize,
    pub count: Rc<Cell<usize>>,
    pub overflow: Rc<Cell<bool>>,
}

impl OutSink {
    pub fn capture_simple(limit: usize) -> OutSink {
        OutSink {
            inner: Rc::new(RefCell::new(OutInner::Buf(Vec::new()))),
            limit,
            count: Rc::new(Cell::new(0)),
            overflow: Rc::new(Cell::new(false)),
        }
    }

    pub fn null(limit: usize) -> OutSink {
        OutSink {
            inner: Rc::new(RefCell::new(OutInner::Null)),
            limit,
            count: Rc::new(Cell::new(0)),
            overflow: Rc::new(Cell::new(false)),
        }
    }

    pub fn file(vfs: Rc<RefCell<Vfs>>, path: &str, append: bool, limit: usize) -> Result<OutSink, String> {
        let resolved = vfs.borrow().resolve(path).map_err(|e| e.to_string())?;
        if resolved == "/dev/null" {
            return Ok(OutSink::null(limit));
        }
        let mut data = Vec::new();
        if append {
            if let Ok(existing) = vfs.borrow().read_file(&resolved) {
                data = existing;
            }
        }
        Ok(OutSink {
            inner: Rc::new(RefCell::new(OutInner::File { vfs, path: resolved, data })),
            limit,
            count: Rc::new(Cell::new(0)),
            overflow: Rc::new(Cell::new(false)),
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        match &*self.inner.borrow() {
            OutInner::Buf(b) => b.clone(),
            OutInner::File { data, .. } => data.clone(),
            OutInner::Null => Vec::new(),
        }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes()).into_owned()
    }

    pub fn overflowed(&self) -> bool {
        self.overflow.get()
    }

    pub fn flush_to_vfs(&self) -> Result<(), String> {
        let inner = self.inner.borrow();
        if let OutInner::File { vfs, path, data } = &*inner {
            let mut v = vfs.borrow_mut();
            v.write_file(path, data, false).map_err(|e| vfs_err(e))?;
        }
        Ok(())
    }
}

impl Write for OutSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let c = self.count.get();
        if c + buf.len() > self.limit {
            self.overflow.set(true);
            return Err(io::Error::new(io::ErrorKind::Other, "output limit exceeded"));
        }
        self.count.set(c + buf.len());
        match &mut *self.inner.borrow_mut() {
            OutInner::Buf(b) => b.extend_from_slice(buf),
            OutInner::File { data, .. } => data.extend_from_slice(buf),
            OutInner::Null => {}
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

pub fn vfs_err(e: VfsError) -> String {
    e.to_string()
}

#[derive(Clone)]
pub struct StdinBuf {
    pub data: Rc<RefCell<Vec<u8>>>,
    pub pos: Rc<Cell<usize>>,
    pub reader: Rc<RefCell<Option<Box<dyn Read>>>>,
}

impl StdinBuf {
    pub fn empty() -> Self {
        Self::from_bytes(Vec::new())
    }
    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self {
            data: Rc::new(RefCell::new(data)),
            pos: Rc::new(Cell::new(0)),
            reader: Rc::new(RefCell::new(None)),
        }
    }
    /// Create a lazy byte stream backed by a host reader (native CLI) or any
    /// `Read` implementation. Input is only materialised when a command asks
    /// for the full remaining buffer; streaming pipelines pull fixed-size
    /// chunks directly from the reader.
    pub fn from_reader(reader: Box<dyn Read>) -> Self {
        Self {
            data: Rc::new(RefCell::new(Vec::new())),
            pos: Rc::new(Cell::new(0)),
            reader: Rc::new(RefCell::new(Some(reader))),
        }
    }
    fn materialize(&self) {
        let taken = self.reader.borrow_mut().take();
        if let Some(mut r) = taken {
            let mut buf = Vec::new();
            let _ = r.read_to_end(&mut buf);
            *self.data.borrow_mut() = buf;
            self.pos.set(0);
        }
    }
    pub fn remaining(&self) -> Vec<u8> {
        self.materialize();
        let p = self.pos.get();
        let d = self.data.borrow();
        let out = if p >= d.len() { Vec::new() } else { d[p..].to_vec() };
        self.pos.set(d.len());
        out
    }
    /// Pull at most `max` bytes from the input stream. Returns an empty Vec
    /// at end of input.
    pub fn read_chunk(&self, max: usize) -> Vec<u8> {
        if max == 0 { return Vec::new(); }
        let reader_present = self.reader.borrow().is_some();
        if reader_present {
            let mut buf = vec![0u8; max];
            let n = {
                let mut rb = self.reader.borrow_mut();
                let r = rb.as_mut().unwrap();
                match r.read(&mut buf) {
                    Ok(n) => n,
                    Err(_) => 0,
                }
            };
            if n == 0 {
                self.reader.borrow_mut().take();
                return Vec::new();
            }
            buf.truncate(n);
            return buf;
        }
        let p = self.pos.get();
        let d = self.data.borrow();
        if p >= d.len() { return Vec::new(); }
        let end = (p + max).min(d.len());
        let out = d[p..end].to_vec();
        self.pos.set(end);
        out
    }
    pub fn read_line_raw(&self) -> Option<Vec<u8>> {
        self.materialize();
        let d = self.data.borrow();
        let mut p = self.pos.get();
        if p >= d.len() { return None; }
        let start = p;
        while p < d.len() && d[p] != b'\n' { p += 1; }
        let end = if p < d.len() && d[p] == b'\n' { p + 1 } else { p };
        self.pos.set(end);
        Some(d[start..end].to_vec())
    }
    pub fn read_line(&self) -> Option<String> {
        self.read_line_raw().map(|b| String::from_utf8_lossy(&b).trim_end_matches('\n').trim_end_matches('\r').to_string())
    }
}
