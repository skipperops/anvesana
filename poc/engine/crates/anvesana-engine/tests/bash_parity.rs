//! Differential tests against real GNU/Bash tools available on the host.
//!
//! Each test builds an isolated engine workspace and a matching host directory,
//! runs the same script through the engine and `bash`, and compares observable
//! behavior. These tests are intentionally independent of the pinned oracle
//! container so they also run in lightweight local/CI environments.

use anvesana_engine::contract::{Mode, Session};
use anvesana_engine::runtime::Limits;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
struct RunResult {
    stdout: String,
    stderr: String,
    status: i32,
}

struct Sandbox {
    engine: Session,
    root: PathBuf,
    work: PathBuf,
}

impl Sandbox {
    fn new(fixtures: &[(&str, &str)]) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "anvesana-bash-parity-{}-{}",
            std::process::id(),
            id
        ));
        let work = root.join("work");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&work).expect("create sandbox workdir");

        let mut map = BTreeMap::new();
        for (name, content) in fixtures {
            map.insert((*name).to_string(), (*content).to_string());
            let path = work.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create fixture parent");
            }
            std::fs::write(path, content).expect("write fixture");
        }
        let engine = Session::new(Mode::Workspace, Limits::default(), map);
        Self { engine, root, work }
    }

    fn run_engine(&mut self, script: &str) -> RunResult {
        let res = self
            .engine
            .dispatch(&json!({"type": "exec", "cmdline": script}));
        RunResult {
            stdout: res["stdout"].as_str().unwrap_or("").to_string(),
            stderr: res["stderr"].as_str().unwrap_or("").to_string(),
            status: res["exitStatus"].as_i64().unwrap_or(-1) as i32,
        }
    }

    fn run_bash(&self, script: &str) -> RunResult {
        let output = Command::new("bash")
            .args(["--noprofile", "--norc", "-c", script])
            .current_dir(&self.work)
            .env_clear()
            .env("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .env("TZ", "UTC")
            .env("HOME", &self.work)
            .output()
            .expect("run host bash");
        RunResult {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            status: output.status.code().unwrap_or(-1),
        }
    }

    fn assert_parity(&mut self, script: &str) -> (RunResult, RunResult) {
        let engine = self.run_engine(script);
        let bash = self.run_bash(script);
        assert_eq!(
            engine.stdout, bash.stdout,
            "stdout mismatch\nscript: {script}\nengine stderr: {:?}\nbash stderr: {:?}",
            engine.stderr, bash.stderr
        );
        assert_eq!(
            engine.status, bash.status,
            "exit status mismatch\nscript: {script}\nengine: {:?}\nbash: {:?}",
            engine, bash
        );
        (engine, bash)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn redirection_digit_is_fd_only_when_adjacent() {
    let mut sb = Sandbox::new(&[("a.log", "first\nsecond\nthird\n")]);
    let script = concat!(
        "head -n 1 < a.log\n",
        "echo 2 > f\n",
        "cat f\n",
        "echo 3>g\n",
        "cat g\n",
        "echo 4 1>h\n",
        "cat h\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "first\n2\n\n4\n");
}

#[test]
fn subshells_isolate_cwd_but_share_writes() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "mkdir -p sub\n",
        "( cd sub; basename \"$(pwd)\"; echo child > made.txt )\n",
        "basename \"$(pwd)\"\n",
        "cat sub/made.txt\n",
        "x=$(cd sub; basename \"$(pwd)\")\n",
        "printf 'cmdsub=%s\\n' \"$x\"\n",
        "basename \"$(pwd)\"\n",
        "cd sub\n",
        "printf 'inline=%s\\n' \"$(pwd | sed 's|.*/||')\"\n",
        "basename \"$(pwd)\"\n",
        "cd .. | cat\n",
        "cd sub\n",
        "cd .. | cat\n",
        "basename \"$(pwd)\"\n",
    );
    sb.assert_parity(script);
}

#[test]
fn subshell_writes_visible_after_command_substitution() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "mkdir -p d\n",
        "v=$(cd d; echo data > f; basename \"$(pwd)\")\n",
        "printf '%s\\n' \"$v\"\n",
        "cat d/f\n",
        "basename \"$(pwd)\"\n",
    );
    sb.assert_parity(script);
}

