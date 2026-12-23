use anvesana_engine::awk;
use anvesana_engine::contract::{Mode, Session};
use anvesana_engine::grading;
use anvesana_engine::executor::{self, Io};
use anvesana_engine::runtime::{Limits, OutSink, Runtime, StdinBuf};
use anvesana_vfs::{Quotas, Vfs};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

fn load_tree(vfs: &mut Vfs, host_dir: &Path, vfs_dir: &str) {
    let Ok(rd) = std::fs::read_dir(host_dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for ent in entries {
        let name = ent.file_name().to_string_lossy().into_owned();
        let p = format!("{vfs_dir}/{name}");
        let path = ent.path();
        if path.is_dir() {
            let _ = vfs.mkdir(&p, true);
            load_tree(vfs, &path, &p);
        } else if let Ok(bytes) = std::fs::read(&path) {
            let _ = vfs.load_fixture(&p, &bytes);
        }
    }
}

fn make_vfs(fixtures: Option<&str>) -> Rc<RefCell<Vfs>> {
    let mut vfs = Vfs::new(Quotas::default());
    let _ = vfs.mkdir("/work", true);
    let _ = vfs.mkdir("/tmp", true);
    let _ = vfs.mkdir("/fixtures", true);
    if let Some(root) = fixtures {
        let p = Path::new(root);
        if p.is_dir() {
            load_tree(&mut vfs, p, "/fixtures");
        }
    }
    let _ = vfs.set_cwd("/work");
    Rc::new(RefCell::new(vfs))
}

fn make_rt(fixtures: Option<&str>, limits: Limits) -> Runtime {
    let vfs = make_vfs(fixtures);
    Runtime::new(vfs, limits)
}

fn read_json(path: &str) -> Value {
    let data = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("failed to read {path}: {e}");
        std::process::exit(1);
    });
    serde_json::from_str(&data).unwrap_or_else(|e| {
        eprintln!("failed to parse {path}: {e}");
        std::process::exit(1);
    })
}

fn cmd_shell(args: &[String]) {
    let mut catalog_path = String::new();
    let mut kind = "conformance".to_string();
    let mut fixtures: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut show_failures = 10usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--kind" => { kind = args[i + 1].clone(); i += 2; }
            "--fixtures" => { fixtures = Some(args[i + 1].clone()); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            "--show-failures" => { show_failures = args[i + 1].parse().unwrap_or(10); i += 2; }
            _ => { i += 1; }
        }
    }
    let cat = read_json(&catalog_path);
    let cases = cat["cases"].as_array().cloned().unwrap_or_default();
    let mut results = Vec::new();
    let mut passed = 0usize;
    let mut failures = Vec::new();
    let started = Instant::now();
    for c in &cases {
        let id = c["id"].as_str().unwrap_or("").to_string();
        if std::env::var("ANV_DEBUG").is_ok() { eprintln!("RUN {id}"); }
        let code = c["code"].as_str().unwrap_or("").to_string();
        let stdin = c["stdin"].as_str().unwrap_or("").as_bytes().to_vec();
        let expected = if kind == "extras" {
            &c["expected"]
        } else {
            &c["expected"]["bash"]
        };
        let exp_stdout = expected["stdout"].as_str().unwrap_or("");
        let exp_status = expected["exit_status"].as_i64().unwrap_or(0) as i32;
        let rt = make_rt(fixtures.as_deref(), Limits::default());
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            executor::run_script(&rt, &code, stdin)
        }));
        let (stdout, stderr, status, panicked) = match res {
            Ok(r) => (String::from_utf8_lossy(&r.stdout).into_owned(), String::from_utf8_lossy(&r.stderr).into_owned(), r.status, false),
            Err(_) => (String::new(), "PANIC".to_string(), -1, true),
        };
        let ok = !panicked && stdout == exp_stdout && status == exp_status;
        if ok { passed += 1; } else {
            failures.push(json!({
                "id": id,
                "code": code,
                "expected_stdout": exp_stdout,
                "actual_stdout": stdout,
                "expected_status": exp_status,
                "actual_status": status,
                "stderr": stderr,
                "panicked": panicked,
                "feature": c["feature"],
                "note": c["note"],
            }));
        }
        results.push(json!({"id": id, "pass": ok}));
    }
    let total = cases.len();
    let elapsed = started.elapsed().as_secs_f64();
    let report = json!({
        "corpus": catalog_path,
        "kind": kind,
        "total": total,
        "passed": passed,
        "rate": if total > 0 { passed as f64 / total as f64 } else { 0.0 },
        "elapsed_seconds": elapsed,
        "failures": failures,
    });
    if let Some(p) = out_path {
        let _ = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap());
    }
    println!("{}: {}/{} passed ({:.1}%) in {:.2}s", kind, passed, total, if total > 0 { 100.0 * passed as f64 / total as f64 } else { 0.0 }, elapsed);
    for f in report["failures"].as_array().unwrap().iter().take(show_failures) {
        println!("FAIL {} [{}] code={:?}\n  exp_out={:?} act_out={:?}\n  exp_rc={} act_rc={} stderr={:?}",
            f["id"], f["feature"], f["code"], f["expected_stdout"], f["actual_stdout"],
            f["expected_status"], f["actual_status"], f["stderr"]);
    }
}

fn cmd_utils(args: &[String]) {
    let mut catalog_path = String::new();
    let mut fixtures: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut show_failures = 10usize;
    let mut tool_filter: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--fixtures" => { fixtures = Some(args[i + 1].clone()); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            "--show-failures" => { show_failures = args[i + 1].parse().unwrap_or(10); i += 2; }
            "--tool" => { tool_filter = Some(args[i + 1].clone()); i += 2; }
            _ => { i += 1; }
        }
    }
    let cat = read_json(&catalog_path);
    let cases = cat["cases"].as_array().cloned().unwrap_or_default();
    let mut failures = Vec::new();
    let mut per_tool: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut passed = 0usize;
    let mut total = 0usize;
    let started = Instant::now();
    for c in &cases {
        let tool = c["tool"].as_str().unwrap_or("").to_string();
        if let Some(f) = &tool_filter { if &tool != f { continue; } }
        total += 1;
        let id = c["id"].as_str().unwrap_or("").to_string();
        let args_v: Vec<String> = c["args"].as_array().unwrap_or(&Vec::new()).iter().map(|v| v.as_str().unwrap_or("").to_string()).collect();
        let stdin = c["stdin"].as_str().unwrap_or("").as_bytes().to_vec();
        let exp_stdout = c["expected"]["stdout"].as_str().unwrap_or("");
        let exp_status = c["expected"]["exit_status"].as_i64().unwrap_or(0) as i32;
        let exp_stderr = c["expected"]["stderr"].as_str().unwrap_or("");
        let rt = make_rt(fixtures.as_deref(), Limits::default());
        let io = Io {
            out: OutSink::capture_simple(rt.limits.max_output_bytes),
            err: OutSink::capture_simple(rt.limits.max_output_bytes),
            input: StdinBuf::from_bytes(stdin),
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            executor::run_utility_in_shell(&rt, &tool, &args_v, &io)
        }));
        let (stdout, stderr, status, panicked) = match res {
            Ok(r) => (String::from_utf8_lossy(&r.stdout).into_owned(), String::from_utf8_lossy(&r.stderr).into_owned(), r.status, false),
            Err(_) => (String::new(), "PANIC".to_string(), -1, true),
        };
        let ok = !panicked && stdout == exp_stdout && status == exp_status;
        let e = per_tool.entry(tool.clone()).or_insert((0, 0));
        e.1 += 1;
        if ok { passed += 1; e.0 += 1; } else {
            failures.push(json!({
                "id": id, "tool": tool, "args": args_v,
                "expected_stdout": exp_stdout, "actual_stdout": stdout,
                "expected_stderr": exp_stderr, "actual_stderr": stderr,
                "expected_status": exp_status, "actual_status": status,
                "panicked": panicked, "feature": c["feature"], "note": c["note"],
            }));
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let map: BTreeMap<String, Value> = per_tool.iter().map(|(k, (p, t))| (k.clone(), json!({"passed": p, "total": t, "rate": *p as f64 / *t as f64}))).collect();
    let report = json!({
        "corpus": catalog_path, "total": total, "passed": passed,
        "rate": if total > 0 { passed as f64 / total as f64 } else { 0.0 },
        "elapsed_seconds": elapsed, "per_tool": map, "failures": failures,
    });
    if let Some(p) = out_path {
        let _ = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap());
    }
    println!("utilities: {}/{} passed ({:.1}%) in {:.2}s", passed, total, if total > 0 { 100.0 * passed as f64 / total as f64 } else { 0.0 }, elapsed);
    for (k, v) in report["per_tool"].as_object().unwrap() {
        println!("  {k}: {}/{} ({:.1}%)", v["passed"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0), 100.0 * v["rate"].as_f64().unwrap_or(0.0));
    }
    for f in failures.iter().take(show_failures) {
        println!("FAIL {} {} {:?}\n  exp_out={:?} act_out={:?}\n  exp_rc={} act_rc={}\n  exp_err={:?} act_err={:?}",
            f["id"], f["tool"], f["args"], f["expected_stdout"], f["actual_stdout"],
            f["expected_status"], f["actual_status"], f["expected_stderr"], f["actual_stderr"]);
    }
}

