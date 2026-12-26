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
fn script_files_chmod_shebang_and_arguments_match_bash() {
    let mut sb = Sandbox::new(&[]);
    let script = r#"cat > s.sh <<'EOF'
#!/bin/sh
printf "sh args=%s first=%s zero=%s\\n" "$#" "$1" "$0"
EOF
cat > envbash <<'EOF'
#!/usr/bin/env bash
printf "env args=%s first=%s\\n" "$#" "$1"
EOF
cat > bashscript <<'EOF'
#!/bin/bash
printf "bash args=%s first=%s\\n" "$#" "$1"
EOF
cat > noshebang <<'EOF'
printf "noshebang args=%s first=%s zero=%s\\n" "$#" "$1" "$0"
EOF
chmod +x s.sh envbash bashscript noshebang
sh s.sh a 'b c'
echo sh_rc=$?
bash bashscript x y
echo bash_rc=$?
./s.sh first 'two words'
echo direct_rc=$?
./envbash arg1
./noshebang arg3
chmod -x noshebang
./noshebang
echo noexec_rc=$?
chmod +x noshebang
./noshebang again
sh -c 'printf "dashc=%s\n" "$1"' argv0 value
bash -c 'printf "bashc=%s\n" "$1"' argv0 value
"#;
    let (engine, _bash) = sb.assert_parity(script);
    assert!(engine.stdout.contains("noexec_rc=126"), "{}", engine.stdout);

    let missing = sb.run_engine("./missing-script\n");
    let bash_missing = sb.run_bash("./missing-script\n");
    assert_eq!(missing.status, bash_missing.status);
    assert_ne!(missing.status, 0);
    assert!(!missing.stderr.is_empty());

    let mut unsupported = Sandbox::new(&[("bad", "#!/usr/bin/python3\nprint('no')\n")]);
    let prep = unsupported.run_engine("chmod +x bad\n./bad\n");
    assert_ne!(prep.status, 0);
    assert!(
        prep.stderr.contains("unsupported") && prep.stderr.contains("python3"),
        "unexpected stderr: {:?}",
        prep.stderr
    );
    assert!(prep.stdout.is_empty());
}

#[test]
fn self_calling_scripts_fail_with_recursion_message() {
    let mut sb = Sandbox::new(&[
        ("self.sh", "#!/bin/sh\necho tick\n./self.sh\necho never\n"),
        ("self-sh.sh", "#!/bin/bash\necho shell-tick\nbash self-sh.sh\n"),
    ]);
    let prep = sb.run_engine("chmod +x self.sh self-sh.sh\n");
    assert_eq!(prep.status, 0, "{:?}", prep.stderr);
    let direct = sb.run_engine("./self.sh\n");
    assert_ne!(direct.status, 0);
    assert!(
        direct.stderr.to_lowercase().contains("recursion") || direct.stderr.to_lowercase().contains("depth"),
        "stderr: {:?}",
        direct.stderr
    );
    assert!(!direct.stdout.contains("never"));
    let indirect = sb.run_engine("bash self-sh.sh\n");
    assert_ne!(indirect.status, 0);
    assert!(
        indirect.stderr.to_lowercase().contains("recursion") || indirect.stderr.to_lowercase().contains("depth"),
        "stderr: {:?}",
        indirect.stderr
    );
}