#[test]
fn errexit_ignores_condition_lists_and_negation() {
    let mut sb = Sandbox::new(&[("a.log", "first\nsecond\n")]);
    let script = concat!(
        "set -e\n",
        "if grep -q zz a.log; then :; fi\n",
        "while false; do :; done\n",
        "until true; do :; done\n",
        "! true\n",
        "! grep -q zz a.log\n",
        "echo ok\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "ok\n");
}

#[test]
fn errexit_ignores_non_final_and_or_operands() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "set -e\n",
        "false && echo nope\n",
        "true || echo nope\n",
        "false && echo nope || true\n",
        "echo ok\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "ok\n");
}

#[test]
fn errexit_applies_to_final_and_or_operand_and_conditions_of_functions() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "f() { false; echo inside; }\n",
        "set -e\n",
        "if f; then echo yes; else echo no; fi\n",
        "echo after\n",
        "f || echo fallback\n",
        "echo done\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "inside\nyes\nafter\ninside\ndone\n");
}

#[test]
fn errexit_exits_on_final_failure_and_function_body_failure() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "f() { false; echo should-not-print; }\n",
        "set -e\n",
        "true && false\n",
        "echo not-reached\n",
    );
    let res = sb.run_engine(script);
    assert_eq!(res.status, 1);
    assert_eq!(res.stdout, "");
    let script2 = concat!(
        "f() { echo before; false; echo after; }\n",
        "set -e\n",
        "f\n",
        "echo not-reached\n",
    );
    let res2 = sb.run_engine(script2);
    assert_eq!(res2.status, 1);
    assert_eq!(res2.stdout, "before\n");
}

#[test]
fn errexit_in_pipeline_stages_and_negated_groups() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "set -e\n",
        "{ false; echo p; } | cat\n",
        "echo after\n",
        "! { false; echo inside; }\n",
        "echo done\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "after\ninside\ndone\n");
}

fn assert_nounset_failure(sb: &mut Sandbox, script: &str, needle: &str) {
    let engine = sb.run_engine(script);
    let bash = sb.run_bash(script);
    assert_eq!(engine.stdout, bash.stdout, "stdout mismatch for {script}");
    assert_ne!(engine.status, 0, "engine should fail for {script}");
    assert_ne!(bash.status, 0, "bash should fail for {script}");
    assert!(
        engine.stderr.contains(needle),
        "engine stderr {:?} missing {needle:?}",
        engine.stderr
    );
    assert!(
        bash.stderr.contains(needle),
        "bash stderr {:?} missing {needle:?}",
        bash.stderr
    );
}

#[test]
fn nounset_unset_variables_abort_script() {
    let mut sb = Sandbox::new(&[]);
    assert_nounset_failure(
        &mut sb,
        "set -u\necho \"$missing\"\necho not-reached\n",
        "unbound variable",
    );
    assert_nounset_failure(
        &mut sb,
        "set -u\necho ${missing}\necho not-reached\n",
        "missing: unbound variable",
    );
    assert_nounset_failure(
        &mut sb,
        "set -u\necho ${#missing}\necho not-reached\n",
        "missing: unbound variable",
    );
    assert_nounset_failure(
        &mut sb,
        "set -u\necho $1\necho not-reached\n",
        "unbound variable",
    );
    assert_nounset_failure(
        &mut sb,
        "set -u\necho $((missing + 1))\necho not-reached\n",
        "missing: unbound variable",
    );
    assert_nounset_failure(
        &mut sb,
        "set -u\necho \"${a[0]}\"\necho not-reached\n",
        "a[0]: unbound variable",
    );
}