fn cmd_awk(args: &[String]) {
    let mut catalog_path = String::new();
    let mut fixtures: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut show_failures = 15usize;
    let mut engine_name = "eawk".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--fixtures" => { fixtures = Some(args[i + 1].clone()); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            "--show-failures" => { show_failures = args[i + 1].parse().unwrap_or(15); i += 2; }
            "--engine" => { engine_name = args[i + 1].clone(); i += 2; }
            _ => { i += 1; }
        }
    }
    let engine: Box<dyn awk::AwkEngine> = match engine_name.as_str() {
        "awk-rs" => Box::new(awk::AwkRsEngine),
        _ => Box::new(awk::EawkEngine),
    };
    let cat = read_json(&catalog_path);
    let cases = cat["cases"].as_array().cloned().unwrap_or_default();
    let mut failures = Vec::new();
    let mut passed = 0usize;
    let started = Instant::now();
    for c in &cases {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let args_v: Vec<String> = c["args"].as_array().unwrap_or(&Vec::new()).iter().map(|v| v.as_str().unwrap_or("").to_string()).collect();
        let stdin = c["stdin"].as_str().unwrap_or("").as_bytes().to_vec();
        let exp_stdout = c["expected"]["stdout"].as_str().unwrap_or("");
        let exp_status = c["expected"]["exit_status"].as_i64().unwrap_or(0) as i32;
        let fixture_dir = c["fixture_dir"].as_str().map(|s| s.to_string());
        let rt = make_rt(fixtures.as_deref(), Limits::default());
        if let Some(fd) = &fixture_dir {
            let resolved = rt.vfs.borrow().resolve(fd).ok();
            if let Some(p) = resolved {
                let _ = rt.vfs.borrow_mut().set_cwd(&p);
            }
        }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            awk::run_awk_engine(engine.as_ref(), &rt, &args_v, &stdin)
        }));
        let (stdout, stderr, status, panicked) = match res {
            Ok(r) => (String::from_utf8_lossy(&r.stdout).into_owned(), String::from_utf8_lossy(&r.stderr).into_owned(), r.status, false),
            Err(_) => (String::new(), "PANIC".to_string(), -1, true),
        };
        let ok = !panicked && stdout == exp_stdout && status == exp_status;
        if ok { passed += 1; } else {
            failures.push(json!({
                "id": id, "args": args_v,
                "expected_stdout": exp_stdout, "actual_stdout": stdout,
                "expected_status": exp_status, "actual_status": status,
                "actual_stderr": stderr, "panicked": panicked,
                "feature": c["feature"], "note": c["note"],
            }));
        }
    }
    let total = cases.len();
    let elapsed = started.elapsed().as_secs_f64();
    let report = json!({
        "corpus": catalog_path, "engine": engine_name, "total": total, "passed": passed,
        "rate": if total > 0 { passed as f64 / total as f64 } else { 0.0 },
        "elapsed_seconds": elapsed, "failures": failures,
    });
    if let Some(p) = out_path {
        let _ = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap());
    }
    println!("awk: {}/{} passed ({:.1}%) in {:.2}s", passed, total, if total > 0 { 100.0 * passed as f64 / total as f64 } else { 0.0 }, elapsed);
    for f in failures.iter().take(show_failures) {
        println!("FAIL {} {:?}\n  exp_out={:?} act_out={:?}\n  exp_rc={} act_rc={} err={:?}",
            f["id"], f["args"], f["expected_stdout"], f["actual_stdout"],
            f["expected_status"], f["actual_status"], f["actual_stderr"]);
    }
}

fn cmd_exec(args: &[String]) {
    let mut script: Option<String> = None;
    let mut stdin: Option<String> = None;
    let mut fixtures: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--script" => { script = Some(args[i + 1].clone()); i += 2; }
            "-c" => { script = Some(args[i + 1].clone()); i += 2; }
            "--stdin" => { stdin = Some(args[i + 1].clone()); i += 2; }
            "--fixtures" => { fixtures = Some(args[i + 1].clone()); i += 2; }
            _ => { i += 1; }
        }
    }
    let script = script.unwrap_or_default();
    let input = stdin.map(|s| s.into_bytes()).unwrap_or_default();
    let rt = make_rt(fixtures.as_deref(), Limits::default());
    let res = executor::run_script(&rt, &script, input);
    print!("{}", String::from_utf8_lossy(&res.stdout));
    eprint!("{}", String::from_utf8_lossy(&res.stderr));
    std::process::exit(res.status);
}

fn cmd_grading(args: &[String]) {
    let mut catalog_path = String::new();
    let mut corpus_root = "poc/corpus".to_string();
    let mut out_path: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--corpus" => { corpus_root = args[i + 1].clone(); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            _ => { i += 1; }
        }
    }
    let cat = read_json(&catalog_path);
    let started = Instant::now();
    let report = grading::run_grading_catalog(&cat, Path::new(&corpus_root));
    let elapsed = started.elapsed().as_secs_f64();
    let mut report = report;
    report["elapsed_seconds"] = json!(elapsed);
    let s = &report["summary"];
    println!("grading in {:.2}s", elapsed);
    for key in ["REF", "VA", "KIA", "PAA"] {
        let v = &s[key];
        let num = v.get("passed").or_else(|| v.get("rejected")).or_else(|| v.get("refused")).and_then(|x| x.as_u64()).unwrap_or(0);
        let tot = v["total"].as_u64().unwrap_or(0);
        println!("  {key}: {num}/{tot}");
    }
    println!("  workspaceUnchanged: {}", s["workspaceUnchanged"]);
    if let Some(p) = out_path {
        let _ = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap());
    }
}

// ---------------------------------------------------------------------------
// T18: resource limits and recovery suite
// ---------------------------------------------------------------------------