#[test]
fn source_arguments_and_heredoc_dash_strip_tabs_like_bash() {
    let mut sb = Sandbox::new(&[(
        "s.sh",
        "printf 'argc=%s one=%s all=%s\\n' \"$#\" \"$1\" \"$*\"\nreturn 7\n",
    )]);
    let script = concat!(
        "set -- outer1 outer2\n",
        ". ./s.sh a 'b c'\n",
        "echo status=$?\n",
        "printf 'after argc=%s one=%s all=%s\\n' \"$#\" \"$1\" \"$*\"\n",
        "cat <<-EOF\n",
        "\thello there\n",
        "\t\tindented\n",
        "\tEOF\n",
        "cat <<-'Q'\n",
        "\tliteral $HOME\n",
        "\tQ\n",
    );
    sb.assert_parity(script);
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
fn sort_multiple_keys_and_attached_modifiers_match_gnu_sort() {
    let mut sb = Sandbox::new(&[("rows", "b 2 z\na 2 q\nc 10 y\nd 10 x\n")]);
    let script = concat!(
        "sort -k2,2n -k1,1r rows\n",
        "echo ---\n",
        "printf 'a 10\\nb 2\\nc 33\\n' | sort -k2,2nr\n",
        "echo ---\n",
        "printf 'b\\na\\nc\\n' | sort -r\n",
        "echo ---\n",
        "sort -k2,2n -k1,1r rows | head -n 2\n",
    );
    sb.assert_parity(script);
}

#[test]
fn unsupported_sort_character_offsets_fail_loudly() {
    let mut sb = Sandbox::new(&[("a", "a b\n")]);
    for script in ["sort -k1.2 a\n", "sort -k1.2,1.3 a\n"] {
        let res = sb.run_engine(script);
        assert_ne!(res.status, 0, "engine should reject unsupported sort offset in {script}");
        assert!(res.stdout.is_empty(), "stdout for {script}: {:?}", res.stdout);
        assert!(res.stderr.contains("sort"), "stderr for {script}: {:?}", res.stderr);
    }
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
fn find_newer_print0_and_delete_rejection() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "printf 'old\\n' > old\n",
        "printf 'new\\n' > new\n",
        "touch old\n",
        "sleep 1\n",
        "touch new\n",
        "find . -type f -newer old | sort\n",
        "echo ---\n",
        "find . -type f -newer new | sort\n",
        "echo ---\n",
        "find . -type f -print0 | tr '\\0' '\\n' | sort\n",
    );
    sb.assert_parity(script);
    sb.assert_failure_parity("find . -newer missing\n", "find");
    let delete = sb.run_engine("find . -delete\n");
    assert_ne!(delete.status, 0);
    assert!(delete.stdout.is_empty());
    assert!(delete.stderr.contains("find"));
    let still_there = sb.run_engine("cat new\n");
    assert_eq!(still_there.status, 0);
    assert_eq!(still_there.stdout, "new\n");
}