#[test]
fn nounset_permits_defaults_empty_specials_and_plus_u() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "set -u\n",
        "printf 'd=%s\\n' \"${missing:-ok}\"\n",
        "printf 'p=[%s]\\n' \"${missing+alt}\"\n",
        "printf 'cp=[%s]\\n' \"${missing:+alt}\"\n",
        "x=${missing:=assigned}\n",
        "printf 'a=%s m=%s\\n' \"$x\" \"$missing\"\n",
        "printf 'at=[%s]\\n' \"$@\"\n",
        "printf 'arr=[%s]\\n' \"${a[@]}\"\n",
        "y=$((z = 4))\n",
        "printf 'y=%s z=%s\\n' \"$y\" \"$z\"\n",
        "set +u\n",
        "printf 'off=[%s]\\n' \"$now_missing\"\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(
        engine.stdout,
        "d=ok\np=[]\ncp=[]\na=assigned m=assigned\nat=[]\narr=[]\ny=4 z=4\noff=[]\n"
    );
}

#[test]
fn find_size_and_mtime_filters_match_gnu_find() {
    let big = "x".repeat(2048);
    let mut sb = Sandbox::new(&[("f1", "a"), ("f2", &big), ("f3", "hello"), ("empty", "")]);
    let script = concat!(
        "find . -type f -size 2k | sort\n",
        "find . -type f -size +1k | sort\n",
        "find . -type f -size -2k | sort\n",
        "find . -type f -size 0 | sort\n",
        "find . -type f -mtime -1 | sort\n",
        "find . -type f -mtime 0 | sort\n",
        "find . -type f -mtime +1 | sort\n",
        "find . -type f -mtime -1 -name 'f*' | sort\n",
    );
    sb.assert_parity(script);
}

#[test]
fn find_rejects_unknown_predicates_and_actions() {
    let mut sb = Sandbox::new(&[("a", "1")]);
    for script in ["find . -bogus\n", "find . -perm 644\n", "find . -delete\n"] {
        let engine = sb.run_engine(script);
        assert_ne!(engine.status, 0, "find should fail for {script}");
        assert!(engine.stdout.is_empty(), "unexpected stdout for {script}: {:?}", engine.stdout);
        assert!(
            engine.stderr.contains("unknown predicate") || engine.stderr.contains("unsupported"),
            "expected diagnostic for {script}, got {:?}",
            engine.stderr
        );
    }
    // The file must not have been deleted by an unsupported action.
    let res = sb.run_engine("cat a\n");
    assert_eq!(res.status, 0);
    assert_eq!(res.stdout, "1");
}

#[test]
fn sort_key_specific_numeric_and_reverse_modifiers() {
    let mut sb = Sandbox::new(&[("data", "a 10\nb 2\nc 33\nd 2\nalpha 1\n")]);
    let script = concat!(
        "sort -k2,2nr data\n",
        "echo ---\n",
        "sort -k2,2n data\n",
        "echo ---\n",
        "sort -k2,2r data\n",
        "echo ---\n",
        "sort -k2,2 -n -r data\n",
        "echo ---\n",
        "printf 'b:2\\na:10\\nc:33\\n' | sort -t: -k2,2nr\n",
    );
    sb.assert_parity(script);
}

#[test]
fn sort_multiple_keys_and_key_from_field_to_line_end() {
    let mut sb = Sandbox::new(&[("rows", "b 2 z\na 2 q\nc 10 y\nd 10 x\ne 3 m\n")]);
    let script = concat!(
        "sort -k2,2n -k1,1 rows\n",
        "echo ---\n",
        "printf 'x 10 tail\\ny 2 tail\\nz 33 tail\\n' | sort -k2 -n -r\n",
    );
    sb.assert_parity(script);
}