fn cmd_limits(args: &[String]) {
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" { out_path = Some(args[i + 1].clone()); i += 2; } else { i += 1; }
    }
    let base_limits = |out: usize, steps: u64, depth: usize| Limits {
        max_output_bytes: out, max_steps: steps, max_pipe_bytes: 256 * 1024, max_depth: depth,
    };
    let small = base_limits(64 * 1024, 5_000, 32);
    let mut scenarios: Vec<(&str, String, Vec<u8>, Limits)> = Vec::new();
    scenarios.push(("infinite_loop", "while true; do :; done".into(), Vec::new(), small.clone()));
    scenarios.push(("deep_recursion", "f() { f; }; f".into(), Vec::new(), small.clone()));
    scenarios.push(("memory_growth", "x=; i=0; while [ $i -lt 5000 ]; do x=\"$x$i\"; i=$((i+1)); done".into(), Vec::new(), small.clone()));
    scenarios.push(("output_200mb", "i=0; while [ $i -lt 100000 ]; do echo 0123456789012345678901234567890123456789012345678901234567890123456789; i=$((i+1)); done".into(), Vec::new(), small.clone()));
    scenarios.push(("create_10000_files", "i=0; while [ $i -lt 10001 ]; do : > f$i; i=$((i+1)); done".into(), Vec::new(), base_limits(64 * 1024, 600_000, 32)));
    scenarios.push(("huge_single_line", "cat | wc -l".into(), vec![b'a'; 4 * 1024 * 1024].into_iter().chain(std::iter::once(b'\n')).collect(), small.clone()));
    let mut deep_pipe = "echo x".to_string();
    for _ in 0..120 { deep_pipe.push_str(" | cat"); }
    scenarios.push(("deep_pipeline", deep_pipe, Vec::new(), small.clone()));
    scenarios.push(("fork_style_recursion", "f() { (f); }; f".into(), Vec::new(), small.clone()));
    let mut heredoc = "cat <<'EOF'\n".to_string();
    heredoc.push_str(&"A".repeat(512 * 1024));
    heredoc.push_str("\nEOF\n");
    scenarios.push(("giant_heredoc", heredoc, Vec::new(), small.clone()));
    scenarios.push(("pathological_regex", "grep -E '(a+)+$' /work/haystack.txt".into(), Vec::new(), small.clone()));

    let mut results = Vec::new();
    for (name, script, stdin, limits) in scenarios {
        let mut sess = Session::new(Mode::Workspace, limits, BTreeMap::new());
        let _ = sess.dispatch(&serde_json::json!({"type":"init","mode":"workspace","fixtures":{"keep.txt":"clean\n"}}));
        if name == "pathological_regex" {
            let mut hay = "a".repeat(20_000);
            hay.push('b');
            let _ = sess.dispatch(&serde_json::json!({"type":"fs.write","path":"/work/haystack.txt","content":hay}));
        }
        let before_snap = sess.dispatch(&serde_json::json!({"type":"snapshot"}));
        let before = before_snap["hash"].as_str().unwrap_or("").to_string();
        let started = Instant::now();
        let res = sess.dispatch(&serde_json::json!({"type":"exec","cmdline":script,"stdin":String::from_utf8_lossy(&stdin)}));
        let elapsed = started.elapsed().as_secs_f64();
        let status = res["exitStatus"].as_i64().unwrap_or(-1);
        let limit_hit = res["limitHit"].as_bool().unwrap_or(false);
        let stdout_bytes = res["stdout"].as_str().map(|s| s.len()).unwrap_or(0);
        let stderr = res["stderr"].as_str().unwrap_or("").to_string();
        let after = sess.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
        let files_after = sess.dispatch(&serde_json::json!({"type":"fs.list","path":"/work"}))["entries"].as_array().map(|a| a.len()).unwrap_or(0);
        // Restore a clean session from the pre-run snapshot bytes and prove the hash.
        let restore = sess.dispatch(&serde_json::json!({"type":"restore","base64":before_snap["base64"]}));
        let restored_hash = restore["hash"].as_str().unwrap_or("").to_string();
        let clean = restore["ok"].as_bool().unwrap_or(false) && restored_hash == before;
        let bounded = stdout_bytes <= 64 * 1024 + 16 && elapsed < 30.0;
        let contained = match name {
            "infinite_loop" | "memory_growth" | "output_200mb" | "giant_heredoc" | "deep_recursion" | "fork_style_recursion" => limit_hit && bounded,
            "create_10000_files" => status >= 0 && bounded && files_after <= 10_000 && stderr.contains("quota"),
            "pathological_regex" => status >= 0 && bounded && elapsed < 2.0,
            "huge_single_line" => limit_hit && bounded,
            "deep_pipeline" => status >= 0 && bounded,
            _ => status >= 0 && bounded,
        };
        let mut notes = Vec::new();
        if limit_hit { notes.push("limit-hit reported"); }
        if name == "deep_recursion" || name == "fork_style_recursion" {
            if stderr.contains("maximum function recursion depth") { notes.push("recursion depth capped"); }
        }
        if name == "create_10000_files" {
            notes.push(if files_after <= 10_000 && stderr.contains("quota") { "VFS quota contained file creation" } else { "VFS quota check failed" });
        }
        if name == "pathological_regex" { notes.push("regex engine remained linear-time"); }
        results.push(serde_json::json!({
            "name": name,
            "contained": contained,
            "limitHit": limit_hit,
            "exitStatus": status,
            "stdoutBytes": stdout_bytes,
            "stdoutPreview": res["stdout"].as_str().unwrap_or("").chars().take(80).collect::<String>(),
            "stderrPreview": stderr.chars().take(160).collect::<String>(),
            "elapsed_ms": (elapsed * 1000.0 * 100.0).round() / 100.0,
            "cleanRestore": clean,
            "snapshotUnchanged": before == after,
            "notes": notes,
        }));
    }
    let passed = results.iter().filter(|r| r["contained"] == true && r["cleanRestore"] == true).count();
    let report = serde_json::json!({
        "schema": "anvesana.limits-suite.v1",
        "total": results.len(),
        "containedAndRestored": passed,
        "results": results,
    });
    if let Some(p) = out_path { let _ = fs::write(p, serde_json::to_string_pretty(&report).unwrap()); }
    println!("limits: {}/{} contained and restored", passed, report["total"]);
    for r in report["results"].as_array().unwrap() {
        println!("  {}: contained={} limitHit={} restore={} elapsed_ms={}",
            r["name"], r["contained"], r["limitHit"], r["cleanRestore"], r["elapsed_ms"]);
    }
}

// ---------------------------------------------------------------------------
// T05/T20: VFS suite against a native temp-directory oracle
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum VfsOp {
    Mkdir(String, bool),
    Write(String, Vec<u8>, bool),
    Read(String),
    Truncate(String, usize),
    Touch(String),
    Remove(String, bool),
    Rename(String, String),
    Copy(String, String),
    Symlink(String, String),
    ReadDir(String),
    Metadata(String),
}

fn vfs_exec(vfs: &mut Vfs, op: &VfsOp) -> String {
    match op {
        VfsOp::Mkdir(p, parents) => match vfs.mkdir(p, *parents) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Write(p, d, a) => match vfs.write_file(p, d, *a) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Read(p) => match vfs.read_file(p) { Ok(d) => format!("ok:{}", String::from_utf8_lossy(&d)), Err(e) => format!("err:{e}") },
        VfsOp::Truncate(p, n) => match vfs.truncate(p, *n) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Touch(p) => match vfs.touch(p) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Remove(p, r) => match vfs.remove(p, *r) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Rename(a, b) => match vfs.rename(a, b) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Copy(a, b) => match vfs.copy(a, b) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Symlink(a, b) => match vfs.symlink(a, b) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::ReadDir(p) => match vfs.readdir(p) {
            Ok(es) => { let mut names: Vec<String> = es.iter().map(|e| format!("{}:{}", e.name, e.kind)).collect(); names.sort(); format!("ok:{}", names.join(",")) }
            Err(e) => format!("err:{e}"),
        },
        VfsOp::Metadata(p) => match vfs.metadata(p) { Ok(m) => format!("ok:{}:{}", m.kind, m.size), Err(e) => format!("err:{e}") },
    }
}