#[test]
fn find_size_rejects_directory_entries_loudly() {
    let mut sb = Sandbox::new(&[("dir/inside", "abc")]);
    for script in [
        "find . -size 0\n",
        "find . -type d -size 0\n",
        "find dir -size +0\n",
    ] {
        let result = sb.run_engine(script);
        assert_ne!(result.status, 0, "find -size on a directory should fail for {script}");
        assert!(
            result.stdout.is_empty(),
            "find -size on a directory must not print bogus matches for {script}: {:?}",
            result.stdout
        );
        assert!(
            result.stderr.contains("find")
                && result.stderr.contains("-size")
                && result.stderr.to_lowercase().contains("directory"),
            "diagnostic for {script}: {:?}",
            result.stderr
        );
    }
    // File-only filtering still works after directories short-circuit on -type.
    sb.assert_parity("find . -type f -size +0 | sort\n");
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

#[test]
fn glob_quoting_no_match_and_tilde_expansion_match_bash() {
    let mut sb = Sandbox::new(&[
        ("a.txt", "a"),
        ("ab.txt", "ab"),
        ("b.log", "b"),
        ("c.txt", "c"),
        ("a b.txt", "space"),
        (".hidden", "h"),
        ("star*file", "s"),
        ("q?x", "q"),
        ("br[1]", "br"),
        ("sub/one.txt", "one"),
        ("sub/two.log", "two"),
        ("home/a.txt", "ha"),
        ("home/sub/one.txt", "hone"),
    ]);
    let script = concat!(
        "HOME=home\n",
        "printf '[%s]\\n' *.nomatch\n",
        "printf '[%s]\\n' \"*.nomatch\"\n",
        "printf '[%s]\\n' '*.nomatch'\n",
        "printf '[%s]\\n' \\*.nomatch\n",
        "echo ---\n",
        "printf '[%s]\\n' *.txt \"*.txt\" '*.txt' \\*.txt\n",
        "printf '[%s]\\n' \"a\"*.txt a\"*\".txt\n",
        "printf '[%s]\\n' ?.txt \"?\"*.txt\n",
        "echo ---\n",
        "printf '[%s]\\n' [ab].txt [!ab].txt [^a].txt\n",
        "printf '[%s]\\n' star\\*file 'star*file' \"star*file\"\n",
        "printf '[%s]\\n' q\\?x br\\[1\\]\n",
        "echo ---\n",
        "printf '[%s]\\n' sub/*.txt \"sub\"/*.txt \"sub/*.txt\"\n",
        "printf '[%s]\\n' \"sub\"/two.log\n",
        "echo ---\n",
        "printf '[%s]\\n' ~ ~/ ~/a.txt ~/sub/*.txt ~/nomatch*\n",
        "printf '[%s]\\n' \"~\" '~' \\~ a~ \"~\"/a.txt ~/\"sub\"/one.txt\n",
        "printf '[%s]\\n' ~unknown_user_anvesana\n",
        "x=~/a.txt\n",
        "y=\"~/a.txt\"\n",
        "z=~/\"sub\"/one.txt\n",
        "printf '[%s]\\n' \"$x\" \"$y\" \"$z\"\n",
        "pat='~'\n",
        "printf '[%s]\\n' $pat \"$pat\"\n",
    );
    sb.assert_parity(script);
}

#[test]
fn expr_arithmetic_strings_comparisons_and_regex_match_gnu_expr() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "expr 1 + 2\n",
        "echo rc=$?\n",
        "expr 2 + 3 '*' 4\n",
        "expr '(' 1 + 2 ')' '*' 3\n",
        "expr 7 / 2\n",
        "expr 7 '%' 3\n",
        "expr abc\n",
        "expr 0\n",
        "echo rc=$?\n",
        "expr ''\n",
        "echo rc=$?\n",
        "expr 01 = 1\n",
        "expr 2 '<' 10\n",
        "expr abc '<' abd\n",
        "expr 0 '|' 5\n",
        "expr 3 '|' 5\n",
        "expr 3 '&' 5\n",
        "expr 0 '&' 5\n",
        "expr abc : a.c\n",
        "expr abc : a.c + 1\n",
        "expr abc : '\\(a.*\\)'\n",
        "expr abc : '\\(x\\)'\n",
        "echo rc=$?\n",
        "expr match abc a.c\n",
        "expr length abcde\n",
        "expr length + 5\n",
        "expr + length\n",
        "expr substr abcde 2 3\n",
        "expr substr abcde 0 2\n",
        "echo rc=$?\n",
        "expr index abcde cd\n",
        "expr index abcde x\n",
        "expr -Q\n",
    );
    sb.assert_parity(script);
    let failures: &[(&str, &str)] = &[
        ("expr", "expr"),
        ("expr 1 +", "expr"),
        ("expr 1 2", "expr"),
        ("expr 1 / 0", "expr"),
        ("expr abc + 1", "expr"),
        ("expr '(' 1 + 2", "expr"),
        ("expr 1 + 2 ')'", "expr"),
        ("expr abc : '['", "expr"),
    ];
    for (cmd, prog) in failures {
        sb.assert_failure_parity(&format!("{cmd}\n"), prog);
    }
}

#[test]
fn sed_range_addresses_match_gnu_sed() {
    let mut sb = Sandbox::new(&[("r.txt", "a\nb\nc\nd\ne\nb\nc\n")]);
    let script = concat!(
        "sed -n '/b/,/c/p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,/b/p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,/d/p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,$p' r.txt\n",
        "echo ---\n",
        "sed -n '2,4p' r.txt\n",
        "echo ---\n",
        "sed -n '2,$p' r.txt\n",
        "echo ---\n",
        "sed -n '3,/d/p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,2p' r.txt\n",
        "echo ---\n",
        "sed -n '4,2p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,/c/!p' r.txt\n",
        "echo ---\n",
        "sed -n '/b/,/d/{p;}' r.txt\n",
    );
    sb.assert_parity(script);
}