#[test]
fn rm_requires_recursive_for_directories_even_when_empty() {
    let mut sb = Sandbox::new(&[("file", "x")]);
    let script = concat!(
        "mkdir emptydir\n",
        "rm emptydir\n",
        "echo status=$?\n",
        "test -d emptydir && echo still-there\n",
        "rm -f emptydir\n",
        "echo f_status=$?\n",
        "test -d emptydir && echo still-there\n",
        "rm -r emptydir\n",
        "echo r_status=$?\n",
        "test -e emptydir || echo removed\n",
    );
    sb.assert_parity(script);
    let engine = sb.run_engine("mkdir emptydir\nrm emptydir\necho rc=$?\n");
    assert_eq!(engine.stdout, "rc=1\n");
    assert!(engine.stderr.contains("Is a directory") || engine.stderr.contains("directory"));
}

#[test]
fn cp_recursive_copies_trees_and_files() {
    let mut sb = Sandbox::new(&[("plain.txt", "plain\n")]);
    let script = concat!(
        "mkdir -p tree/sub tree/empty\n",
        "printf 'top\\n' > tree/top.txt\n",
        "printf 'nested\\n' > tree/sub/nested.txt\n",
        "cp -r tree copy\n",
        "cat copy/top.txt copy/sub/nested.txt\n",
        "test -d copy/empty && echo empty-copied\n",
        "mkdir existing\n",
        "cp -r tree existing\n",
        "cat existing/tree/top.txt\n",
        "cp -r plain.txt copy/plain.txt\n",
        "cat copy/plain.txt\n",
        "cp tree nope\n",
        "echo dir_without_r=$?\n",
        "test -e nope || echo no-nope\n",
        "cp -r missing missing-copy\n",
        "echo missing_status=$?\n",
    );
    sb.assert_parity(script);
}

#[test]
fn cp_recursive_rejects_overwriting_file_with_directory() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "mkdir src\n",
        "printf 'x\\n' > src/x\n",
        "printf 'file\\n' > target\n",
        "cp -r src target\n",
        "echo status=$?\n",
        "cat target\n",
    );
    let (engine, _bash) = sb.assert_parity(script);
    assert_eq!(engine.stdout, "status=1\nfile\n");
}

#[test]
fn input_read_errors_are_reported_by_cat_and_filters() {
    let mut sb = Sandbox::new(&[("ok", "one\ntwo\n")]);
    let script = concat!(
        "mkdir dir\n",
        "cat ok missing_cat\n",
        "echo cat_status=$?\n",
        "cat ok dir\n",
        "echo cat_dir_status=$?\n",
        "sed 's/one/ONE/' ok missing_sed\n",
        "echo sed_status=$?\n",
        "wc -l ok missing_wc\n",
        "echo wc_status=$?\n",
        "cut -c1 ok missing_cut\n",
        "echo cut_status=$?\n",
        "sort ok missing_sort\n",
        "echo sort_status=$?\n",
        "uniq missing_uniq\n",
        "echo uniq_status=$?\n",
        "head -n 1 ok missing_head\n",
        "echo head_status=$?\n",
        "tail -n 1 ok missing_tail\n",
        "echo tail_status=$?\n",
    );
    sb.assert_parity(script);
    // Every utility must emit a diagnostic naming the unreadable operand.
    for (cmd, prog) in [
        ("cat missing\n", "cat"),
        ("sed s/a/b/ missing\n", "sed"),
        ("wc missing\n", "wc"),
        ("cut -c1 missing\n", "cut"),
        ("sort missing\n", "sort"),
        ("uniq missing\n", "uniq"),
        ("head missing\n", "head"),
        ("tail missing\n", "tail"),
    ] {
        let out = sb.run_engine(&format!("{cmd}echo rc=$?\n"));
        assert!(out.stdout.ends_with("rc=1\n") || out.stdout.ends_with("rc=2\n"), "unexpected stdout for {cmd}: {:?}", out.stdout);
        let text = out.stderr;
        assert!(
            text.contains(prog) && text.contains("missing") && text.contains("No such file or directory"),
            "missing diagnostic for {cmd}: {text:?}"
        );
    }
}

