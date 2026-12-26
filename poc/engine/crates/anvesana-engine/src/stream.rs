//! Bounded streaming pipelines (D2 pull-based design).
//!
//! The browser WASM target is single-threaded, so the pipeline stages are wired
//! as a pull chain: a downstream stage asks its upstream for at most one
//! `CHUNK_SIZE` chunk at a time. There is no unbounded intermediate buffering
//! between stages, backpressure is inherent (the producer is only asked for
//! bytes that the consumer is ready to accept), and early-exit consumers such
//! as `head`/`grep -m` stop pulling their upstream immediately. Stages that
//! cannot be streamed fall back to the legacy sequential path in `executor`.

use crate::expr::decode_escapes;
use crate::runtime::{OutSink, Runtime, StdinBuf};
use anvesana_vfs::Vfs;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub const CHUNK_SIZE: usize = 8 * 1024;
pub const QUEUE_CAPACITY: usize = 64 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStats {
    pub design: String,
    pub queue_capacity_bytes: usize,
    pub chunk_bytes: usize,
    pub bytes_produced: u64,
    pub bytes_consumed: u64,
    pub max_in_flight_bytes: usize,
    pub samples: u64,
    pub stages: usize,
    /// Bytes pulled from the producer after a downstream consumer closed
    /// early. A bounded pipe allows at most capacity plus one chunk.
    pub bytes_after_close: u64,
}

pub struct PipelineOutcome {
    pub statuses: Vec<i32>,
    pub stats: PipelineStats,
    pub limit_hit: bool,
}

#[derive(Clone)]
struct StageRt {
    status: Rc<Cell<i32>>,
    done: Rc<Cell<bool>>,
}

impl StageRt {
    fn new() -> Self {
        Self { status: Rc::new(Cell::new(0)), done: Rc::new(Cell::new(false)) }
    }
    fn set_status(&self, n: i32) { self.status.set(n); }
    fn set_done(&self) { self.done.set(true); }
    fn is_done(&self) -> bool { self.done.get() }
}

struct StreamCtx {
    cancel: Arc<std::sync::atomic::AtomicBool>,
    limit_hit: Rc<Cell<bool>>,
    vfs: Rc<RefCell<Vfs>>,
    /// Earliest stage index whose upstream was closed early (SIGPIPE target).
    closed_at: Cell<usize>,
    cancel_seen: Cell<bool>,
    pipe_limit: usize,
    line_overflow: Cell<bool>,
    stats: RefCell<PipelineStats>,
}

impl StreamCtx {
    fn new(rt: &Runtime, stages: usize) -> Self {
        Self {
            cancel: rt.cancel_handle(),
            limit_hit: rt.limit_hit.clone(),
            vfs: rt.vfs.clone(),
            closed_at: Cell::new(usize::MAX),
            cancel_seen: Cell::new(false),
            pipe_limit: rt.limits.max_pipe_bytes.max(1),
            line_overflow: Cell::new(false),
            stats: RefCell::new(PipelineStats {
                design: "D2 pull-based bounded streaming".into(),
                queue_capacity_bytes: QUEUE_CAPACITY,
                chunk_bytes: CHUNK_SIZE,
                stages,
                ..Default::default()
            }),
        }
    }
    fn cancelled(&self) -> bool {
        if self.cancel.load(Ordering::Relaxed) {
            self.limit_hit.set(true);
            self.cancel_seen.set(true);
            true
        } else {
            false
        }
    }
    fn mark_closed_early(&self, idx: usize) {
        let cur = self.closed_at.get();
        if idx < cur { self.closed_at.set(idx); }
    }
    fn record_line_overflow(&self) {
        self.line_overflow.set(true);
        self.limit_hit.set(true);
    }
    /// Record a chunk transfer across a pipe boundary. In the pull chain the
    /// chunk is consumed immediately by the downstream stage, so the sampled
    /// in-flight amount is the chunk size (<= queue capacity + one chunk).
    fn record_transfer(&self, n: usize) {
        let mut s = self.stats.borrow_mut();
        s.bytes_produced += n as u64;
        s.bytes_consumed += n as u64;
        s.samples += 1;
        if n > s.max_in_flight_bytes { s.max_in_flight_bytes = n; }
    }
}

pub struct Chunk {
    pub data: Vec<u8>,
    pub eof: bool,
}

impl Chunk {
    fn eof() -> Self { Self { data: Vec::new(), eof: true } }
}

trait InputStream {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk;
}

fn pull(ctx: &mut StreamCtx, upstream: &mut dyn InputStream) -> Chunk {
    let c = upstream.read_chunk(ctx);
    if !c.data.is_empty() { ctx.record_transfer(c.data.len()); }
    c
}

/// Model the producer side of a bounded pipe after a downstream consumer has
/// closed early. A real pipe buffer holds QUEUE_CAPACITY bytes, so an upstream
/// that can finish within that budget exits normally (status 0); an upstream
/// that still has data beyond the capacity receives SIGPIPE (status 141).
fn close_early_and_drain(ctx: &mut StreamCtx, idx: usize, upstream: &mut dyn InputStream) {
    let mut drained = 0usize;
    loop {
        if ctx.cancelled() { return; }
        if drained >= QUEUE_CAPACITY {
            ctx.mark_closed_early(idx);
            return;
        }
        let c = upstream.read_chunk(ctx);
        if c.data.is_empty() { return; }
        ctx.record_transfer(c.data.len());
        ctx.stats.borrow_mut().bytes_after_close += c.data.len() as u64;
        drained += c.data.len();
        if c.eof { return; }
    }
}

// ---------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------

struct StdinSource {
    stdin: StdinBuf,
    eof: bool,
}