impl Sandbox {
    fn assert_failure_parity(&mut self, script: &str, program: &str) -> (RunResult, RunResult) {
        let engine = self.run_engine(script);
        let bash = self.run_bash(script);
        assert_eq!(
            engine.stdout, bash.stdout,
            "stdout mismatch on failure script: {script}\nengine stderr: {:?}\nbash stderr: {:?}",
            engine.stderr, bash.stderr
        );
        assert_ne!(engine.status, 0, "engine unexpectedly succeeded for {script}");
        assert_ne!(bash.status, 0, "bash unexpectedly succeeded for {script}");
        // GNU coreutils exits 2 for command-line usage errors, while Ubuntu's
        // uutils-based coreutils exits 1 for some of the same errors (and omits
        // the program name from some diagnostics). Both are nonzero failures;
        // shell builtins and successful behavior still require exact parity.
        let host_uses_uutils_usage = program != "bash"
            && engine.status == 2
            && bash.status == 1
            && !bash.stderr.contains(program);
        assert!(
            engine.status == bash.status || host_uses_uutils_usage,
            "exit status mismatch for {script}\nengine stderr: {:?}\nbash stderr: {:?}",
            engine.stderr, bash.stderr
        );
        assert!(
            engine.stderr.contains(program),
            "engine stderr for {script} should mention {program}: {:?}",
            engine.stderr
        );
        assert!(
            !bash.stderr.trim().is_empty(),
            "bash stderr for {script} should report an error: {:?}",
            bash.stderr
        );
        (engine, bash)
    }
}

#[test]
fn unknown_options_fail_loudly_across_utilities_and_builtins() {
    let mut sb = Sandbox::new(&[("a.txt", "x\n")]);
    let cases: &[(&str, &str)] = &[
        ("cat -Q", "cat"),
        ("wc -Q", "wc"),
        ("cut -Q", "cut"),
        ("sort -Q", "sort"),
        ("uniq -Q", "uniq"),
        ("tr -Q", "tr"),
        ("head -Q", "head"),
        ("tail -Q", "tail"),
        ("seq -Q", "seq"),
        ("printf -Q", "printf"),
        ("tee -Q", "tee"),
        ("basename -Q", "basename"),
        ("dirname -Q", "dirname"),
        ("touch -Q", "touch"),
        ("mkdir -Q", "mkdir"),
        ("rm -Q", "rm"),
        ("cp -Q", "cp"),
        ("mv -Q", "mv"),
        ("ln -Q", "ln"),
        ("yes -Q", "yes"),
        ("sleep -Q", "sleep"),
        ("xargs -Q", "xargs"),
        ("env -Q", "env"),
        ("grep -Q", "grep"),
        ("sed -Q", "sed"),
        ("find . -Q", "find"),
        ("awk -Q", "awk"),
        ("ls -z", "ls"),
        ("pwd -Q", "pwd"),
        ("read -Q x", "read"),
        ("set -Q", "set"),
        ("set -o bogus", "set"),
        ("shopt -s bogus", "shopt"),
        ("unset -Q foo", "unset"),
        ("export -Q", "export"),
        ("readonly -Q", "readonly"),
        ("command -Q echo hi", "command"),
        ("umask -Q", "umask"),
        ("declare -Q x", "declare"),
        ("hash -Q", "hash"),
        ("alias -Q", "alias"),
        ("cd -Q", "cd"),
        ("type -Q echo", "type"),
    ];
    for (script, program) in cases {
        sb.assert_failure_parity(&format!("{script}\n"), program);
    }
}

#[test]
fn invalid_option_arguments_fail_loudly() {
    let mut sb = Sandbox::new(&[("a.txt", "x\n")]);
    let cases: &[(&str, &str)] = &[
        ("grep -m nope x a.txt", "grep"),
        ("grep -A nope x a.txt", "grep"),
        ("grep -e", "grep"),
        ("grep", "grep"),
        ("cut", "cut"),
        ("cut -d:: -f1 a.txt", "cut"),
        ("cut -f1,0 a.txt", "cut"),
        ("uniq -f nope a.txt", "uniq"),
        ("uniq -s nope a.txt", "uniq"),
        ("sort -t", "sort"),
        ("sort -k", "sort"),
        ("head -n nope a.txt", "head"),
        ("tail -c nope a.txt", "tail"),
        ("seq nope", "seq"),
        ("seq 1 0 5", "seq"),
        ("seq", "seq"),
        ("printf", "printf"),
        ("printf --", "printf"),
        ("basename", "basename"),
        ("dirname", "dirname"),
        ("touch", "touch"),
        ("mkdir", "mkdir"),
        ("rm", "rm"),
        ("cp", "cp"),
        ("mv", "mv"),
        ("ln", "ln"),
        ("xargs -n nope", "xargs"),
        ("xargs -n", "xargs"),
        ("sleep", "sleep"),
        ("sleep nope", "sleep"),
        ("umask 999", "umask"),
        ("find . -type x", "find"),
        ("find . -size nope", "find"),
        ("find . -mtime nope", "find"),
        ("find . -exec echo {} ", "find"),
        ("shift -Q", "shift"),
        ("xargs -n0", "xargs"),
        ("cut -d: -c1 a.txt", "cut"),
        ("cut -f1 -c1 a.txt", "cut"),
        ("cut -s -c1 a.txt", "cut"),
        ("tr -d a b", "tr"),
        ("tr a b c", "tr"),
        ("tr -ds a", "tr"),
        ("awk", "awk"),
        ("cd /tmp /", "cd"),
    ];
    for (script, program) in cases {
        sb.assert_failure_parity(&format!("{script}\n"), program);
    }
}

