use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_catp");

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("catp-test-{}-{}-{}", std::process::id(), label, id));
        fs::create_dir_all(&path).expect("failed to create temp test directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write(&self, name: &str, content: &[u8]) -> PathBuf {
        let file = self.path.join(name);
        fs::write(&file, content).expect("failed to write test fixture");
        file
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_catp(cwd: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("failed to execute catp binary")
}

#[test]
fn reads_default_package_json_with_ansi_and_insertion_order() {
    let dir = TempDir::new("default");
    dir.write(
        "package.json",
        br#"{
            "name": "example",
            "scripts": {
                "z": "echo z",
                "a": "echo \"hi\"",
                "build": "tsc && vite build"
            }
        }"#,
    );

    let output = run_catp(dir.path(), &[]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());

    let expected = concat!(
        "\x1b[1;36mz\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho z\x1b[0m\n",
        "\x1b[1;36ma\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho \"hi\"\x1b[0m\n",
        "\x1b[1;36mbuild\x1b[0m \x1b[2m->\x1b[0m \x1b[32mtsc && vite build\x1b[0m\n",
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn reads_explicit_path_argument() {
    let dir = TempDir::new("explicit");
    let custom = dir.write(
        "other.json",
        br#"{"scripts": {"lint": "eslint .", "test": "vitest run"}}"#,
    );

    let output = run_catp(dir.path(), &[custom.to_str().unwrap()]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());

    let expected = concat!(
        "\x1b[1;36mlint\x1b[0m \x1b[2m->\x1b[0m \x1b[32meslint .\x1b[0m\n",
        "\x1b[1;36mtest\x1b[0m \x1b[2m->\x1b[0m \x1b[32mvitest run\x1b[0m\n",
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn handles_non_string_script_values() {
    let dir = TempDir::new("non-string-values");
    let file = dir.write(
        "pkg.json",
        br#"{"scripts": {"z": "echo z", "n": 42, "b": true, "arr": [1, 2]}}"#,
    );

    let output = run_catp(dir.path(), &[file.to_str().unwrap()]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());

    let expected = concat!(
        "\x1b[1;36mz\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho z\x1b[0m\n",
        "\x1b[1;36mn\x1b[0m \x1b[2m->\x1b[0m \x1b[32m42\x1b[0m\n",
        "\x1b[1;36mb\x1b[0m \x1b[2m->\x1b[0m \x1b[32mtrue\x1b[0m\n",
        "\x1b[1;36marr\x1b[0m \x1b[2m->\x1b[0m \x1b[32m[1,2]\x1b[0m\n",
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn missing_null_and_empty_scripts_exit_zero_with_no_output() {
    let dir = TempDir::new("empty-cases");

    for (name, content) in [
        ("missing.json", br#"{"name": "no-scripts"}"#.as_slice()),
        ("null.json", br#"{"scripts": null}"#.as_slice()),
        ("empty.json", br#"{"scripts": {}}"#.as_slice()),
    ] {
        let file = dir.write(name, content);
        let output = run_catp(dir.path(), &[file.to_str().unwrap()]);
        assert!(output.status.success(), "expected success for {name}");
        assert!(output.stdout.is_empty(), "expected empty stdout for {name}");
        assert!(output.stderr.is_empty(), "expected empty stderr for {name}");
    }
}

#[test]
fn invalid_json_exits_nonzero_with_stderr() {
    let dir = TempDir::new("invalid-json");
    let file = dir.write("broken.json", b"{not valid json");

    let output = run_catp(dir.path(), &[file.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to parse"), "stderr was: {stderr}");
}

#[test]
fn non_object_root_exits_nonzero_with_stderr() {
    let dir = TempDir::new("non-object-root");
    let file = dir.write("array.json", b"[]");

    let output = run_catp(dir.path(), &[file.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("expected a JSON object"),
        "stderr was: {stderr}"
    );
}

#[test]
fn non_object_scripts_exits_nonzero_with_stderr() {
    let dir = TempDir::new("non-object-scripts");
    for (name, body) in [
        ("array.json", br#"{"scripts": ["a"]}"#.as_slice()),
        ("string.json", br#"{"scripts": "echo hi"}"#.as_slice()),
        ("bool.json", br#"{"scripts": false}"#.as_slice()),
    ] {
        let file = dir.write(name, body);
        let output = run_catp(dir.path(), &[file.to_str().unwrap()]);
        assert!(!output.status.success(), "expected failure for {name}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("\"scripts\" must be a JSON object or null"),
            "stderr for {name} was: {stderr}"
        );
    }
}

#[test]
fn missing_file_exits_nonzero_with_stderr() {
    let dir = TempDir::new("missing-file");
    let output = run_catp(dir.path(), &[]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("failed to read"), "stderr was: {stderr}");
    assert!(stderr.contains("package.json"), "stderr was: {stderr}");
}

#[test]
fn extra_arguments_exit_nonzero_with_usage_error() {
    let dir = TempDir::new("extra-args");
    let output = run_catp(dir.path(), &["a.json", "b.json"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("usage: catp [path]"),
        "stderr was: {stderr}"
    );
}