impl InputStream for StdinSource {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.eof { return Chunk::eof(); }
        if ctx.cancelled() { return Chunk::eof(); }
        let data = self.stdin.read_chunk(CHUNK_SIZE);
        if data.is_empty() {
            self.eof = true;
            Chunk::eof()
        } else {
            Chunk { data, eof: false }
        }
    }
}

struct FileSource {
    data: Vec<u8>,
    pos: usize,
}

impl InputStream for FileSource {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.pos >= self.data.len() { return Chunk::eof(); }
        if ctx.cancelled() { return Chunk::eof(); }
        let end = (self.pos + CHUNK_SIZE).min(self.data.len());
        let data = self.data[self.pos..end].to_vec();
        self.pos = end;
        let eof = self.pos >= self.data.len();
        Chunk { data, eof }
    }
}

// ---------------------------------------------------------------------------
// Line splitting helper
// ---------------------------------------------------------------------------

#[derive(Default)]
struct LineState {
    pending: Vec<u8>,
    overflowed: bool,
}

impl LineState {
    /// Feed a chunk to `f(line_bytes, had_newline, out)`. Returns true when `f`
    /// requested an early stop (discarding the rest of the chunk) or when a
    /// single line exceeds `max_buffer`.
    fn feed<F: FnMut(&[u8], bool, &mut Vec<u8>) -> bool>(
        &mut self,
        input: &[u8],
        eof: bool,
        max_buffer: usize,
        out: &mut Vec<u8>,
        mut f: F,
    ) -> bool {
        let mut start = 0usize;
        while let Some(rel) = input[start..].iter().position(|&b| b == b'\n') {
            let end = start + rel;
            if self.pending.len() + (end - start) > max_buffer {
                self.pending.clear();
                self.overflowed = true;
                return true;
            }
            if self.pending.is_empty() {
                let line = &input[start..end];
                if f(line, true, out) {
                    self.pending.clear();
                    return true;
                }
            } else {
                self.pending.extend_from_slice(&input[start..end]);
                let line = std::mem::take(&mut self.pending);
                let stop = f(&line, true, out);
                if stop { return true; }
            }
            start = end + 1;
        }
        if start < input.len() {
            if self.pending.len() + (input.len() - start) > max_buffer {
                self.pending.clear();
                self.overflowed = true;
                return true;
            }
            self.pending.extend_from_slice(&input[start..]);
        }
        if eof {
            if !self.pending.is_empty() {
                let line = std::mem::take(&mut self.pending);
                if f(&line, false, out) { return true; }
            } else {
                // No pending bytes: an empty input or trailing newline produce no extra line.
            }
        }
        false
    }
}

fn utf8_lossy<'a>(b: &'a [u8]) -> std::borrow::Cow<'a, str> {
    String::from_utf8_lossy(b)
}

// ---------------------------------------------------------------------------
// Generators (yes, seq)
// ---------------------------------------------------------------------------

struct YesStage {
    line: Vec<u8>,
    rt: StageRt,
}

impl InputStream for YesStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if ctx.cancelled() {
            self.rt.set_status(124);
            self.rt.set_done();
            return Chunk::eof();
        }
        let mut out = Vec::with_capacity(CHUNK_SIZE + self.line.len());
        while out.len() < CHUNK_SIZE {
            out.extend_from_slice(&self.line);
        }
        Chunk { data: out, eof: false }
    }
}

struct SeqStage {
    first: i64,
    step: i64,
    last: i64,
    current: i64,
    is_int: bool,
    f_first: f64,
    f_step: f64,
    f_last: f64,
    f_current: f64,
    sep: Vec<u8>,
    rt: StageRt,
    exhausted: bool,
}

impl InputStream for SeqStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.exhausted { return Chunk::eof(); }
        if ctx.cancelled() {
            self.rt.set_status(124);
            self.rt.set_done();
            return Chunk::eof();
        }
        let mut out = Vec::new();
        if self.is_int {
            loop {
                let active = if self.step > 0 { self.current <= self.last } else { self.current >= self.last };
                if !active { self.exhausted = true; break; }
                out.extend_from_slice(self.current.to_string().as_bytes());
                out.extend_from_slice(&self.sep);
                self.current += self.step;
                if out.len() >= CHUNK_SIZE { break; }
            }
        } else {
            loop {
                let active = if self.f_step > 0.0 { self.f_current <= self.f_last + 1e-9 } else { self.f_current >= self.f_last - 1e-9 };
                if !active { self.exhausted = true; break; }
                out.extend_from_slice(format!("{}", self.f_current).as_bytes());
                out.extend_from_slice(&self.sep);
                self.f_current += self.f_step;
                if out.len() >= CHUNK_SIZE { break; }
            }
        }
        if out.is_empty() {
            self.rt.set_done();
            Chunk::eof()
        } else if self.exhausted {
            self.rt.set_done();
            Chunk { data: out, eof: true }
        } else {
            Chunk { data: out, eof: false }
        }
    }
}

// ---------------------------------------------------------------------------
// Filter stages
// ---------------------------------------------------------------------------

struct CatStage {
    upstream: Box<dyn InputStream>,
    idx: usize,
    rt: StageRt,
    done_out: bool,
}

impl InputStream for CatStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        if ctx.cancelled() {
            self.rt.set_status(124);
            self.rt.set_done();
            self.done_out = true;
            return Chunk::eof();
        }
        let c = pull(ctx, &mut *self.upstream);
        if c.data.is_empty() {
            self.done_out = true;
            self.rt.set_done();
            return Chunk::eof();
        }
        if c.eof {
            self.done_out = true;
            self.rt.set_done();
            return Chunk { data: c.data, eof: true };
        }
        Chunk { data: c.data, eof: false }
    }
}