#[test]
fn supported_options_match_gnu_and_bash_behavior() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "printf -- '%s\\n' hi\n",
        "printf -v x 'saved\\n'\n",
        "printf '[%s]' \"$x\"\n",
        "touch -c missing; echo touch_rc=$?\n",
        "touch -- -dash; test -e ./-dash && echo dash_created\n",
        "basename \"$(pwd a)\"\n",
        "basename -- /a/b/c.txt\n",
        "basename /a/b/c.txt .txt\n",
        "basename -a /a/b c/d\n",
        "basename -s .txt /a/b.txt c/d.txt\n",
        "dirname -- /a/b\n",
        "dirname -z /a/b\n",
        "yes hello | head -n 2\n",
        "yes -- -Q | head -n 1\n",
        "env -- echo env_ok\n",
        "printf 'a\\nb\\n' | xargs -n1 echo\n",
        "printf 'a b\\n' | xargs echo\n",
        "seq 3\n",
        "seq -s, 1 2 5\n",
        "printf 'abc\\n' | tr a-z A-Z\n",
        "printf 'aabbcc\\n' | tr -ds a b\n",
        "printf 'aabbba\\n' | tr -s a b\n",
        "printf 'a\\na\\nb\\n' > in.txt\n",
        "printf 'a\\na\\nb\\n' | uniq -du; echo uniq_du=$?\n",
        "export FOO=bar; export -p | grep 'FOO='\n",
        "export -n FOO; echo \"FOO=$FOO\"; env | grep '^FOO=' || echo no_foo\n",
        "readonly BAR=baz; readonly -p | grep 'BAR='\n",
        "hash -r; alias -p; echo hash_alias_ok\n",
        "( mkdir sub; cd -P sub; basename \"$(pwd)\"; cd ..; basename \"$(pwd)\" )\n",
        "uniq in.txt out.txt\n",
        "cat out.txt\n",
        "cat -- -dash\n",
        "printf 'b\\na\\n' > ./-sortme\n",
        "sort -- -sortme\n",
        "shopt -s extglob; shopt -q extglob; echo q1=$?\n",
        "shopt -u extglob; shopt -q extglob; echo q2=$?\n",
        "shopt -s extglob; shopt -p extglob; shopt -u extglob; shopt -p extglob\n",
        "umask\n",
        "umask -S\n",
        "umask -p\n",
        "( umask 077; umask; umask -S; umask -p; umask u=rwx,g=rx,o=; umask )\n",
        "( set -euo pipefail; echo set_ok )\n",
    );
    sb.assert_parity(script);
}

#[test]
fn tee_output_error_modes_match_gnu_tee() {
    let mut sb = Sandbox::new(&[]);
    let script = concat!(
        "printf 'a\\nb\\n' | tee -p out-p.txt\n",
        "echo ---\n",
        "printf 'a\\n' | tee --output-error=warn out-warn.txt\n",
        "echo ---\n",
        "printf 'a\\n' | tee --output-error=warn-nopipe out-warn-nopipe.txt\n",
        "echo ---\n",
        "printf 'a\\n' | tee --output-error out-default.txt\n",
        "echo ---\n",
        "printf 'a\\n' | tee --output-error=exit out-exit.txt\n",
        "echo ---\n",
        "printf 'a\\n' | tee --output-error=exit-nopipe out-exit-nopipe.txt\n",
        "cat out-p.txt out-warn.txt out-warn-nopipe.txt out-default.txt out-exit.txt out-exit-nopipe.txt\n",
    );
    sb.assert_parity(script);
    let script = concat!(
        "printf 'x\\n' | tee -p missing/a.txt good.txt\n",
        "echo rc=$?\n",
        "cat good.txt\n",
    );
    sb.assert_parity(script);
    sb.assert_failure_parity("printf 'x\\n' | tee --output-error=bad out.txt\n", "tee");
}