#[test]
fn cat_reports_directory_operands_as_errors() {
    let mut sb = Sandbox::new(&[("ok", "data\n")]);
    let script = concat!(
        "mkdir dir\n",
        "cat ok dir\n",
        "echo status=$?\n",
    );
    sb.assert_parity(script);
    let out = sb.run_engine("mkdir dir\ncat dir\n");
    assert!(out.stdout.is_empty());
    assert_eq!(out.status, 1);
    let text = out.stderr.as_str();
    assert!(text.contains("cat") && text.contains("dir") && text.contains("Is a directory"), "got {text:?}");
}

#[test]
fn ls_supports_all_long_and_single_column_options() {
    let mut sb = Sandbox::new(&[("file.txt", "hello\n"), (".hidden", "h\n"), ("other", "xy")]);
    let script = concat!(
        "mkdir sub\n",
        "printf 'x\\n' > sub/inner\n",
        "ls\n",
        "echo ---\n",
        "ls -1\n",
        "echo ---\n",
        "ls -a\n",
        "echo ---\n",
        "ls -1a sub\n",
        "echo ---\n",
        "ls -l file.txt | awk '{print $1, $5, $NF}'\n",
        "echo ---\n",
        "ls -l sub | tail -n +2 | awk '{print $1, $5, $NF}'\n",
        "echo ---\n",
        "ls other file.txt\n",
    );
    sb.assert_parity(script);
}

#[test]
fn ls_rejects_unknown_options_loudly() {
    let mut sb = Sandbox::new(&[("a", "1")]);
    for opt in ["-z", "--color", "-lhq"] {
        let script = format!("ls {opt}\n");
        let result = sb.run_engine(&script);
        assert_eq!(result.stdout, "", "ls {opt} should not print entries");
        assert_ne!(result.status, 0, "ls {opt} should fail");
        assert!(
            result.stderr.contains("invalid option") || result.stderr.contains("unrecognized option"),
            "ls {opt} stderr: {:?}",
            result.stderr
        );
    }
    sb.assert_parity("ls -z\n");
}

#[test]
fn glob_expansion_matches_bash_quoting_and_sorting_rules() {
    let mut sb = Sandbox::new(&[
        ("a.txt", "a"),
        ("ab.txt", "ab"),
        ("b.log", "b"),
        ("c.txt", "c"),
        ("a b.txt", "space"),
        (".hidden", "h"),
        ("sub/one.txt", "one"),
        ("sub/two.log", "two"),
        ("sub/deep/three.txt", "three"),
    ]);
    let script = concat!(
        "printf '[%s]\\n' *\n",
        "echo ---\n",
        "printf '[%s]\\n' *.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' ?.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' [ac].txt\n",
        "echo ---\n",
        "printf '[%s]\\n' [a-b]*.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' sub/*.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' */*.log\n",
        "echo ---\n",
        "printf '[%s]\\n' */\n",
        "echo ---\n",
        "printf '[%s]\\n' nomatch*\n",
        "echo ---\n",
        "printf '[%s]\\n' '*'\n",
        "echo ---\n",
        "printf '[%s]\\n' *.txt \"*.txt\"\n",
        "echo ---\n",
        "printf '[%s]\\n' \\*.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' .*\n",
        "echo ---\n",
        "printf '[%s]\\n' *\".txt\"\n",
        "echo ---\n",
        "printf '[%s]\\n' \"sub\"/*.txt\n",
        "echo ---\n",
        "pat='*.txt'\n",
        "printf '[%s]\\n' $pat\n",
        "echo ---\n",
        "printf '[%s]\\n' \"$pat\"\n",
        "echo ---\n",
        "for f in *.txt; do echo \"f=$f\"; done\n",
    );
    sb.assert_parity(script);
}