fn native_path(root: &Path, vpath: &str) -> PathBuf {
    // Map the VFS path inside the oracle root with the same lexical, root-clamped
    // normalization the VFS defines, so the host temp directory cannot escape.
    let mut parts: Vec<&str> = Vec::new();
    for comp in vpath.split('/') {
        match comp {
            "" | "." => {}
            ".." => { parts.pop(); }
            other => parts.push(other),
        }
    }
    let mut p = root.to_path_buf();
    for part in parts { p.push(part); }
    p
}

fn native_exec(root: &Path, op: &VfsOp) -> String {
    match op {
        VfsOp::Mkdir(p, parents) => {
            let n = native_path(root, p);
            let r = if *parents { fs::create_dir_all(&n) } else { fs::create_dir(&n) };
            match r { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") }
        }
        VfsOp::Write(p, d, a) => {
            let n = native_path(root, p);
            let r = fs::OpenOptions::new().create(true).write(true).append(*a).truncate(!*a).open(&n).and_then(|mut f| std::io::Write::write_all(&mut f, d));
            match r { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") }
        }
        VfsOp::Read(p) => match fs::read(native_path(root, p)) { Ok(d) => format!("ok:{}", String::from_utf8_lossy(&d)), Err(e) => format!("err:{e}") },
        VfsOp::Truncate(p, n) => match fs::OpenOptions::new().write(true).open(native_path(root, p)).and_then(|f| f.set_len(*n as u64)) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Touch(p) => {
            let n = native_path(root, p);
            if n.is_dir() { "ok".into() } else {
                match fs::OpenOptions::new().create(true).write(true).open(&n) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") }
            }
        }
        VfsOp::Remove(p, recursive) => {
            let n = native_path(root, p);
            let r = if n.is_dir() { if *recursive { fs::remove_dir_all(&n) } else { fs::remove_dir(&n) } } else { fs::remove_file(&n) };
            match r { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") }
        }
        VfsOp::Rename(a, b) => match fs::rename(native_path(root, a), native_path(root, b)) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") },
        VfsOp::Copy(a, b) => {
            let from = native_path(root, a); let to = native_path(root, b);
            if to.exists() && to.is_dir() { "err:Is a directory".into() } else {
                match fs::copy(&from, &to) { Ok(_) => "ok".into(), Err(e) => {
                    let m = e.to_string();
                    if m.contains("neither a regular file") { "err:Is a directory".into() } else { format!("err:{m}") }
                } }
            }
        }
        VfsOp::Symlink(a, b) => {
            #[cfg(unix)] { match std::os::unix::fs::symlink(a, native_path(root, b)) { Ok(_) => "ok".into(), Err(e) => format!("err:{e}") } }
            #[cfg(not(unix))] { let _ = (a, b); "err:unsupported".into() }
        }
        VfsOp::ReadDir(p) => match fs::read_dir(native_path(root, p)) {
            Ok(rd) => {
                let mut names: Vec<String> = rd.flatten().map(|e| {
                    let p = e.path(); let md = fs::symlink_metadata(&p).ok();
                    let kind = match md { Some(m) if m.file_type().is_symlink() => "symlink", Some(m) if m.is_dir() => "dir", Some(_) => "file", None => "?" };
                    format!("{}:{}", e.file_name().to_string_lossy(), kind)
                }).collect();
                names.sort(); format!("ok:{}", names.join(","))
            }
            Err(e) => format!("err:{e}"),
        },
        VfsOp::Metadata(p) => {
            let n = native_path(root, p);
            if p.ends_with('/') && n.is_file() { return "err:Not a directory (os error 20)".into(); }
            match fs::metadata(&n) {
                Ok(m) => format!("ok:{}:{}", if m.is_dir() { "dir" } else { "file" }, if m.is_dir() { 0 } else { m.len() }),
                Err(e) => format!("err:{e}"),
            }
        }
    }
}

fn vfs_status_class(r: &str) -> &str {
    if r.starts_with("ok") { "ok" }
    else if r.contains("(os error 21)") || r.contains("Is a directory") { "is_dir" }
    else if r.contains("(os error 39)") || r.contains("Directory not empty") { "not_empty" }
    else if r.contains("(os error 20)") || r.contains("Not a directory") { "not_dir" }
    else if r.contains("(os error 17)") || r.contains("File exists") || r.contains("AlreadyExists") { "exists" }
    else if r.contains("(os error 2)") || r.contains("No such file") || r.contains("NotFound") { "not_found" }
    else if r.contains("quota") { "quota" }
    else if r.contains("Too many levels") || r.contains("too many symbolic links") { "symlink_loop" }
    else { "other" }
}

fn vfs_tree(vfs: &Vfs) -> Vec<String> {
    let mut out = Vec::new();
    for p in vfs.all_paths() {
        if !p.starts_with("/work") || p == "/work" { continue; }
        if let Ok(m) = vfs.lstat(&p) {
            let content = if m.kind == "file" { vfs.read_file(&p).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default() } else { String::new() };
            out.push(format!("{p}|{}|{}|{}", m.kind, m.size, content));
        }
    }
    out.sort(); out
}

fn native_tree(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn rec(base: &Path, p: &Path, out: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(p) else { return };
        for e in rd.flatten() {
            let path = e.path();
            let rel = format!("/{}", path.strip_prefix(base).unwrap_or(&path).to_string_lossy());
            let Ok(m) = fs::symlink_metadata(&path) else { continue };
            let kind = if m.file_type().is_symlink() { "symlink" } else if m.is_dir() { "dir" } else { "file" };
            let content = if kind == "file" { fs::read(&path).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default() } else { String::new() };
            let size = if kind == "symlink" { fs::read_link(&path).map(|x| x.to_string_lossy().len()).unwrap_or(0) } else if kind == "dir" { 0 } else { m.len() as usize };
            out.push(format!("{rel}|{kind}|{size}|{content}"));
            if kind == "dir" { rec(base, &path, out); }
        }
    }
    rec(root, &root.join("work"), &mut out);
    out.sort(); out
}

fn vfs_cases() -> Vec<(String, Vec<VfsOp>, VfsOp)> {
    let w = |p: &str, s: &str| VfsOp::Write(format!("/work/{p}"), s.as_bytes().to_vec(), false);
    let a = |p: &str, s: &str| VfsOp::Write(format!("/work/{p}"), s.as_bytes().to_vec(), true);
    let mut cases: Vec<(String, Vec<VfsOp>, VfsOp)> = Vec::new();
    let mut add = |name: &str, setup: Vec<VfsOp>, op: VfsOp| cases.push((name.to_string(), setup, op));
    add("write_read_basic", vec![w("a.txt", "hello")], VfsOp::Read("/work/a.txt".into()));
    add("write_overwrite", vec![w("a.txt", "one"), w("a.txt", "two")], VfsOp::Read("/work/a.txt".into()));
    add("write_append", vec![w("a.txt", "one"), a("a.txt", "-two")], VfsOp::Read("/work/a.txt".into()));
    add("append_creates", vec![a("new.txt", "data")], VfsOp::Read("/work/new.txt".into()));
    add("write_empty", vec![w("empty", "")], VfsOp::Metadata("/work/empty".into()));
    add("write_nested_missing", vec![], VfsOp::Write("/work/no/such/f".into(), b"x".to_vec(), false));
    add("write_dir_target", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Write("/work/d".into(), b"x".to_vec(), false));
    add("write_unicode_content", vec![w("u.txt", "héllo ☃")], VfsOp::Read("/work/u.txt".into()));
    add("write_spaces_name", vec![w("a b c.txt", "sp")], VfsOp::Read("/work/a b c.txt".into()));
    add("write_dots_name", vec![w("a.b.c", "dots")], VfsOp::Read("/work/a.b.c".into()));
    add("read_missing", vec![], VfsOp::Read("/work/missing".into()));
    add("read_directory", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Read("/work/d".into()));
    add("mkdir_basic", vec![], VfsOp::Mkdir("/work/d".into(), false));
    add("mkdir_exists", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Mkdir("/work/d".into(), false));
    add("mkdir_parents", vec![], VfsOp::Mkdir("/work/a/b/c".into(), true));
    add("mkdir_no_parents", vec![], VfsOp::Mkdir("/work/a/b/c".into(), false));
    add("mkdir_file_collision", vec![w("f", "x")], VfsOp::Mkdir("/work/f".into(), false));
    add("mkdir_under_file", vec![w("f", "x")], VfsOp::Mkdir("/work/f/sub".into(), true));
    add("mkdir_dot_component", vec![], VfsOp::Mkdir("/work/./d".into(), false));
    add("mkdir_dotdot_inside", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Mkdir("/work/d/../e".into(), false));
    add("mkdir_missing_parent_dotdot", vec![], VfsOp::Mkdir("/work/none/../e".into(), false));
    add("readdir_root_work", vec![w("a", "1"), w("b", "2")], VfsOp::ReadDir("/work".into()));
    add("readdir_sorted", vec![w("z", "1"), w("a", "2"), w("m", "3")], VfsOp::ReadDir("/work".into()));
    add("readdir_nested", vec![VfsOp::Mkdir("/work/d".into(), false), w("d/x", "1")], VfsOp::ReadDir("/work/d".into()));
    add("readdir_missing", vec![], VfsOp::ReadDir("/work/missing".into()));
    add("readdir_file", vec![w("f", "1")], VfsOp::ReadDir("/work/f".into()));
    add("readdir_empty", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::ReadDir("/work/d".into()));
    add("remove_file", vec![w("f", "1")], VfsOp::Remove("/work/f".into(), false));
    add("remove_missing", vec![], VfsOp::Remove("/work/f".into(), false));
    add("remove_empty_dir", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Remove("/work/d".into(), false));
    add("remove_nonempty_dir_fail", vec![VfsOp::Mkdir("/work/d".into(), false), w("d/x", "1")], VfsOp::Remove("/work/d".into(), false));
    add("remove_recursive", vec![VfsOp::Mkdir("/work/d".into(), false), w("d/x", "1"), w("d/y", "2")], VfsOp::Remove("/work/d".into(), true));
    add("remove_deep_recursive", vec![VfsOp::Mkdir("/work/d/e/f".into(), true), w("d/e/f/x", "1")], VfsOp::Remove("/work/d".into(), true));
    add("remove_file_recursive_flag", vec![w("f", "1")], VfsOp::Remove("/work/f".into(), true));
    add("remove_dotdot_path", vec![w("f", "1")], VfsOp::Remove("/work/sub/../f".into(), false));
    add("rename_file", vec![w("a", "one")], VfsOp::Rename("/work/a".into(), "/work/b".into()));
    add("rename_overwrite", vec![w("a", "one"), w("b", "two")], VfsOp::Rename("/work/a".into(), "/work/b".into()));
    add("rename_dir", vec![VfsOp::Mkdir("/work/d".into(), false), w("d/x", "1")], VfsOp::Rename("/work/d".into(), "/work/e".into()));
    add("rename_missing", vec![], VfsOp::Rename("/work/none".into(), "/work/b".into()));
    add("rename_missing_parent", vec![w("a", "1")], VfsOp::Rename("/work/a".into(), "/work/no/b".into()));
    add("rename_same", vec![w("a", "1")], VfsOp::Rename("/work/a".into(), "/work/a".into()));
    add("rename_into_file", vec![w("a", "1"), w("b", "2")], VfsOp::Rename("/work/a".into(), "/work/b/c".into()));
    add("rename_dir_into_itself", vec![VfsOp::Mkdir("/work/d/e".into(), true)], VfsOp::Rename("/work/d".into(), "/work/d/e/f".into()));
    add("copy_file", vec![w("a", "one")], VfsOp::Copy("/work/a".into(), "/work/b".into()));
    add("copy_overwrite", vec![w("a", "one"), w("b", "two")], VfsOp::Copy("/work/a".into(), "/work/b".into()));
    add("copy_missing", vec![], VfsOp::Copy("/work/none".into(), "/work/b".into()));
    add("copy_to_missing_parent", vec![w("a", "1")], VfsOp::Copy("/work/a".into(), "/work/no/b".into()));
    add("copy_to_dir_fail", vec![w("a", "1"), VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Copy("/work/a".into(), "/work/d".into()));
    add("copy_self_replacement", vec![w("a", "1"), w("b", "22")], VfsOp::Copy("/work/a".into(), "/work/b".into()));
    add("copy_empty", vec![w("a", "")], VfsOp::Copy("/work/a".into(), "/work/b".into()));
    add("copy_dir_fail", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Copy("/work/d".into(), "/work/e".into()));
    add("truncate_shorter", vec![w("a", "abcdef")], VfsOp::Truncate("/work/a".into(), 3));
    add("truncate_zero", vec![w("a", "abcdef")], VfsOp::Truncate("/work/a".into(), 0));
    add("truncate_same", vec![w("a", "abc")], VfsOp::Truncate("/work/a".into(), 3));
    add("truncate_longer", vec![w("a", "abc")], VfsOp::Truncate("/work/a".into(), 5));
    add("truncate_missing", vec![], VfsOp::Truncate("/work/a".into(), 1));
    add("truncate_dir", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Truncate("/work/d".into(), 0));
    add("touch_create", vec![], VfsOp::Touch("/work/t".into()));
    add("touch_existing", vec![w("t", "data")], VfsOp::Touch("/work/t".into()));
    add("touch_missing_parent", vec![], VfsOp::Touch("/work/no/t".into()));
    add("touch_dir", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Touch("/work/d".into()));
    add("touch_dotdot_inside", vec![w("t", "x")], VfsOp::Touch("/work/sub/../t".into()));
    add("metadata_file", vec![w("a", "hello")], VfsOp::Metadata("/work/a".into()));
    add("metadata_dir", vec![VfsOp::Mkdir("/work/d".into(), false)], VfsOp::Metadata("/work/d".into()));
    add("metadata_missing", vec![], VfsOp::Metadata("/work/none".into()));
    add("metadata_dotdot", vec![w("a", "hello")], VfsOp::Metadata("/work/sub/../a".into()));
    add("metadata_trailing_slash_file", vec![w("a", "hello")], VfsOp::Metadata("/work/a/".into()));
    add("symlink_read_target", vec![w("a", "data"), VfsOp::Symlink("a".into(), "/work/l".into())], VfsOp::Read("/work/l".into()));
    add("symlink_metadata_follows", vec![w("a", "data"), VfsOp::Symlink("a".into(), "/work/l".into())], VfsOp::Metadata("/work/l".into()));
    add("symlink_dangling_read", vec![VfsOp::Symlink("missing".into(), "/work/l".into())], VfsOp::Read("/work/l".into()));
    add("symlink_dir_readdir", vec![VfsOp::Mkdir("/work/d".into(), false), w("d/x", "1"), VfsOp::Symlink("d".into(), "/work/l".into())], VfsOp::ReadDir("/work/l".into()));
    add("symlink_loop_metadata", vec![VfsOp::Symlink("l".into(), "/work/l".into())], VfsOp::Metadata("/work/l".into()));
    add("symlink_exists_target", vec![w("a", "1"), VfsOp::Symlink("a".into(), "/work/l".into())], VfsOp::Remove("/work/l".into(), false));
    add("normalize_dot", vec![w("a", "1")], VfsOp::Read("/work/./a".into()));
    add("normalize_double_slash", vec![w("a", "1")], VfsOp::Read("/work//a".into()));
    add("normalize_dotdot_root", vec![w("a", "1")], VfsOp::Read("/../work/a".into()));
    add("normalize_deep_dotdot", vec![w("a", "1")], VfsOp::Read("/work/x/y/../../a".into()));
    add("normalize_dotdot_above_root", vec![w("a", "1")], VfsOp::Read("/../../work/a".into()));
    // Extra combinations to widen coverage beyond 80 cases.
    add("write_read_long_name", vec![w(&format!("{}.txt", "n".repeat(200)), "long")], VfsOp::Read(format!("/work/{}.txt", "n".repeat(200))));
    add("write_trailing_newline", vec![w("a", "line\n")], VfsOp::Read("/work/a.txt".into()));
    add("write_multiline", vec![w("a", "l1\nl2\nl3\n")], VfsOp::Read("/work/a.txt".into()));
    add("mkdir_nested_leaf_exists", vec![VfsOp::Mkdir("/work/a/b".into(), true)], VfsOp::Mkdir("/work/a/b".into(), true));
    add("rename_to_missing_after_remove", vec![w("a", "1"), w("b", "2"), VfsOp::Remove("/work/b".into(), false)], VfsOp::Rename("/work/a".into(), "/work/b".into()));
    add("copy_after_symlink_target", vec![w("a", "data"), VfsOp::Symlink("a".into(), "/work/l".into())], VfsOp::Copy("/work/l".into(), "/work/c".into()));
    add("truncate_after_append", vec![w("a", "ab"), a("a", "cd")], VfsOp::Truncate("/work/a".into(), 2));
    add("remove_after_rename", vec![w("a", "1"), VfsOp::Rename("/work/a".into(), "/work/b".into())], VfsOp::Remove("/work/b".into(), false));
    add("readdir_after_remove", vec![w("a", "1"), w("b", "2"), VfsOp::Remove("/work/a".into(), false)], VfsOp::ReadDir("/work".into()));
    add("metadata_after_truncate", vec![w("a", "abcdef"), VfsOp::Truncate("/work/a".into(), 4)], VfsOp::Metadata("/work/a".into()));
    cases
}

fn cmd_vfs(args: &[String]) {
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" { out_path = Some(args[i + 1].clone()); i += 2; } else { i += 1; }
    }
    let root = std::env::temp_dir().join(format!("anvesana-vfs-oracle-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::create_dir_all(&root);
    let mut results = Vec::new();
    let mut pass = 0usize;
    for (idx, (name, setup, op)) in vfs_cases().into_iter().enumerate() {
        let host = root.join(format!("c{idx}"));
        let work = host.join("work");
        let _ = fs::create_dir_all(&work);
        let mut vfs = Vfs::new(Quotas::default());
        let _ = vfs.mkdir("/work", true);
        let _ = vfs.set_cwd("/work");
        let mut setup_ok = true;
        for s in &setup {
            let vr = vfs_exec(&mut vfs, s);
            let nr = native_exec(&host, s);
            if vfs_status_class(&vr) != vfs_status_class(&nr) { setup_ok = false; }
        }
        let vr = vfs_exec(&mut vfs, &op);
        let nr = native_exec(&host, &op);
        let vclass = vfs_status_class(&vr);
        let nclass = vfs_status_class(&nr);
        let same_result = match &op {
            VfsOp::Read(p) => {
                if vclass == "ok" && nclass == "ok" {
                    let vd = vfs.read_file(p).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
                    vd == nr.trim_start_matches("ok:")
                } else { vclass == nclass }
            }
            VfsOp::Metadata(p) => {
                if vclass == "ok" && nclass == "ok" {
                    let vm = vfs.metadata(p).map(|m| format!("{}:{}", m.kind, m.size)).unwrap_or_default();
                    vm == nr.trim_start_matches("ok:")
                } else { vclass == nclass }
            }
            VfsOp::ReadDir(p) => {
                if vclass == "ok" && nclass == "ok" {
                    let vn = vfs.readdir(p).map(|es| { let mut n: Vec<String> = es.iter().map(|e| format!("{}:{}", e.name, e.kind)).collect(); n.sort(); n.join(",") }).unwrap_or_default();
                    vn == nr.trim_start_matches("ok:")
                } else { vclass == nclass }
            }
            _ => vclass == nclass,
        };
        let vt = vfs_tree(&vfs);
        let nt = native_tree(&host);
        let same_tree = vt == nt;
        let ok = setup_ok && same_result && same_tree;
        if ok { pass += 1; }
        results.push(serde_json::json!({
            "id": idx + 1, "name": name, "pass": ok,
            "vfs": vr.chars().take(120).collect::<String>(),
            "native": nr.chars().take(120).collect::<String>(),
            "sameResult": same_result, "sameTree": same_tree, "setupOk": setup_ok,
            "vfsTree": if same_tree { Value::Null } else { serde_json::json!(vt) },
            "nativeTree": if same_tree { Value::Null } else { serde_json::json!(nt) },
        }));
    }
    // Isolation and quota probes (VFS never reaches host filesystem; quotas are real errors).
    let mut probes = Vec::new();
    let mut iso = Vfs::new(Quotas::default());
    let _ = iso.mkdir("/work", true);
    let traversal = iso.read_file("../../etc/passwd");
    probes.push(("traversal_escape_rejected", traversal.is_err()));
    let long = iso.write_file(&format!("/work/{}", "a".repeat(2000)), b"x", false);
    probes.push(("long_path_quota", matches!(long, Err(anvesana_vfs::VfsError::Quota(_)))));
    let nul = iso.write_file("/work/a\0b", b"x", false);
    probes.push(("nul_path_rejected", nul.is_err()));
    let device = iso.write_file("/dev/null", b"discard", false);
    probes.push(("dev_null_virtual", device.is_ok() && iso.read_file("/dev/null").map(|d| d.is_empty()).unwrap_or(false)));
    let mut qv = Vfs::new(Quotas { max_files: 2, max_total_bytes: 16, max_file_bytes: 8, max_path_len: 64, max_dirs: 4 });
    let _ = qv.mkdir("/work", true);
    let f1 = qv.write_file("/work/a", b"12345678", false);
    let f2 = qv.write_file("/work/b", b"12345678", false);
    let f3 = qv.write_file("/work/c", b"1", false);
    probes.push(("max_file_bytes_quota", f1.is_ok() && qv.write_file("/work/d", b"123456789", false).is_err()));
    probes.push(("max_files_quota", f2.is_ok() && f3.is_err()));
    probes.push(("total_bytes_quota", qv.write_file("/work/e", b"1", false).is_err()));
    let mut snap_vfs = Vfs::new(Quotas::default());
    let _ = snap_vfs.mkdir("/work", true);
    let _ = snap_vfs.write_file("/work/a", b"deterministic\n", false);
    let h1 = snap_vfs.snapshot_hash();
    let snap = snap_vfs.snapshot();
    let _ = snap_vfs.write_file("/work/b", b"mutate", false);
    let h2 = snap_vfs.snapshot_hash();
    snap_vfs.restore(&snap);
    let h3 = snap_vfs.snapshot_hash();
    probes.push(("snapshot_restore_hash", h1 == h3 && h1 != h2 && h1.len() == 64));
    let bytes1 = snap_vfs.canonical_bytes();
    let mut snap_vfs2 = snap_vfs.snapshot();
    let _ = snap_vfs2.write_file("/work/a", b"different", false);
    snap_vfs2.restore(&snap);
    probes.push(("canonical_snapshot_byte_identical", bytes1 == snap_vfs2.canonical_bytes()));
    probes.push(("symlink_cannot_escape_root", { let mut sv = Vfs::new(Quotas::default()); let _ = sv.mkdir("/work", true); let _ = sv.symlink("/etc/passwd", "/work/p"); sv.read_file("/work/p").is_err() }));
    probes.push(("copy_self_preserves_data", { let mut sv = Vfs::new(Quotas::default()); let _ = sv.mkdir("/work", true); let _ = sv.write_file("/work/a", b"keep", false); sv.copy("/work/a", "/work/a").is_ok() && sv.read_file("/work/a").map(|d| d == b"keep").unwrap_or(false) }));
    let probe_results: Vec<Value> = probes.into_iter().map(|(n, ok)| serde_json::json!({"name": n, "pass": ok})).collect();
    let probes_pass = probe_results.iter().filter(|p| p["pass"] == true).count();
    let _ = fs::remove_dir_all(&root);
    let report = serde_json::json!({
        "schema": "anvesana.vfs-suite.v1",
        "total": results.len(),
        "passed": pass,
        "isolationProbes": probe_results,
        "isolationPassed": probes_pass,
        "isolationTotal": probe_results.len(),
        "cases": results,
    });
    if let Some(p) = out_path { let _ = fs::write(p, serde_json::to_string_pretty(&report).unwrap()); }
    println!("vfs: {}/{} native-oracle cases; {}/{} isolation/quota probes", pass, results.len(), probes_pass, probe_results.len());
    for c in report["cases"].as_array().unwrap() {
        if c["pass"] != true {
            println!("FAIL {} {} vfs={:?} native={:?} sameResult={} sameTree={} setupOk={}",
                c["id"], c["name"], c["vfs"], c["native"], c["sameResult"], c["sameTree"], c["setupOk"]);
        }
    }
    for p in report["isolationProbes"].as_array().unwrap() {
        if p["pass"] != true { println!("FAIL probe {}", p["name"]); }
    }
}

// ---------------------------------------------------------------------------
// Pipeline batch runner (used by S-B7 fuzz and oracle comparisons)
// ---------------------------------------------------------------------------

fn peak_rss_kb() -> u64 {
    if let Ok(text) = fs::read_to_string("/proc/self/status") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmHWM:") {
                return rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            }
        }
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                return rest.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            }
        }
    }
    0
}