#[test]
fn unsupported_sort_modifiers_fail_loudly() {
    let mut sb = Sandbox::new(&[("a", "2\n10\n")]);
    for script in ["sort -g a\n", "sort -h a\n", "sort -k1,1n -k1,1g a\n"] {
        let res = sb.run_engine(script);
        assert_ne!(res.status, 0, "engine should reject unsupported sort option in {script}");
        assert!(res.stderr.contains("sort"), "stderr for {script}: {:?}", res.stderr);
        assert!(res.stdout.is_empty(), "stdout for {script}: {:?}", res.stdout);
    }
}

#[test]
fn unsupported_hard_links_fail_loudly() {
    let mut sb = Sandbox::new(&[("target.txt", "hi\n")]);
    let result = sb.run_engine("ln target.txt link.txt\n");
    assert!(result.stdout.is_empty());
    assert_ne!(result.status, 0);
    assert!(result.stderr.contains("ln") && result.stderr.contains("hard links"), "stderr: {:?}", result.stderr);
    let ls = sb.run_engine("ls\n");
    assert_eq!(ls.stdout, "target.txt\n");
}


fn content_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../app/src/content")
}

fn json_string_array_commands(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                if key == "command" {
                    if let Some(cmd) = child.as_str() {
                        out.push(cmd.to_string());
                    }
                } else {
                    json_string_array_commands(child, out);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                json_string_array_commands(item, out);
            }
        }
        _ => {}
    }
}

#[test]
fn lesson_and_challenge_commands_match_host_bash_and_gnu_tools() {
    let root = content_dir();
    let lessons_dir = root.join("lessons");
    let mut lesson_files: Vec<PathBuf> = std::fs::read_dir(&lessons_dir)
        .expect("read lessons directory")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    lesson_files.sort();
    assert!(!lesson_files.is_empty(), "no lesson files found at {}", lessons_dir.display());

    let mut total_commands = 0usize;
    for file in &lesson_files {
        let raw = std::fs::read_to_string(file).expect("read lesson");
        let lesson: serde_json::Value = serde_json::from_str(&raw).expect("parse lesson json");
        let mut sb = Sandbox::new(&[]);
        for section in lesson["sections"].as_array().into_iter().flatten() {
            for example in section["examples"].as_array().into_iter().flatten() {
                if let Some(cmd) = example["command"].as_str() {
                    // Run each example in a subshell so shell options/functions
                    // do not leak between separately presented examples while
                    // filesystem changes still persist in the lesson workspace.
                    let script = format!("( {cmd} )\n");
                    let (engine, _bash) = sb.assert_parity(&script);
                    if let Some(expected) = example["output"].as_str() {
                        let actual = engine.stdout.trim_end_matches('\n');
                        assert_eq!(
                            actual,
                            expected,
                            "lesson {} example output mismatch for command: {cmd}",
                            lesson["id"].as_str().unwrap_or("<unknown>")
                        );
                    }
                    total_commands += 1;
                }
            }
        }
    }

    let challenges_dir = root.join("challenges");
    let mut challenge_files: Vec<PathBuf> = std::fs::read_dir(&challenges_dir)
        .expect("read challenges directory")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    challenge_files.sort();
    assert!(!challenge_files.is_empty(), "no challenge files found at {}", challenges_dir.display());

    for file in &challenge_files {
        let raw = std::fs::read_to_string(file).expect("read challenge");
        let challenge: serde_json::Value = serde_json::from_str(&raw).expect("parse challenge json");
        let visible = challenge["fixtures"]["visible"]
            .as_object()
            .expect("visible fixtures");
        let owned: Vec<(String, String)> = visible
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
            .collect();
        let pairs: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let mut sb = Sandbox::new(&pairs);
        for (key, value) in challenge.as_object().expect("challenge object") {
            if key == "reference_solutions" || key == "valid_alternatives" {
                let mut cmds = Vec::new();
                json_string_array_commands(value, &mut cmds);
                for cmd in cmds {
                    sb.assert_parity(&format!("{cmd}\n"));
                    total_commands += 1;
                }
            }
        }
    }
    assert!(total_commands > 0, "no commands collected from lessons/challenges");
}
