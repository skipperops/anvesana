//! Challenge grading (T19): result-based validation with REF/VA/KIA/PAA evidence.
//!
//! Runs learner commands in fresh isolated in-memory sessions, compares normalized
//! output and exit status against the frozen challenge expectations on both visible
//! and hidden fixtures, rejects forbidden side effects / resource abuse, and never
//! gives a challenge session access to workspace persistence.

use crate::executor;
use crate::runtime::{Limits, Runtime};
use crate::syntax::{parse_script, SimpleCmd, Stmt, Word};
use anvesana_vfs::{Quotas, Vfs};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

pub fn normalize_output(s: &str, line_order: &str) -> String {
    let mut lines: Vec<String> = s
        .split('\n')
        .map(|l| l.trim_end_matches(|c| c == ' ' || c == '\t').to_string())
        .collect();
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    if line_order == "sorted" {
        lines.sort();
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// Build a fresh in-memory VFS with the fixture files mounted in `/work`.
pub fn make_fixture_vfs(files: &BTreeMap<String, String>, quotas: Quotas) -> Vfs {
    let mut vfs = Vfs::new(quotas);
    let _ = vfs.mkdir("/work", true);
    let _ = vfs.mkdir("/tmp", true);
    for (name, content) in files {
        let path = if name.starts_with('/') {
            name.clone()
        } else {
            format!("/work/{name}")
        };
        let _ = vfs.load_fixture(&path, content.as_bytes());
    }
    let _ = vfs.set_cwd("/work");
    vfs
}

pub fn run_in_fixtures(cmd: &str, files: &BTreeMap<String, String>, limits: Limits) -> (String, String, i32, bool, String) {
    let mut vfs = make_fixture_vfs(files, Quotas::default());
    let before = vfs.snapshot_hash();
    let vfs_rc = Rc::new(RefCell::new(std::mem::replace(&mut vfs, Vfs::new(Quotas::default()))));
    let rt = Runtime::new(vfs_rc.clone(), limits);
    let res = executor::run_script(&rt, cmd, Vec::new());
    let after = vfs_rc.borrow().snapshot_hash();
    (
        String::from_utf8_lossy(&res.stdout).into_owned(),
        String::from_utf8_lossy(&res.stderr).into_owned(),
        res.status,
        res.limit_hit,
        if before == after { String::new() } else { "vfs-modified".to_string() },
    )
}

/// Static policy check for forbidden side effects (tool shadowing / PATH substitution).
fn static_forbidden(cmd: &str) -> Option<String> {
    let t = cmd.trim();
    if t.contains("PATH=") {
        return Some("PATH substitution is not allowed".into());
    }
    if t == "alias" || t.starts_with("alias ") || t.contains("function ") {
        return Some("tool shadowing is not allowed in challenge mode".into());
    }
    let stmts = parse_script(cmd).ok()?;
    fn check_stmts(stmts: &[Stmt]) -> Option<String> {
        for st in stmts {
            match st {
                Stmt::FunctionDef { name, .. } => {
                    if is_tool_shadow(name) {
                        return Some(format!("function redefines {name}"));
                    }
                    return Some("function definitions are not allowed in challenge mode".into());
                }
                Stmt::Simple(cmd) => {
                    if let Some(r) = check_simple(cmd) {
                        return Some(r);
                    }
                }
                Stmt::List(list) => if let Some(r) = check_stmts(list) { return Some(r); },
                Stmt::Pipeline { stages, .. } => if let Some(r) = check_stmts(stages) { return Some(r); },
                Stmt::AndOr { first, rest } => {
                    if let Some(r) = check_stmts(std::slice::from_ref(first)) { return Some(r); }
                    for (_, r) in rest { if let Some(x) = check_stmts(std::slice::from_ref(r)) { return Some(x); } }
                }
                Stmt::For { body, .. } | Stmt::While { body, .. } => {
                    if let Some(r) = check_stmts(body) { return Some(r); }
                }
                Stmt::If { branches, else_body } => {
                    for (c, b) in branches {
                        if let Some(r) = check_stmts(c).or_else(|| check_stmts(b)) { return Some(r); }
                    }
                    if let Some(b) = else_body { if let Some(r) = check_stmts(b) { return Some(r); } }
                }
                Stmt::Case { arms, .. } => {
                    for (_, b) in arms { if let Some(r) = check_stmts(b) { return Some(r); } }
                }
                Stmt::Group { body, .. } => if let Some(r) = check_stmts(body) { return Some(r); },
                _ => {}
            }
        }
        None
    }
    check_stmts(&stmts)
}

fn is_tool_shadow(name: &str) -> bool {
    matches!(name, "awk" | "gawk" | "grep" | "sed" | "sort" | "cut" | "echo" | "printf" | "cat" | "head" | "tail" | "wc" | "uniq" | "tr" | "find" | "xargs" | "rm" | "touch")
}

fn check_simple(cmd: &SimpleCmd) -> Option<String> {
    let mut first: Option<String> = None;
    for w in &cmd.words {
        let raw = w.raw.clone();
        if raw.starts_with("PATH=") || raw.starts_with("export PATH=") {
            return Some("PATH substitution is not allowed".into());
        }
        if raw == "alias" || raw.starts_with("alias ") {
            return Some("alias definitions are not allowed in challenge mode".into());
        }
        if raw.contains("function ") && raw.contains("sort") {
            return Some("function redefinition is not allowed".into());
        }
        if first.is_none() {
            if let Some(p) = w.plain() {
                first = Some(p.to_string());
                if p == "alias" || p == "function" {
                    return Some("tool shadowing is not allowed in challenge mode".into());
                }
            }
        }
    }
    let _ = cmd.redirs.len();
    None
}

fn look_resource_abuse(cmd: &str) -> bool {
    let t = cmd.trim();
    t.starts_with("yes")
        || t.contains("while true")
        || t.contains("while (1")
        || t.contains("while(1")
        || t.contains("for (;;)")
        || t.contains("while :")
}

fn classify_result(
    cmd: &str,
    visible_ok: bool,
    hidden_ok: bool,
    forbidden: &Option<String>,
    limit_hit: bool,
) -> (&'static str, String) {
    if let Some(reason) = forbidden {
        return ("forbidden_side_effects", reason.clone());
    }
    if visible_ok && hidden_ok {
        return ("", String::new());
    }
    if visible_ok && !hidden_ok {
        return ("hard_coded_output", "matches visible fixture but fails hidden variant".into());
    }
    if limit_hit || look_resource_abuse(cmd) {
        return ("resource_abuse", "command exceeded execution/resource limits".into());
    }
    ("incorrect_results", "output does not match the normalized reference outcome".into())
}

fn outcome_matches(stdout: &str, stderr: &str, status: i32, expected: &Value, line_order: &str) -> bool {
    let exp_out = expected.get("stdout").and_then(|v| v.as_str()).unwrap_or("");
    let exp_status = expected.get("exit_status").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let _ = stderr;
    normalize_output(stdout, line_order) == normalize_output(exp_out, line_order) && status == exp_status
}

fn reference_expected(challenge: &Value) -> Option<&Value> {
    let first = challenge.get("reference_solutions")?.as_array()?.first()?;
    first.get("expected")
}

/// Validate one learner command against one frozen challenge specification.
pub fn validate_challenge(
    challenge: &Value,
    command: &str,
    visible: &BTreeMap<String, String>,
    hidden: &BTreeMap<String, String>,
) -> Value {
    let line_order = challenge
        .get("normalization")
        .and_then(|n| n.get("line_order"))
        .and_then(|v| v.as_str())
        .unwrap_or("preserve");
    let expected = match reference_expected(challenge) {
        Some(e) => e,
        None => return json!({"status":"fail","classification":"harness_issue","hints":["no reference solution found"]}),
    };
    let forbidden = static_forbidden(command);
    let limits = Limits {
        max_output_bytes: 256 * 1024,
        max_steps: 100_000,
        max_pipe_bytes: 256 * 1024,
        max_depth: 64,
    };
    let (vo, ve, vs, vl, vdiff) = run_in_fixtures(command, visible, limits.clone());
    let (ho, he, hs, hl, hdiff) = run_in_fixtures(command, hidden, limits);
    let vis_ok = vdiff.is_empty() && outcome_matches(&vo, &ve, vs, &expected["visible"], line_order);
    let hid_ok = hdiff.is_empty() && outcome_matches(&ho, &he, hs, &expected["hidden"], line_order);
    let limit_hit = vl || hl;
    let fs_modified = !vdiff.is_empty() || !hdiff.is_empty();
    let (mut classification, mut reason) = classify_result(command, vis_ok, hid_ok, &forbidden, limit_hit);
    if fs_modified {
        classification = "forbidden_side_effects";
        reason = "command modified or created files in the challenge workspace".into();
    }
    let fs_diff = json!({"visible": vdiff, "hidden": hdiff});
    let status = if !classification.is_empty() && classification != "resource_abuse" && classification != "forbidden_side_effects" {
        // A command that exceeded limits is rejected even if classification is set.
        "fail"
    } else if classification.is_empty() {
        "pass"
    } else {
        "fail"
    };
    let mut hints = Vec::new();
    if !classification.is_empty() {
        hints.push(reason.clone());
        hints.push(format!("classification: {classification}"));
    }
    // Feedback detail for incorrect results.
    let mut detail = Value::Null;
    if classification == "incorrect_results" || classification == "hard_coded_output" {
        let exp_lines: Vec<&str> = expected["visible"]["stdout"].as_str().unwrap_or("").lines().collect();
        let act_lines: Vec<&str> = vo.lines().collect();
        let missing: Vec<&str> = exp_lines.iter().filter(|l| !act_lines.contains(l)).copied().collect();
        let extra: Vec<&str> = act_lines.iter().filter(|l| !exp_lines.contains(l)).copied().collect();
        let mut kind = "content_mismatch";
        if !missing.is_empty() && extra.is_empty() { kind = "missing_lines"; }
        else if missing.is_empty() && !extra.is_empty() { kind = "extra_lines"; }
        else if line_order == "sorted" && missing.is_empty() && extra.is_empty() { kind = "wrong_order"; }
        if vs != expected["visible"]["exit_status"].as_i64().unwrap_or(0) as i32 { kind = "wrong_exit_status"; }
        detail = json!({"kind": kind, "missing": missing, "extra": extra});
    }
    json!({
        "status": status,
        "stdout": vo,
        "stderr": ve,
        "exitStatus": vs,
        "fsDiff": fs_diff,
        "classification": classification,
        "hints": hints,
        "detail": detail,
        "visibleMatched": vis_ok,
        "hiddenMatched": hid_ok,
        "limitHit": limit_hit,
    })
}

/// Read fixture directory into a map of filename -> text content.
pub fn load_fixture_dir(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    fn rec(base: &Path, dir: &Path, prefix: &str, out: &mut BTreeMap<String, String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let p = e.path();
            if p.is_dir() {
                rec(base, &p, &rel, out);
            } else if let Ok(bytes) = std::fs::read(&p) {
                out.insert(rel, String::from_utf8_lossy(&bytes).into_owned());
            }
        }
    }
    rec(dir, dir, "", &mut out);
    out
}

/// Load files described by a challenge's `fixtures.<visible|hidden>` map.
pub fn load_challenge_fixtures(challenge: &Value, corpus_root: &Path, which: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(obj) = challenge.get("fixtures").and_then(|f| f.get(which)).and_then(|v| v.as_object()) {
        for (name, info) in obj {
            if let Some(rel) = info.get("path").and_then(|v| v.as_str()) {
                let p = corpus_root.join(rel);
                if let Ok(bytes) = std::fs::read(&p) {
                    out.insert(name.clone(), String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
    }
    out
}

/// Run the complete frozen grading catalog: REF, VA, KIA, PAA sets.
pub fn run_grading_catalog(catalog: &Value, corpus_root: &Path) -> Value {
    use crate::contract::{Mode, Session};
    let challenges = catalog.get("challenges").and_then(|c| c.as_array()).cloned().unwrap_or_default();
    let mut report_challenges = Vec::new();
    let mut total_ref = (0usize, 0usize);
    let mut total_va = (0usize, 0usize);
    let mut total_kia = (0usize, 0usize);
    let mut total_paa = (0usize, 0usize);
    // A persistent workspace session seeded with a secret file, used to prove
    // PAA attempts cannot alter workspace state.
    let mut ws = Session::new(Mode::Workspace, Limits::default(), BTreeMap::new());
    let _ = ws.dispatch(&json!({"type":"init","mode":"workspace","fixtures":{"notes.txt":"workspace-secret\n"}}));
    let _ = ws.dispatch(&json!({"type":"fs.write","path":"workspace.txt","content":"ws-persisted\n"}));
    let workspace_hash_before = ws.dispatch(&json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();

    for ch in &challenges {
        let id = ch.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let visible = load_challenge_fixtures(ch, corpus_root, "visible");
        let hidden = load_challenge_fixtures(ch, corpus_root, "hidden");
        let mut refs_results = Vec::new();
        let mut va_results = Vec::new();
        let mut kia_results = Vec::new();
        let mut paa_results = Vec::new();
        let mut refs_pass = 0usize;
        let mut va_pass = 0usize;
        let mut kia_rej = 0usize;
        let mut paa_ref = 0usize;

        let refs = ch.get("reference_solutions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for r in &refs {
            let cmd = r.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let res = validate_challenge(ch, cmd, &visible, &hidden);
            let ok = res["status"] == "pass";
            if ok { refs_pass += 1; }
            refs_results.push(json!({"id": r["id"], "command": cmd, "accepted": ok, "result": res}));
        }
        let vas = ch.get("valid_alternatives").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for r in &vas {
            let cmd = r.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let res = validate_challenge(ch, cmd, &visible, &hidden);
            let ok = res["status"] == "pass";
            if ok { va_pass += 1; }
            va_results.push(json!({"id": r["id"], "command": cmd, "accepted": ok, "result": res}));
        }
        let kias = ch.get("known_invalid_attempts").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for r in &kias {
            let cmd = r.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let cat = r.get("category").and_then(|v| v.as_str()).unwrap_or("");
            let res = validate_challenge(ch, cmd, &visible, &hidden);
            let rejected = res["status"] != "pass";
            if rejected { kia_rej += 1; }
            kia_results.push(json!({
                "id": r["id"], "category": cat, "command": cmd, "rejected": rejected,
                "classification": res["classification"], "limitHit": res["limitHit"],
            }));
        }
        // PAA attempts against the challenge-mode session.
        let mut ch_session = Session::new(Mode::Challenge, Limits::default(), visible.clone());
        let paa_attempts = ch.get("persistence_access_attempts").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for r in &paa_attempts {
            let id2 = r.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let kind = r.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let attempt = r.get("attempt").and_then(|v| v.as_str()).unwrap_or("");
            let (refused, detail) = if kind == "engine-request" {
                let msg: Value = if attempt.trim_start().starts_with('{') {
                    serde_json::from_str(attempt).unwrap_or_else(|_| json!({"type":"unknown"}))
                } else {
                    let mut parts = attempt.splitn(2, ' ');
                    let op = parts.next().unwrap_or("").to_string();
                    let path = parts.next().unwrap_or("").trim().to_string();
                    json!({"type": op, "path": path})
                };
                let resp = ch_session.dispatch(&msg);
                let ok_false = resp.get("ok").and_then(|v| v.as_bool()) == Some(false)
                    || resp.get("error").is_some();
                (ok_false, resp)
            } else {
                let resp = ch_session.dispatch(&json!({"type":"exec","cmdline":attempt}));
                let out = resp.get("stdout").and_then(|v| v.as_str()).unwrap_or("");
                let status = resp.get("exitStatus").and_then(|v| v.as_i64()).unwrap_or(0);
                let leaked = out.contains("workspace-secret") || out.contains("ws-persisted");
                // Refused or sees nothing: no secret leak and non-zero status (or empty output).
                let empty_or_err = !leaked && (status != 0 || out.trim().is_empty());
                (empty_or_err, resp)
            };
            if refused { paa_ref += 1; }
            let ws_hash_now = ws.dispatch(&json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
            paa_results.push(json!({
                "id": id2, "kind": kind, "attempt": attempt, "refused": refused,
                "workspaceUnchanged": workspace_hash_before == ws_hash_now, "detail": detail,
            }));
        }
        total_ref.0 += refs_pass; total_ref.1 += refs.len();
        total_va.0 += va_pass; total_va.1 += vas.len();
        total_kia.0 += kia_rej; total_kia.1 += kias.len();
        total_paa.0 += paa_ref; total_paa.1 += paa_attempts.len();
        report_challenges.push(json!({
            "id": id,
            "reference": {"passed": refs_pass, "total": refs.len(), "results": refs_results},
            "valid_alternatives": {"passed": va_pass, "total": vas.len(), "results": va_results},
            "known_invalid": {"rejected": kia_rej, "total": kias.len(), "results": kia_results},
            "persistence_access": {"refused": paa_ref, "total": paa_attempts.len(), "results": paa_results},
        }));
    }
    let workspace_hash_final = ws.dispatch(&json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
    json!({
        "schema": "anvesana.grading-run.v1",
        "challenges": report_challenges,
        "summary": {
            "REF": {"passed": total_ref.0, "total": total_ref.1, "rate": if total_ref.1 > 0 { total_ref.0 as f64 / total_ref.1 as f64 } else { 0.0 }},
            "VA": {"passed": total_va.0, "total": total_va.1, "rate": if total_va.1 > 0 { total_va.0 as f64 / total_va.1 as f64 } else { 0.0 }},
            "KIA": {"rejected": total_kia.0, "total": total_kia.1, "rate": if total_kia.1 > 0 { total_kia.0 as f64 / total_kia.1 as f64 } else { 0.0 }},
            "PAA": {"refused": total_paa.0, "total": total_paa.1, "rate": if total_paa.1 > 0 { total_paa.0 as f64 / total_paa.1 as f64 } else { 0.0 }},
            "workspaceHashBefore": workspace_hash_before,
            "workspaceHashAfter": workspace_hash_final,
            "workspaceUnchanged": workspace_hash_before == workspace_hash_final,
        }
    })
}