struct WcStage {
    upstream: Box<dyn InputStream>,
    show_l: bool,
    show_w: bool,
    show_c: bool,
    show_m: bool,
    lines: u64,
    words: u64,
    bytes: u64,
    chars: u64,
    in_word: bool,
    current_line: usize,
    idx: usize,
    rt: StageRt,
    done_out: bool,
}

impl WcStage {
    fn final_line(&self) -> Vec<u8> {
        let counts_len = [self.show_l, self.show_w, self.show_m, self.show_c].iter().filter(|x| **x).count();
        let width = if counts_len > 1 { 7 } else { 0 };
        let vals = [
            (self.show_l, self.lines),
            (self.show_w, self.words),
            (self.show_m, self.chars),
            (self.show_c, self.bytes),
        ];
        let mut fields = Vec::new();
        for (show, v) in vals {
            if show {
                if width == 0 { fields.push(v.to_string()); } else { fields.push(format!("{:>width$}", v, width = width)); }
            }
        }
        let mut out = fields.join(" ");
        out.push('\n');
        out.into_bytes()
    }
}

impl InputStream for WcStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        loop {
            if ctx.cancelled() {
                self.rt.set_status(124);
                self.rt.set_done();
                self.done_out = true;
                return Chunk::eof();
            }
            let c = pull(ctx, &mut *self.upstream);
            if !c.data.is_empty() {
                let max_line = ctx.pipe_limit;
                self.bytes += c.data.len() as u64;
                for &b in &c.data {
                    if b == b'\n' {
                        self.lines += 1;
                        self.current_line = 0;
                    } else {
                        self.current_line += 1;
                        if self.current_line > max_line {
                            ctx.record_line_overflow();
                            self.rt.set_status(124);
                            self.rt.set_done();
                            self.done_out = true;
                            return Chunk::eof();
                        }
                    }
                    if (b & 0xC0) != 0x80 { self.chars += 1; }
                    let ws = b.is_ascii_whitespace();
                    if ws {
                        if self.in_word {
                            self.words += 1;
                            self.in_word = false;
                        }
                    } else {
                        self.in_word = true;
                    }
                }
            }
            if c.eof {
                if self.in_word { self.words += 1; self.in_word = false; }
                self.rt.set_done();
                self.done_out = true;
                return Chunk { data: self.final_line(), eof: true };
            }
        }
    }
}

struct HeadStage {
    upstream: Box<dyn InputStream>,
    idx: usize,
    rt: StageRt,
    is_head: bool,
    // head -n N
    lines_limit: Option<usize>,
    emitted_lines: usize,
    // head -c N / tail -c N
    bytes_limit: Option<usize>,
    emitted_bytes: usize,
    line: LineState,
    done_out: bool,
    // tail state
    tail_ring: VecDeque<Vec<u8>>,
    tail_pending: Vec<u8>,
    tail_bytes: Vec<u8>,
}

impl HeadStage {
    fn new(upstream: Box<dyn InputStream>, idx: usize, rt: StageRt, is_head: bool, lines: Option<usize>, bytes: Option<usize>) -> Self {
        Self {
            upstream, idx, rt, is_head, lines_limit: lines, emitted_lines: 0,
            bytes_limit: bytes, emitted_bytes: 0, line: LineState::default(),
            done_out: false, tail_ring: VecDeque::new(), tail_pending: Vec::new(), tail_bytes: Vec::new(),
        }
    }
}

