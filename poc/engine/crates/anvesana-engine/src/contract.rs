//! Engine Contract (T03/T20): stable JSON message dispatch for the shared engine.
//!
//! The same compiled engine serves workspace, challenge, and validator sessions.
//! Mode policy is enforced here at dispatch time; no storage adapter exists in the
//! engine crate, so challenge sessions cannot reach persisted workspace state.

use crate::executor;
use crate::runtime::{Limits, Runtime};
use anvesana_vfs::{Quotas, Vfs};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Workspace,
    Challenge,
    Validator,
}

impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::Workspace => "workspace",
            Mode::Challenge => "challenge",
            Mode::Validator => "validator",
        }
    }
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "workspace" => Some(Mode::Workspace),
            "challenge" => Some(Mode::Challenge),
            "validator" => Some(Mode::Validator),
            _ => None,
        }
    }
    /// Only workspace sessions may use persisted workspace filesystem messages.
    pub fn allows_fs_messages(&self) -> bool {
        matches!(self, Mode::Workspace)
    }
}

pub struct Session {
    pub mode: Mode,
    pub limits: Limits,
    pub vfs: Rc<RefCell<Vfs>>,
    pub rt: Rc<Runtime>,
    pub saved: Option<Vfs>,
}

impl Session {
    pub fn new(mode: Mode, limits: Limits, fixtures: BTreeMap<String, String>) -> Self {
        let mut vfs = Vfs::new(Quotas::default());
        let _ = vfs.mkdir("/work", true);
        let _ = vfs.mkdir("/tmp", true);
        for (name, content) in &fixtures {
            let path = if name.starts_with('/') { name.clone() } else { format!("/work/{name}") };
            if let Some(parent) = path.rsplit_once('/').map(|(p, _)| p) {
                if !parent.is_empty() {
                    let _ = vfs.mkdir(parent, true);
                }
            }
            let _ = vfs.load_fixture(&path, content.as_bytes());
        }
        let _ = vfs.set_cwd("/work");
        let vfs = Rc::new(RefCell::new(vfs));
        let rt = Rc::new(Runtime::new(vfs.clone(), limits.clone()));
        Session { mode, limits, vfs, rt, saved: None }
    }