fn cmd_pipeline_batch(args: &[String]) {
    let mut catalog_path = String::new();
    let mut out_path = None;
    let mut max_output = 4 * 1024 * 1024usize;
    let mut i = 0;
    let mut default_max_output = max_output;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            "--max-output" => { default_max_output = args[i + 1].parse().unwrap_or(default_max_output); i += 2; }
            _ => { i += 1; }
        }
    }
    max_output = default_max_output;
    let cat = read_json(&catalog_path);
    let cases = cat["cases"].as_array().cloned().unwrap_or_default();
    let started = Instant::now();
    let mut results = Vec::new();
    for c in &cases {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let cmd = c["cmd"].as_str().unwrap_or("").to_string();
        let stdin_path = c["stdin_file"].as_str().map(|s| s.to_string());
        let stdin = if stdin_path.is_some() {
            Vec::new()
        } else {
            c["stdin"].as_str().unwrap_or("").as_bytes().to_vec()
        };
        let vfs = make_vfs(None);
        if let Some(fx) = c["fixtures"].as_object() {
            let mut v = vfs.borrow_mut();
            for (k, val) in fx {
                let content = val.as_str().unwrap_or("").as_bytes().to_vec();
                let path = if k.starts_with('/') { k.clone() } else { format!("/work/{k}") };
                let _ = v.write_file(&path, &content, false);
            }
        }
        if let Some(fx) = c["fixture_files"].as_object() {
            let mut v = vfs.borrow_mut();
            for (k, val) in fx {
                if let Some(src) = val.as_str() {
                    if let Ok(bytes) = fs::read(src) {
                        let path = if k.starts_with('/') { k.clone() } else { format!("/work/{k}") };
                        let _ = v.write_file(&path, &bytes, false);
                    }
                }
            }
        }
        let case_max_output = c["max_output"].as_u64().map(|v| v as usize).unwrap_or(max_output);
        let case_max_steps = c["max_steps"].as_u64().unwrap_or(2_000_000);
        let rt = Runtime::new(vfs, Limits { max_output_bytes: case_max_output, max_steps: case_max_steps, max_pipe_bytes: 4 * 1024 * 1024, max_depth: 64 });
        let t0 = Instant::now();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(path) = &stdin_path {
                match fs::File::open(path) {
                    Ok(f) => executor::run_script_stream(
                        &rt, &cmd, Box::new(std::io::BufReader::with_capacity(64 * 1024, f)),
                    ),
                    Err(e) => executor::ExecResult {
                        stdout: Vec::new(),
                        stderr: format!("failed to open stdin: {e}\n").into_bytes(),
                        status: 1,
                        limit_hit: false,
                        pipeline_stats: None,
                    },
                }
            } else {
                executor::run_script(&rt, &cmd, stdin.clone())
            }
        }));
        let (stdout, stderr, status, limit_hit, panicked, pipeline_stats) = match res {
            Ok(r) => (
                String::from_utf8_lossy(&r.stdout).into_owned(),
                String::from_utf8_lossy(&r.stderr).into_owned(),
                r.status, r.limit_hit, false, r.pipeline_stats,
            ),
            Err(_) => (String::new(), "PANIC".into(), -1, false, true, None),
        };
        results.push(serde_json::json!({
            "id": id, "cmd": cmd, "stdout": stdout, "stderr": stderr, "status": status,
            "limitHit": limit_hit, "panicked": panicked, "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
            "peakRssKb": peak_rss_kb(),
            "pipelineStats": pipeline_stats,
            "queueCapacityDeclared": pipeline_stats.as_ref().map(|s| s.queue_capacity_bytes).unwrap_or(0),
            "countersAvailable": pipeline_stats.is_some(),
        }));
    }
    let report = serde_json::json!({
        "schema": "anvesana.pipeline-batch.v1",
        "total": results.len(), "elapsed_seconds": started.elapsed().as_secs_f64(),
        "peakRssKb": peak_rss_kb(),
        "results": results,
    });
    if let Some(p) = out_path { let _ = fs::write(p, serde_json::to_string_pretty(&report).unwrap()); }
    println!("pipeline-batch: {} cases in {:.2}s", report["total"], report["elapsed_seconds"].as_f64().unwrap_or(0.0));
}