impl InputStream for HeadStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        if self.is_head {
            loop {
                if ctx.cancelled() {
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                if let Some(limit) = self.bytes_limit {
                    let remaining = limit.saturating_sub(self.emitted_bytes);
                    if remaining == 0 {
                        close_early_and_drain(ctx, self.idx, &mut *self.upstream);
                        self.rt.set_done();
                        self.done_out = true;
                        return Chunk::eof();
                    }
                    let c = pull(ctx, &mut *self.upstream);
                    if c.data.is_empty() {
                        self.rt.set_done();
                        self.done_out = true;
                        return Chunk::eof();
                    }
                    let take = remaining.min(c.data.len());
                    let out = c.data[..take].to_vec();
                    self.emitted_bytes += take;
                    let reached = self.emitted_bytes >= limit;
                    if reached {
                        close_early_and_drain(ctx, self.idx, &mut *self.upstream);
                    }
                    if reached || c.eof {
                        self.rt.set_done();
                        self.done_out = true;
                        return Chunk { data: out, eof: true };
                    }
                    return Chunk { data: out, eof: false };
                }
                let limit = self.lines_limit.unwrap_or(10);
                if self.emitted_lines >= limit {
                    close_early_and_drain(ctx, self.idx, &mut *self.upstream);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                let c = pull(ctx, &mut *self.upstream);
                if c.data.is_empty() && !c.eof {
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                let mut out: Vec<u8> = Vec::new();
                let mut stop = false;
                let max_line = ctx.pipe_limit;
                {
                    let emitted = &mut self.emitted_lines;
                    let bytes_used_all = &mut stop;
                    self.line.feed(&c.data, c.eof, max_line, &mut out, |line, terminated, out| {
                        if *emitted >= limit { *bytes_used_all = true; return true; }
                        out.extend_from_slice(line);
                        if terminated { out.push(b'\n'); }
                        *emitted += 1;
                        if *emitted >= limit { *bytes_used_all = true; return true; }
                        false
                    });
                }
                if self.line.overflowed {
                    ctx.record_line_overflow();
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                if stop || self.emitted_lines >= limit {
                    if !c.eof {
                        close_early_and_drain(ctx, self.idx, &mut *self.upstream);
                    }
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk { data: out, eof: true };
                }
                if c.eof {
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk { data: out, eof: true };
                }
                if !out.is_empty() {
                    return Chunk { data: out, eof: false };
                }
            }
        } else {
            // tail
            loop {
                if ctx.cancelled() {
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                if let Some(limit) = self.bytes_limit {
                    let c = pull(ctx, &mut *self.upstream);
                    if !c.data.is_empty() {
                        self.tail_bytes.extend_from_slice(&c.data);
                        if self.tail_bytes.len() > limit {
                            let drop_n = self.tail_bytes.len() - limit;
                            self.tail_bytes.drain(..drop_n);
                        }
                    }
                    if c.eof {
                        let out = std::mem::take(&mut self.tail_bytes);
                        self.rt.set_done();
                        self.done_out = true;
                        return Chunk { data: out, eof: true };
                    }
                    continue;
                }
                let limit = self.lines_limit.unwrap_or(10);
                let c = pull(ctx, &mut *self.upstream);
                if !c.data.is_empty() {
                    let max_line = ctx.pipe_limit;
                    let ring = &mut self.tail_ring;
                    let pending = &mut self.tail_pending;
                    // Feed complete lines.
                    let mut start = 0usize;
                    let input = &c.data;
                    while let Some(rel) = input[start..].iter().position(|&b| b == b'\n') {
                        let end = start + rel;
                        if pending.len() + (end - start) > max_line {
                            pending.clear();
                            ctx.record_line_overflow();
                            self.rt.set_status(124);
                            self.rt.set_done();
                            self.done_out = true;
                            return Chunk::eof();
                        }
                        let mut line = if pending.is_empty() { Vec::new() } else { std::mem::take(pending) };
                        line.extend_from_slice(&input[start..end]);
                        line.push(b'\n');
                        ring.push_back(line);
                        if ring.len() > limit { ring.pop_front(); }
                        start = end + 1;
                    }
                    if start < input.len() {
                        if pending.len() + (input.len() - start) > max_line {
                            pending.clear();
                            ctx.record_line_overflow();
                            self.rt.set_status(124);
                            self.rt.set_done();
                            self.done_out = true;
                            return Chunk::eof();
                        }
                        pending.extend_from_slice(&input[start..]);
                    }
                }
                if c.eof && !self.tail_pending.is_empty() {
                    let line = std::mem::take(&mut self.tail_pending);
                    self.tail_ring.push_back(line);
                    if self.tail_ring.len() > limit { self.tail_ring.pop_front(); }
                }
                if c.eof {
                    // Emit the ring; this method can return multiple chunks.
                    if let Some(first) = self.tail_ring.pop_front() {
                        let mut out = first;
                        // We can only return one ring line per read_chunk call in this simple path;
                        // accumulate until CHUNK_SIZE but keep it bounded.
                        while let Some(next) = self.tail_ring.front() {
                            if out.len() + next.len() > CHUNK_SIZE { break; }
                            out.extend_from_slice(next);
                            self.tail_ring.pop_front();
                        }
                        if self.tail_ring.is_empty() {
                            self.rt.set_done();
                            self.done_out = true;
                            return Chunk { data: out, eof: true };
                        }
                        return Chunk { data: out, eof: false };
                    }
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// grep
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SimpleGrepOpts {
    extended: bool,
    fixed: bool,
    patterns: Vec<String>,
    ignore_case: bool,
    invert: bool,
    count: bool,
    line_no: bool,
    quiet: bool,
    max_count: Option<usize>,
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

fn compile_grep(opts: &SimpleGrepOpts, invoked: &str, force_ext: bool) -> Result<Vec<Regex>, String> {
    let mut regexes = Vec::new();
    for p in &opts.patterns {
        let body = if opts.fixed {
            regex::escape(p)
        } else if opts.extended || force_ext || invoked == "egrep" {
            p.to_string()
        } else if opts.extended {
            p.to_string()
        } else {
            bre_to_regex(p)
        };
        let mut b = RegexBuilder::new(&body);
        b.case_insensitive(opts.ignore_case);
        b.size_limit(10 * 1024 * 1024);
        match b.build() {
            Ok(r) => regexes.push(r),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(regexes)
}

struct GrepStage {
    upstream: Box<dyn InputStream>,
    regexes: Vec<Regex>,
    invert: bool,
    count: bool,
    line_no: bool,
    quiet: bool,
    max_count: Option<usize>,
    matches: usize,
    line_number: usize,
    any_match: bool,
    line: LineState,
    idx: usize,
    rt: StageRt,
    done_out: bool,
    pending_out: Vec<u8>,
}

impl InputStream for GrepStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out && self.pending_out.is_empty() { return Chunk::eof(); }
        if self.done_out {
            let out = std::mem::take(&mut self.pending_out);
            return Chunk { data: out, eof: true };
        }
        loop {
            if ctx.cancelled() {
                self.rt.set_status(124);
                self.rt.set_done();
                self.done_out = true;
                return Chunk::eof();
            }
            let c = pull(ctx, &mut *self.upstream);
            if c.data.is_empty() && !c.eof { continue; }
            let mut out: Vec<u8> = Vec::new();
            let mut stop = false;
            let regexes = &self.regexes;
            let invert = self.invert;
            let count = self.count;
            let line_no = self.line_no;
            let quiet = self.quiet;
            let max_count = self.max_count;
            let matches = &mut self.matches;
            let line_number = &mut self.line_number;
            let any_match = &mut self.any_match;
            let max_line = ctx.pipe_limit;
            let line = &mut self.line;
            let rt = &self.rt;
            line.feed(&c.data, c.eof, max_line, &mut out, |lb, _term, out| {
                *line_number += 1;
                let text = utf8_lossy(lb);
                let is_match = regexes.iter().any(|r| r.is_match(&text));
                let selected = if invert { !is_match } else { is_match };
                if selected {
                    *matches += 1;
                    *any_match = true;
                    if quiet {
                        rt.set_status(0);
                        stop = true;
                        return true;
                    }
                    if !count {
                        if line_no {
                            out.extend_from_slice(format!("{}:", *line_number).as_bytes());
                        }
                        out.extend_from_slice(lb);
                        out.push(b'\n');
                    }
                    if let Some(m) = max_count {
                        if m > 0 && *matches >= m {
                            stop = true;
                            return true;
                        }
                    }
                }
                false
            });
            if self.line.overflowed {
                ctx.record_line_overflow();
                self.rt.set_status(124);
                self.rt.set_done();
                self.done_out = true;
                return Chunk::eof();
            }
            if stop {
                // quiet or max-count early exit: finish immediately status 0
                if !c.eof {
                    close_early_and_drain(ctx, self.idx, &mut *self.upstream);
                }
                self.rt.set_status(0);
                self.rt.set_done();
                self.done_out = true;
                return Chunk { data: out, eof: true };
            }
            if c.eof {
                if count {
                    out.extend_from_slice(format!("{}\n", self.matches).as_bytes());
                }
                self.rt.set_status(if self.any_match { 0 } else { 1 });
                self.rt.set_done();
                self.done_out = true;
                return Chunk { data: out, eof: true };
            }
            if !out.is_empty() {
                return Chunk { data: out, eof: false };
            }
        }
    }
}

// ---------------------------------------------------------------------------
// cut
// ---------------------------------------------------------------------------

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

struct CutStage {
    upstream: Box<dyn InputStream>,
    mode_chars: bool,
    specs: Vec<(usize, Option<usize>)>,
    delim: char,
    has_delim: bool,
    suppress: bool,
    complement: bool,
    line: LineState,
    idx: usize,
    rt: StageRt,
    done_out: bool,
}

impl InputStream for CutStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        loop {
            if ctx.cancelled() {
                self.rt.set_status(124);
                self.rt.set_done();
                self.done_out = true;
                return Chunk::eof();
            }
            let c = pull(ctx, &mut *self.upstream);
            if !c.data.is_empty() || c.eof {
                let mut out: Vec<u8> = Vec::new();
                let mode_chars = self.mode_chars;
                let specs = &self.specs;
                let delim = if self.has_delim { self.delim } else { '\t' };
                let suppress = self.suppress;
                let complement = self.complement;
                let max_line = ctx.pipe_limit;
                self.line.feed(&c.data, c.eof, max_line, &mut out, |lb, _term, out| {
                    let text = utf8_lossy(lb);
                    if mode_chars {
                        let s: String = text.chars().enumerate().filter(|(i, _)| cut_selected(specs, i + 1, complement)).map(|(_, c)| c).collect();
                        out.extend_from_slice(s.as_bytes());
                        out.push(b'\n');
                    } else {
                        if !text.contains(delim) {
                            if !suppress {
                                out.extend_from_slice(text.as_bytes());
                                out.push(b'\n');
                            }
                        } else {
                            let fields: Vec<&str> = text.split(delim).collect();
                            let sel: Vec<&str> = fields.iter().enumerate().filter(|(i, _)| cut_selected(specs, i + 1, complement)).map(|(_, f)| *f).collect();
                            let joined = sel.join(&delim.to_string());
                            out.extend_from_slice(joined.as_bytes());
                            out.push(b'\n');
                        }
                    }
                    false
                });
                if self.line.overflowed {
                    ctx.record_line_overflow();
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                if !out.is_empty() && !c.eof {
                    return Chunk { data: out, eof: false };
                }
                if c.eof {
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk { data: out, eof: true };
                }
                if !out.is_empty() {
                    return Chunk { data: out, eof: false };
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// sort
// ---------------------------------------------------------------------------

struct SortStage {
    upstream: Box<dyn InputStream>,
    reverse: bool,
    lines: Vec<String>,
    collected: bool,
    emit_idx: usize,
    idx: usize,
    rt: StageRt,
    done_out: bool,
}

impl InputStream for SortStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        if !self.collected {
            let mut pending: Vec<u8> = Vec::new();
            loop {
                if ctx.cancelled() {
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                let c = pull(ctx, &mut *self.upstream);
                if !c.data.is_empty() {
                    let input = &c.data;
                    let mut start = 0usize;
                    while let Some(rel) = input[start..].iter().position(|&b| b == b'\n') {
                        let end = start + rel;
                        let mut line = if pending.is_empty() { Vec::new() } else { std::mem::take(&mut pending) };
                        line.extend_from_slice(&input[start..end]);
                        self.lines.push(String::from_utf8_lossy(&line).into_owned());
                        start = end + 1;
                    }
                    if start < input.len() {
                        pending.extend_from_slice(&input[start..]);
                    }
                }
                if c.eof {
                    if !pending.is_empty() {
                        self.lines.push(String::from_utf8_lossy(&pending).into_owned());
                    }
                    self.lines.sort();
                    if self.reverse { self.lines.reverse(); }
                    self.collected = true;
                    break;
                }
            }
        }
        // Emit sorted lines in chunks.
        if self.emit_idx >= self.lines.len() {
            self.rt.set_done();
            self.done_out = true;
            return Chunk::eof();
        }
        let mut out = Vec::new();
        while self.emit_idx < self.lines.len() {
            let line = &self.lines[self.emit_idx];
            if !out.is_empty() && out.len() + line.len() + 1 > CHUNK_SIZE { break; }
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
            self.emit_idx += 1;
            if out.len() >= CHUNK_SIZE { break; }
        }
        if self.emit_idx >= self.lines.len() {
            self.rt.set_done();
            self.done_out = true;
            return Chunk { data: out, eof: true };
        }
        Chunk { data: out, eof: false }
    }
}

// ---------------------------------------------------------------------------
// uniq
// ---------------------------------------------------------------------------

struct UniqStage {
    upstream: Box<dyn InputStream>,
    count: bool,
    line: LineState,
    prev: Option<(Vec<u8>, usize)>,
    idx: usize,
    rt: StageRt,
    done_out: bool,
}

impl UniqStage {
    fn emit_prev(prev: &OptimizedPrev, count: bool, out: &mut Vec<u8>) {
        if let Some((line, n)) = prev {
            if count {
                out.extend_from_slice(format!("{:7} ", n).as_bytes());
            }
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }
}

type OptimizedPrev = Option<(Vec<u8>, usize)>;

impl InputStream for UniqStage {
    fn read_chunk(&mut self, ctx: &mut StreamCtx) -> Chunk {
        if self.done_out { return Chunk::eof(); }
        loop {
            if ctx.cancelled() {
                self.rt.set_status(124);
                self.rt.set_done();
                self.done_out = true;
                return Chunk::eof();
            }
            let c = pull(ctx, &mut *self.upstream);
            if !c.data.is_empty() || c.eof {
                let mut out: Vec<u8> = Vec::new();
                let count = self.count;
                let prev = &mut self.prev;
                let max_line = ctx.pipe_limit;
                let line = &mut self.line;
                line.feed(&c.data, c.eof, max_line, &mut out, |lb, _term, out| {
                    if let Some((pl, n)) = prev {
                        if pl.as_slice() == lb {
                            *n += 1;
                            return false;
                        } else {
                            Self::emit_prev(&Some((pl.clone(), *n)), count, out);
                        }
                    }
                    *prev = Some((lb.to_vec(), 1));
                    false
                });
                if self.line.overflowed {
                    ctx.record_line_overflow();
                    self.rt.set_status(124);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk::eof();
                }
                if !out.is_empty() && !c.eof {
                    return Chunk { data: out, eof: false };
                }
                if c.eof {
                    let prev_take = self.prev.take();
                    Self::emit_prev(&prev_take, self.count, &mut out);
                    self.rt.set_done();
                    self.done_out = true;
                    return Chunk { data: out, eof: true };
                }
                if !out.is_empty() {
                    return Chunk { data: out, eof: false };
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Planning / option parsing
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum PlanKind {
    Yes(Vec<String>),
    Seq { nums: Vec<String>, sep: String, equal_width: bool },
    Cat,
    Wc { l: bool, w: bool, c: bool, m: bool },
    Grep { opts: SimpleGrepOpts, invoked: String },
    Cut { mode_chars: bool, specs: Vec<(usize, Option<usize>)>, delim: Option<char>, suppress: bool, complement: bool },
    Sort { reverse: bool },
    Uniq { count: bool },
    Head { is_head: bool, lines: Option<usize>, bytes: Option<usize> },
}

#[derive(Clone)]
struct PlanStage {
    kind: PlanKind,
    file: Option<String>,
}

fn parse_simple_usize_list(args: &[String], allow_flags: &str) -> Option<(Vec<bool>, Vec<String>)> {
    let mut flags = vec![false; allow_flags.len()];
    let mut files = Vec::new();
    for a in args {
        if a.starts_with('-') && a.len() > 1 && a != "-" {
            for ch in a[1..].chars() {
                if let Some(pos) = allow_flags.find(ch) {
                    flags[pos] = true;
                } else {
                    return None;
                }
            }
        } else {
            files.push(a.clone());
        }
    }
    Some((flags, files))
}

fn parse_grep_args(args: &[String], invoked: &str) -> Option<(SimpleGrepOpts, Vec<String>)> {
    let mut opts = SimpleGrepOpts {
        extended: invoked == "egrep", fixed: invoked == "fgrep", patterns: Vec::new(),
        ignore_case: false, invert: false, count: false, line_no: false, quiet: false, max_count: None,
    };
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
                    'E' => opts.extended = true,
                    'F' => opts.fixed = true,
                    'G' => { opts.extended = false; opts.fixed = false; }
                    'i' => opts.ignore_case = true,
                    'v' => opts.invert = true,
                    'c' => opts.count = true,
                    'n' => opts.line_no = true,
                    'q' => opts.quiet = true,
                    'e' | 'm' => {
                        let rest: String = cs[j + 1..].iter().collect();
                        let val = if !rest.is_empty() { rest } else if i + 1 < args.len() { consumed_next = true; args[i + 1].clone() } else { return None; };
                        if c == 'e' { opts.patterns.push(val); } else { opts.max_count = Some(val.parse::<usize>().ok()?); }
                        j = cs.len();
                        break;
                    }
                    _ => return None,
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
    let mut files = Vec::new();
    if opts.patterns.is_empty() {
        if operands.is_empty() { return None; }
        opts.patterns.push(operands.remove(0));
    }
    files.extend(operands);
    if opts.patterns.is_empty() { return None; }
    Some((opts, files))
}

fn parse_cut_args(args: &[String]) -> Option<(bool, Vec<(usize, Option<usize>)>, Option<char>, bool, bool, Vec<String>)> {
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
            if a.starts_with("--") { return None; }
            let cs: Vec<char> = a[1..].chars().collect();
            let mut j = 0usize;
            let mut consumed_next = false;
            while j < cs.len() {
                match cs[j] {
                    's' => suppress = true,
                    'c' | 'f' => {
                        if let Some(prev) = list_kind {
                            if prev != cs[j] { return None; }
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
                            return None;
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
                            return None;
                        };
                        let mut chars = val.chars();
                        match (chars.next(), chars.next()) {
                            (Some(c), None) => delim = Some(c),
                            _ => return None,
                        }
                        j = cs.len();
                        break;
                    }
                    _ => return None,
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
    let spec = spec?;
    if delim.is_some() && list_kind != Some('f') { return None; }
    if suppress && list_kind != Some('f') { return None; }
    let specs = parse_cut_list(&spec);
    if specs.is_empty() { return None; }
    Some((mode_chars, specs, delim, suppress, complement, files))
}

fn parse_plan_stage(rt: &Runtime, argv: &[String], is_first: bool) -> Option<PlanStage> {
    let name = argv.get(0)?.as_str();
    let args = &argv[1..];
    let kind;
    let mut file: Option<String> = None;
    match name {
        "yes" => {
            if !is_first { return None; }
            let mut a = args.to_vec();
            if a.first().map(|s| s.as_str()) == Some("--") {
                a.remove(0);
            } else if let Some(first) = a.first() {
                if first.starts_with('-') && first.len() > 1 && first != "-" {
                    return None;
                }
            }
            kind = PlanKind::Yes(a);
        }
        "seq" => {
            if !is_first { return None; }
            let mut equal_width = false;
            let mut sep = "\n".to_string();
            let mut nums = Vec::new();
            let mut i = 0usize;
            while i < args.len() {
                let a = &args[i];
                if a == "-w" { equal_width = true; i += 1; continue; }
                if a == "-s" {
                    i += 1;
                    sep = args.get(i).cloned()?;
                    i += 1; continue;
                }
                if a.starts_with("-s") && a.len() > 2 { sep = a[2..].to_string(); i += 1; continue; }
                nums.push(a.clone());
                i += 1;
            }
            if equal_width { return None; }
            if nums.is_empty() || nums.len() > 3 { return None; }
            for n in &nums {
                if n.parse::<f64>().is_err() { return None; }
            }
            kind = PlanKind::Seq { nums, sep, equal_width };
        }
        "cat" => {
            let (flags, files) = parse_simple_usize_list(args, "")?;
            if flags.iter().any(|x| *x) { return None; }
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            kind = PlanKind::Cat;
        }
        "wc" => {
            let (flags, files) = parse_simple_usize_list(args, "lwcm")?;
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            let (l, w, c, m) = (flags[0], flags[1], flags[2], flags[3]);
            let any = l || w || c || m;
            kind = PlanKind::Wc { l: l || !any, w: w || !any, c: c || !any, m };
        }
        "grep" | "egrep" | "fgrep" => {
            let (opts, files) = parse_grep_args(args, name)?;
            if compile_grep(&opts, name, false).is_err() { return None; }
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            kind = PlanKind::Grep { opts, invoked: name.to_string() };
        }
        "cut" => {
            let (mode_chars, specs, delim, suppress, complement, files) = parse_cut_args(args)?;
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            kind = PlanKind::Cut { mode_chars, specs, delim, suppress, complement };
        }
        "sort" => {
            let mut reverse = false;
            let mut files = Vec::new();
            for a in args {
                if a == "-r" { reverse = true; }
                else if a.starts_with('-') && a.len() > 1 && a != "-" { return None; }
                else { files.push(a.clone()); }
            }
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            kind = PlanKind::Sort { reverse };
        }
        "uniq" => {
            let mut count = false;
            let mut files = Vec::new();
            for a in args {
                if a == "-c" { count = true; }
                else if a.starts_with('-') && a.len() > 1 && a != "-" { return None; }
                else { files.push(a.clone()); }
            }
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            kind = PlanKind::Uniq { count };
        }
        "head" | "tail" => {
            let is_head = name == "head";
            let mut lines: Option<usize> = None;
            let mut bytes: Option<usize> = None;
            let mut files = Vec::new();
            let mut i = 0usize;
            while i < args.len() {
                let a = &args[i];
                if a == "-n" || a == "-c" {
                    let opt = a.clone();
                    i += 1;
                    let val = args.get(i)?.clone();
                    if opt == "-n" {
                        if val.starts_with('+') { return None; }
                        lines = Some(val.parse().ok()?);
                        bytes = None;
                    } else {
                        if val.starts_with('+') { return None; }
                        bytes = Some(val.parse().ok()?);
                        lines = None;
                    }
                    i += 1;
                    continue;
                }
                if a.starts_with("-n") && a.len() > 2 {
                    let val = &a[2..];
                    if val.starts_with('+') { return None; }
                    lines = Some(val.parse().ok()?);
                    bytes = None;
                    i += 1; continue;
                }
                if a.starts_with("-c") && a.len() > 2 {
                    let val = &a[2..];
                    if val.starts_with('+') { return None; }
                    bytes = Some(val.parse().ok()?);
                    lines = None;
                    i += 1; continue;
                }
                if a.starts_with('-') && a.len() > 1 && a != "-" { return None; }
                files.push(a.clone());
                i += 1;
            }
            if files.len() > 1 { return None; }
            if let Some(f) = files.first() { file = Some(f.clone()); }
            if lines.is_none() && bytes.is_none() { lines = Some(10); }
            kind = PlanKind::Head { is_head, lines, bytes };
        }
        _ => return None,
    }
    if !is_first && file.is_some() { return None; }
    Some(PlanStage { kind, file })
}

fn build_generator(plan: &PlanKind, idx: usize, rt: StageRt, _ctx_vfs: Rc<RefCell<Vfs>>) -> Option<Box<dyn InputStream>> {
    match plan {
        PlanKind::Yes(args) => {
            let text = if args.is_empty() { "y".to_string() } else { args.join(" ") };
            let mut line = text.into_bytes();
            line.push(b'\n');
            Some(Box::new(YesStage { line, rt }))
        }
        PlanKind::Seq { nums, sep, .. } => {
            let (first, step, last): (f64, f64, f64) = match nums.len() {
                1 => (1.0, 1.0, nums[0].parse().ok()?),
                2 => (nums[0].parse().ok()?, 1.0, nums[1].parse().ok()?),
                3 => (nums[0].parse().ok()?, nums[1].parse().ok()?, nums[2].parse().ok()?),
                _ => return None,
            };
            if step == 0.0 { return None; }
            let is_int = nums.iter().all(|n| !n.contains('.') && !n.contains('e'));
            Some(Box::new(SeqStage {
                first: first as i64, step: step as i64, last: last as i64, current: first as i64,
                is_int,
                f_first: first, f_step: step, f_last: last, f_current: first,
                sep: sep.clone().into_bytes(), rt, exhausted: false,
            }))
        }
        _ => None,
    }
}

fn build_filter(plan: &PlanKind, upstream: Box<dyn InputStream>, idx: usize, rt: StageRt, _vfs: Rc<RefCell<Vfs>>) -> Option<Box<dyn InputStream>> {
    match plan {
        PlanKind::Cat => Some(Box::new(CatStage { upstream, idx, rt, done_out: false })),
        PlanKind::Wc { l, w, c, m } => Some(Box::new(WcStage {
            upstream, show_l: *l, show_w: *w, show_c: *c, show_m: *m,
            lines: 0, words: 0, bytes: 0, chars: 0, in_word: false, current_line: 0, idx, rt, done_out: false,
        })),
        PlanKind::Grep { opts, invoked } => {
            let regexes = compile_grep(opts, invoked, false).ok()?;
            Some(Box::new(GrepStage {
                upstream, regexes, invert: opts.invert, count: opts.count, line_no: opts.line_no,
                quiet: opts.quiet, max_count: opts.max_count, matches: 0, line_number: 0, any_match: false,
                line: LineState::default(), idx, rt, done_out: false, pending_out: Vec::new(),
            }))
        }
        PlanKind::Cut { mode_chars, specs, delim, suppress, complement } => Some(Box::new(CutStage {
            upstream, mode_chars: *mode_chars, specs: specs.clone(), delim: delim.unwrap_or('\t'),
            has_delim: delim.is_some(), suppress: *suppress, complement: *complement,
            line: LineState::default(), idx, rt, done_out: false,
        })),
        PlanKind::Sort { reverse } => Some(Box::new(SortStage {
            upstream, reverse: *reverse, lines: Vec::new(), collected: false, emit_idx: 0,
            idx, rt, done_out: false,
        })),
        PlanKind::Uniq { count } => Some(Box::new(UniqStage {
            upstream, count: *count, line: LineState::default(), prev: None, idx, rt, done_out: false,
        })),
        PlanKind::Head { is_head, lines, bytes } => Some(Box::new(HeadStage::new(
            upstream, idx, rt, *is_head, *lines, *bytes,
        ))),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

pub fn run_streaming_pipeline(
    rt: &Runtime,
    argvs: &[Vec<String>],
    stdin: &StdinBuf,
    out: &OutSink,
    _err: &OutSink,
) -> Option<PipelineOutcome> {
    let n = argvs.len();
    if n == 0 { return None; }
    let mut plans = Vec::with_capacity(n);
    for (i, argv) in argvs.iter().enumerate() {
        plans.push(parse_plan_stage(rt, argv, i == 0)?);
    }
    // Load a first-stage file operand before executing anything. Missing files
    // fall back to the legacy path so error wording is unchanged.
    let mut first_file_data: Option<Vec<u8>> = None;
    if let Some(f) = &plans[0].file {
        if f != "-" {
            match rt.vfs.borrow().read_file(f) {
                Ok(d) => first_file_data = Some(d),
                Err(_) => return None,
            }
        }
    }
    let is_generator = matches!(plans[0].kind, PlanKind::Yes(_) | PlanKind::Seq { .. });
    if is_generator && plans[0].file.is_some() { return None; }

    let mut ctx = StreamCtx::new(rt, n);
    let rts: Vec<StageRt> = (0..n).map(|_| StageRt::new()).collect();

    let mut upstream: Box<dyn InputStream>;
    if is_generator {
        upstream = build_generator(&plans[0].kind, 0, rts[0].clone(), ctx.vfs.clone())?;
    } else {
        let source: Box<dyn InputStream> = if let Some(data) = first_file_data {
            Box::new(FileSource { data, pos: 0 })
        } else {
            Box::new(StdinSource { stdin: stdin.clone(), eof: false })
        };
        upstream = build_filter(&plans[0].kind, source, 0, rts[0].clone(), ctx.vfs.clone())?;
    }
    for i in 1..n {
        upstream = build_filter(&plans[i].kind, upstream, i, rts[i].clone(), ctx.vfs.clone())?;
    }

    let mut sink = out.clone();
    loop {
        if ctx.cancelled() {
            // Let filters observe the cancellation when they next run; if we
            // are between chunks, stop here.
            ctx.mark_closed_early(0);
            break;
        }
        let chunk = upstream.read_chunk(&mut ctx);
        if !chunk.data.is_empty() {
            if sink.write_all(&chunk.data).is_err() {
                ctx.limit_hit.set(true);
                break;
            }
        }
        if chunk.eof { break; }
    }

    let cancel_seen = ctx.cancel_seen.get();
    let closed_at = ctx.closed_at.get();
    let mut statuses = Vec::with_capacity(n);
    for i in 0..n {
        let mut st = rts[i].status.get();
        if closed_at != usize::MAX && i < closed_at && !rts[i].is_done() && st == 0 {
            st = 141;
        }
        if cancel_seen && st == 0 {
            st = 124;
        }
        statuses.push(st);
    }
    if cancel_seen {
        ctx.limit_hit.set(true);
    }
    let line_overflow = ctx.line_overflow.get();
    if line_overflow {
        let mut err = _err.clone();
        let _ = err.write_all(b"pipeline stream limit exceeded\n");
        ctx.limit_hit.set(true);
    }
    let stats = ctx.stats.into_inner();
    let limit_hit = ctx.limit_hit.get();
    *rt.last_pipeline_stats.borrow_mut() = Some(stats.clone());
    Some(PipelineOutcome { statuses, stats, limit_hit })
}
