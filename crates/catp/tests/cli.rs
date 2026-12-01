use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_catp");

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "catp-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, body: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, body).unwrap();
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cwd: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn default_package_json_preserves_order_and_ansi() {
    let dir = TempDir::new();
    dir.write(
        "package.json",
        br#"{"name":"demo","dependencies":{"a":"1"},"scripts":{"z":"echo z","a":"echo \"hi\"","n":42,"b":true,"arr":[1,2]}}"#,
    );
    let out = run(&dir.0, &[]);
    assert!(out.status.success() && out.stderr.is_empty());
    let expected = concat!(
        "\x1b[1;36mz\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho z\x1b[0m\n",
        "\x1b[1;36ma\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho \"hi\"\x1b[0m\n",
        "\x1b[1;36mn\x1b[0m \x1b[2m->\x1b[0m \x1b[32m42\x1b[0m\n",
        "\x1b[1;36mb\x1b[0m \x1b[2m->\x1b[0m \x1b[32mtrue\x1b[0m\n",
        "\x1b[1;36marr\x1b[0m \x1b[2m->\x1b[0m \x1b[32m[1,2]\x1b[0m\n",
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

#[test]
fn explicit_path_argument() {
    let dir = TempDir::new();
    let file = dir.write(
        "custom.json",
        br#"{"scripts":{"lint":"eslint .","test":"vitest"}}"#,
    );
    let out = run(&dir.0, &[file.to_str().unwrap()]);
    assert!(out.status.success() && out.stderr.is_empty());
    let expected = concat!(
        "\x1b[1;36mlint\x1b[0m \x1b[2m->\x1b[0m \x1b[32meslint .\x1b[0m\n",
        "\x1b[1;36mtest\x1b[0m \x1b[2m->\x1b[0m \x1b[32mvitest\x1b[0m\n",
    );
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

#[test]
fn missing_null_and_empty_scripts_produce_no_output() {
    let dir = TempDir::new();
    for body in [
        br#"{"name":"x"}"#.as_slice(),
        br#"{"scripts":null}"#,
        br#"{"scripts":{}}"#,
    ] {
        let file = dir.write("p.json", body);
        let out = run(&dir.0, &[file.to_str().unwrap()]);
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    }
}

#[test]
fn invalid_json_and_wrong_types_fail() {
    let dir = TempDir::new();
    for body in [
        b"{bad".as_slice(),
        b"{} trailing",
        b"[]",
        b"[null]",
        br#"[{"dev":"vite"}]"#,
        b"null",
        br#"{"scripts":[]}"#,
        br#"{"scripts":"echo"}"#,
        br#"{"scripts":false}"#,
    ] {
        let file = dir.write("bad.json", body);
        let out = run(&dir.0, &[file.to_str().unwrap()]);
        assert!(!out.status.success() && out.stdout.is_empty() && !out.stderr.is_empty());
    }
}

#[test]
fn missing_file_and_extra_arguments_fail() {
    let dir = TempDir::new();
    let missing = run(&dir.0, &[]);
    assert!(!missing.status.success() && missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("package.json"));

    let extra = run(&dir.0, &["a.json", "b.json"]);
    assert!(!extra.status.success() && extra.stdout.is_empty());
    assert!(String::from_utf8_lossy(&extra.stderr).contains("usage: catp [path]"));
}