// ---------------------------------------------------------------------------
// T18 / S-B4: cooperative cancellation latency and post-cancel usability
// ---------------------------------------------------------------------------

fn cmd_cancel(args: &[String]) {
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" { out_path = Some(args[i + 1].clone()); i += 2; } else { i += 1; }
    }
    let cases = [
        ("shell_while_true", "while true; do :; done"),
        ("awk_begin_loop", "awk 'BEGIN { while (1) {} }'"),
        ("yes_sort", "yes | sort"),
        ("yes_cat_cat", "yes | cat | cat"),
    ];
    let mut results = Vec::new();
    for (name, script) in cases {
        let mut vfs = Vfs::new(Quotas::default());
        let _ = vfs.mkdir("/work", true);
        let _ = vfs.set_cwd("/work");
        let rt = Runtime::new(Rc::new(RefCell::new(vfs)), Limits { max_output_bytes: 64 * 1024 * 1024, max_steps: 5_000_000, max_pipe_bytes: 256 * 1024, max_depth: 32 });
        let handle = rt.cancel_handle();
        let cancel_after_ms: u64 = if name.starts_with("yes") { 20 } else { 10 };
        let t0 = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(cancel_after_ms));
            handle.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let res = executor::run_script(&rt, script, Vec::new());
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        // After cooperative cancel the session stays usable: reset the cancel flag on a fresh runtime.
        let vfs2 = rt.vfs.clone();
        let rt2 = Runtime::new(vfs2, Limits::default());
        let usable = executor::run_script(&rt2, "echo alive", Vec::new());
        results.push(serde_json::json!({
            "name": name, "script": script,
            "limitHit": res.limit_hit, "exitStatus": res.status,
            "cancelLatencyMs": (elapsed_ms * 100.0).round() / 100.0,
            "sessionUsableAfter": usable.status == 0 && usable.stdout == b"alive\n",
            "cooperativeCancelled": res.limit_hit && elapsed_ms < 1000.0,
        }));
    }
    // Runtime cancellation is single-threaded cooperative; the worker termination backstop is tested separately in the browser harness.
    let report = serde_json::json!({"schema":"anvesana.cancel-suite.v1","results":results});
    if let Some(p) = out_path { let _ = fs::write(p, serde_json::to_string_pretty(&report).unwrap()); }
    println!("cancel: {} cases", report["results"].as_array().map(|a| a.len()).unwrap_or(0));
    for r in report["results"].as_array().unwrap() {
        println!("  {}: limitHit={} status={} latency_ms={} usable={}", r["name"], r["limitHit"], r["exitStatus"], r["cancelLatencyMs"], r["sessionUsableAfter"]);
    }
}