    pub fn dispatch(&mut self, msg: &Value) -> Value {
        let ty = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match ty {
            "init" => {
                if let Some(m) = msg.get("mode").and_then(|v| v.as_str()).and_then(Mode::parse) {
                    self.mode = m;
                }
                if let Some(l) = msg.get("limits") {
                    if let Ok(lim) = serde_json::from_value::<Limits>(l.clone()) {
                        self.limits = lim;
                        self.rt = Rc::new(Runtime::new(self.vfs.clone(), self.limits.clone()));
                    }
                }
                if let Some(fx) = msg.get("fixtures").and_then(|v| v.as_object()) {
                    let mut vfs = self.vfs.borrow_mut();
                    for (k, v) in fx {
                        let content = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
                        let path = if k.starts_with('/') { k.clone() } else { format!("/work/{k}") };
                        if let Some((parent, _)) = path.rsplit_once('/') {
                            if !parent.is_empty() { let _ = vfs.mkdir(parent, true); }
                        }
                        let _ = vfs.load_fixture(&path, content.as_bytes());
                    }
                }
                json!({"ok": true, "type": "ready", "mode": self.mode.as_str()})
            }
            "exec" => {
                // A replayed workspace-mode payload is refused in non-workspace modes.
                if let Some(m) = msg.get("mode").and_then(|v| v.as_str()) {
                    if Some(m) != Some(self.mode.as_str()) {
                        return json!({"ok": false, "error": "mode mismatch: request refused",
                            "classification": "persistence_access_refused"});
                    }
                }
                let cmdline = msg.get("cmdline").or_else(|| msg.get("cmd")).and_then(|v| v.as_str()).unwrap_or("");
                let stdin = msg.get("stdin").and_then(|v| v.as_str()).unwrap_or("").as_bytes().to_vec();
                // Challenge/validator sessions start each command from a pristine fixture snapshot.
                let pristine = if self.mode != Mode::Workspace { Some(self.vfs.borrow().snapshot()) } else { None };
                let replay = if self.mode != Mode::Workspace {
                    // Fresh runtime state for deterministic runs.
                    Some(Runtime::new(self.vfs.clone(), self.limits.clone()))
                } else { None };
                let rt_ref: &Runtime = replay.as_ref().unwrap_or(&self.rt);
                let res = executor::run_script(rt_ref, cmdline, stdin);
                let stdout = String::from_utf8_lossy(&res.stdout).into_owned();
                let stderr = String::from_utf8_lossy(&res.stderr).into_owned();
                let limit_hit = res.limit_hit;
                let mut events = vec![
                    json!({"type": "stdout", "data": stdout}),
                    json!({"type": "stderr", "data": stderr}),
                    json!({"type": "exit", "status": res.status}),
                ];
                if limit_hit { events.push(json!({"type": "limit-hit"})); }
                let mut out = json!({
                    "ok": true,
                    "stdout": stdout,
                    "stderr": stderr,
                    "exitStatus": res.status,
                    "limitHit": limit_hit,
                    "events": events,
                    "mode": self.mode.as_str(),
                });
                if let Some(stats) = &res.pipeline_stats {
                    out["pipelineStats"] = json!(stats);
                }
                if let Some(snap) = pristine {
                    self.vfs.borrow_mut().restore(&snap);
                }
                if let Value::Object(map) = &mut out {
                    map.insert("fsDiff".into(), json!([]));
                }
                out
            }
            "interrupt" => {
                self.rt.request_cancel();
                json!({"ok": true, "type": "interrupted"})
            }
            "reset" => {
                self.saved = None;
                self.rt = Rc::new(Runtime::new(self.vfs.clone(), self.limits.clone()));
                json!({"ok": true, "type": "ready", "mode": self.mode.as_str()})
            }
            "snapshot" => {
                let vfs = self.vfs.borrow();
                let hash = vfs.snapshot_hash();
                let data = serde_json::to_vec(&*vfs).unwrap_or_default();
                json!({"ok": true, "hash": hash, "size": data.len(),
                    "base64": base64_encode(&data)})
            }
            "restore" => {
                let ok = if let Some(b64) = msg.get("base64").and_then(|v| v.as_str()) {
                    if let Some(bytes) = base64_decode(b64) {
                        match serde_json::from_slice::<Vfs>(&bytes) {
                            Ok(snap) => { self.vfs.borrow_mut().restore(&snap); true }
                            Err(_) => false,
                        }
                    } else { false }
                } else if let Some(hash) = msg.get("hash").and_then(|v| v.as_str()) {
                    self.vfs.borrow().snapshot_hash() == hash
                } else { false };
                if !ok {
                    return json!({"ok": false, "error": "restore failed: invalid snapshot"});
                }
                self.rt = Rc::new(Runtime::new(self.vfs.clone(), self.limits.clone()));
                json!({"ok": true, "type": "ready", "hash": self.vfs.borrow().snapshot_hash()})
            }
            "fs.read" | "fs.list" | "fs.stat" | "fs.write" => {
                if !self.mode.allows_fs_messages() {
                    return json!({"ok": false, "error": "workspace filesystem access is refused in challenge mode",
                        "classification": "persistence_access_refused"});
                }
                self.fs_message(ty, msg)
            }
            "parse" => {
                // Parse-only syntax tree access (B12/S7): no execution and no VFS mutation.
                let script = msg.get("script").or_else(|| msg.get("cmdline")).and_then(|v| v.as_str()).unwrap_or("");
                match crate::syntax::parse_script(script) {
                    Ok(stmts) => {
                        let hash_before = self.vfs.borrow().snapshot_hash();
                        json!({
                            "ok": true,
                            "type": "parsed",
                            "ast": format!("{:#?}", stmts),
                            "statementCount": stmts.len(),
                            "vfsHash": hash_before,
                            "executed": false
                        })
                    }
                    Err(e) => json!({"ok": false, "type": "parse_error", "error": e}),
                }
            }
            "validate" => {
                let command = msg.get("command").and_then(|v| v.as_str()).unwrap_or("");
                let challenge = msg.get("challenge").cloned().unwrap_or(Value::Null);
                let visible = msg.get("visible").and_then(|v| v.as_object()).map(|o| {
                    o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect::<BTreeMap<_, _>>()
                }).unwrap_or_default();
                let hidden = msg.get("hidden").and_then(|v| v.as_object()).map(|o| {
                    o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect::<BTreeMap<_, _>>()
                }).unwrap_or_default();
                crate::grading::validate_challenge(&challenge, command, &visible, &hidden)
            }
            "" => json!({"ok": false, "error": "missing message type"}),
            other => json!({"ok": false, "error": format!("unknown message type: {other}")}),
        }
    }

    fn fs_message(&mut self, ty: &str, msg: &Value) -> Value {
        let path = msg.get("path").and_then(|v| v.as_str()).unwrap_or("/work");
        let mut vfs = self.vfs.borrow_mut();
        match ty {
            "fs.read" => match vfs.read_file(path) {
                Ok(bytes) => json!({"ok": true, "content": String::from_utf8_lossy(&bytes)}),
                Err(e) => json!({"ok": false, "error": e.to_string()}),
            },
            "fs.list" => match vfs.readdir(path) {
                Ok(entries) => json!({"ok": true, "entries": entries.iter().map(|e| json!({
                    "name": e.name, "kind": e.kind, "size": e.size, "mtime": e.mtime
                })).collect::<Vec<_>>()}),
                Err(e) => json!({"ok": false, "error": e.to_string()}),
            },
            "fs.stat" => match vfs.metadata(path) {
                Ok(m) => json!({"ok": true, "kind": m.kind, "size": m.size, "mtime": m.mtime}),
                Err(e) => json!({"ok": false, "error": e.to_string()}),
            },
            "fs.write" => {
                let content = msg.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let append = msg.get("append").and_then(|v| v.as_bool()).unwrap_or(false);
                match vfs.write_file(path, content.as_bytes(), append) {
                    Ok(()) => json!({"ok": true, "hash": vfs.snapshot_hash()}),
                    Err(e) => json!({"ok": false, "error": e.to_string()}),
                }
            }
            _ => json!({"ok": false, "error": "unsupported fs operation"}),
        }
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    for c in s.bytes() {
        if c == b'=' { break; }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        vals.push(v);
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 { return None; }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 { out.push((chunk[1] << 4) | (chunk[2] >> 2)); }
        if chunk.len() > 3 { out.push((chunk[2] << 6) | chunk[3]); }
    }
    Some(out)
}