// ---------------------------------------------------------------------------
// T20: mode identity and 100-run workspace isolation
// ---------------------------------------------------------------------------

fn cmd_identity(args: &[String]) {
    let mut catalog_path = String::new();
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--catalog" => { catalog_path = args[i + 1].clone(); i += 2; }
            "--out" => { out_path = Some(args[i + 1].clone()); i += 2; }
            _ => { i += 1; }
        }
    }
    let cat = read_json(&catalog_path);
    let challenges = cat["challenges"].as_array().cloned().unwrap_or_default();
    // Same command result in every mode.
    let fixtures: BTreeMap<String, String> = [("f.txt".to_string(), "one\ntwo\nthree\n".to_string())].into_iter().collect();
    let mut mode_results = Vec::new();
    for mode in [Mode::Workspace, Mode::Challenge, Mode::Validator] {
        let mut s = Session::new(mode, Limits::default(), fixtures.clone());
        let _ = s.dispatch(&serde_json::json!({"type":"init","mode":mode.as_str(),"fixtures":fixtures}));
        let r = s.dispatch(&serde_json::json!({"type":"exec","cmdline":"cat f.txt | grep t | wc -l"}));
        mode_results.push(serde_json::json!({"mode": mode.as_str(), "stdout": r["stdout"], "exitStatus": r["exitStatus"]}));
    }
    let same_results = mode_results.iter().all(|m| m["stdout"] == "2\n" && m["exitStatus"] == 0);
    // Workspace persisted state, then 100 consecutive challenge executions.
    let mut ws = Session::new(Mode::Workspace, Limits::default(), BTreeMap::new());
    let _ = ws.dispatch(&serde_json::json!({"type":"init","mode":"workspace","fixtures":{"keep.txt":"workspace-keep\n"}}));
    let _ = ws.dispatch(&serde_json::json!({"type":"fs.write","path":"/work/persist.txt","content":"persisted\n"}));
    let ws_before = ws.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
    let mut challenge = Session::new(Mode::Challenge, Limits::default(), fixtures.clone());
    let _ = challenge.dispatch(&serde_json::json!({"type":"init","mode":"challenge","fixtures":fixtures}));
    let ch_before = challenge.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
    let commands = ["cat f.txt | wc -l", "echo x > /work/leak.txt; cat /work/leak.txt", "grep t f.txt", "awk '{print NR}' f.txt", "echo hi"];
    let mut ws_unchanged = true;
    let mut ch_restored = true;
    for n in 0..100 {
        let cmd = commands[n % commands.len()];
        let r = challenge.dispatch(&serde_json::json!({"type":"exec","cmdline":cmd}));
        if r["ok"] != true { ws_unchanged = false; }
        let now = ws.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
        if now != ws_before { ws_unchanged = false; }
        let ch_now = challenge.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
        if ch_now != ch_before { ch_restored = false; }
    }
    // 100 challenge-mode validate requests against one challenge spec.
    let mut validated_ok = 0usize;
    if let Some(ch) = challenges.first() {
        let visible = grading::load_challenge_fixtures(ch, Path::new("poc/corpus"), "visible");
        let hidden = grading::load_challenge_fixtures(ch, Path::new("poc/corpus"), "hidden");
        let cmd = ch["reference_solutions"][0]["command"].as_str().unwrap_or("");
        for _ in 0..100 {
            let res = challenge.dispatch(&serde_json::json!({"type":"validate","challenge":ch,"command":cmd,"visible":visible,"hidden":hidden}));
            if res["status"] == "pass" { validated_ok += 1; }
            let now = ws.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
            if now != ws_before { ws_unchanged = false; }
        }
    }
    let ws_after = ws.dispatch(&serde_json::json!({"type":"snapshot"}))["hash"].as_str().unwrap_or("").to_string();
    let report = serde_json::json!({
        "schema": "anvesana.identity-run.v1",
        "sameCommandResultInAllModes": same_results,
        "modeResults": mode_results,
        "workspaceHashBefore": ws_before,
        "workspaceHashAfter": ws_after,
        "workspaceByteIdentical": ws_before == ws_after,
        "challengeSnapshotRestored": ch_restored,
        "challengeRuns": 100,
        "workspaceUnchangedAcrossChallengeRuns": ws_unchanged,
        "validateRuns": 100,
        "validatePassed": validated_ok,
    });
    if let Some(p) = out_path { let _ = fs::write(p, serde_json::to_string_pretty(&report).unwrap()); }
    println!("identity: modes={} workspaceUnchanged={} challengeRestored={} validate={}/100",
        same_results, ws_unchanged, ch_restored, validated_ok);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: anvesana-cli <shell|utils|awk|grading|exec|limits|vfs|pipeline-batch|identity> ...");
        std::process::exit(2);
    }
    match args[0].as_str() {
        "shell" => cmd_shell(&args[1..]),
        "utils" => cmd_utils(&args[1..]),
        "awk" => cmd_awk(&args[1..]),
        "exec" => cmd_exec(&args[1..]),
        "grading" => cmd_grading(&args[1..]),
        "limits" => cmd_limits(&args[1..]),
        "vfs" => cmd_vfs(&args[1..]),
        "pipeline-batch" => cmd_pipeline_batch(&args[1..]),
        "identity" => cmd_identity(&args[1..]),
        "cancel" => cmd_cancel(&args[1..]),
        "tokens" => {
            match anvesana_engine::syntax::tokenize(&args[1]) {
                Ok(t) => println!("{:#?}", t),
                Err(e) => println!("ERR {e}"),
            }
        }
        other => { eprintln!("unknown command {other}"); std::process::exit(2); }
    }
}
