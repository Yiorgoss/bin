use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

const DEFAULT_PATH: &str = "package.json";
const ANSI_KEY: &str = "\x1b[1;36m";
const ANSI_ARROW: &str = "\x1b[2m->\x1b[0m";
const ANSI_VALUE: &str = "\x1b[32m";
const ANSI_RESET: &str = "\x1b[0m";

#[derive(Debug)]
enum AppError {
    Usage,
    ReadFile {
        path: PathBuf,
        source: io::Error,
    },
    ParseJson {
        path: PathBuf,
        source: serde_json::Error,
    },
    InvalidRoot {
        path: PathBuf,
    },
    InvalidScripts {
        path: PathBuf,
    },
    WriteOutput(io::Error),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => write!(f, "usage: catp [path]"),
            Self::ReadFile { path, source } => {
                write!(f, "catp: failed to read {}: {source}", path.display())
            }
            Self::ParseJson { path, source } => {
                write!(f, "catp: failed to parse {}: {source}", path.display())
            }
            Self::InvalidRoot { path } => {
                write!(
                    f,
                    "catp: {}: expected a JSON object at top level",
                    path.display()
                )
            }
            Self::InvalidScripts { path } => {
                write!(
                    f,
                    "catp: {}: \"scripts\" must be a JSON object or null",
                    path.display()
                )
            }
            Self::WriteOutput(source) => write!(f, "catp: failed to write output: {source}"),
        }
    }
}

fn parse_args<I>(args: I) -> Result<PathBuf, AppError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut iter = args.into_iter();
    match (iter.next(), iter.next()) {
        (None, _) => Ok(PathBuf::from(DEFAULT_PATH)),
        (Some(path), None) => Ok(PathBuf::from(path)),
        (Some(_), Some(_)) => Err(AppError::Usage),
    }
}

fn format_scripts(input: &[u8], path: &Path, mut writer: impl Write) -> Result<(), AppError> {
    let value: Value = serde_json::from_slice(input).map_err(|source| AppError::ParseJson {
        path: path.to_path_buf(),
        source,
    })?;

    let root = value.as_object().ok_or_else(|| AppError::InvalidRoot {
        path: path.to_path_buf(),
    })?;

    let scripts = match root.get("scripts") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::Object(map)) => map,
        Some(_) => {
            return Err(AppError::InvalidScripts {
                path: path.to_path_buf(),
            });
        }
    };

    for (key, value) in scripts {
        let write_result = match value {
            Value::String(text) => writeln!(
                writer,
                "{ANSI_KEY}{key}{ANSI_RESET} {ANSI_ARROW} {ANSI_VALUE}{text}{ANSI_RESET}"
            ),
            other => writeln!(
                writer,
                "{ANSI_KEY}{key}{ANSI_RESET} {ANSI_ARROW} {ANSI_VALUE}{other}{ANSI_RESET}"
            ),
        };
        if let Err(err) = write_result {
            if err.kind() == io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(AppError::WriteOutput(err));
        }
    }

    if let Err(err) = writer.flush()
        && err.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(AppError::WriteOutput(err));
    }

    Ok(())
}

fn run<I>(args: I, writer: impl Write) -> Result<(), AppError>
where
    I: IntoIterator<Item = OsString>,
{
    let path = parse_args(args)?;
    let bytes = fs::read(&path).map_err(|source| AppError::ReadFile {
        path: path.clone(),
        source,
    })?;
    format_scripts(&bytes, &path, writer)
}

fn main() -> ExitCode {
    let stdout = io::stdout();
    let writer = BufWriter::new(stdout.lock());
    match run(env::args_os().skip(1), writer) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(io::stderr(), "{err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_to_string(json: &str) -> Result<String, AppError> {
        let mut out = Vec::new();
        format_scripts(json.as_bytes(), Path::new("package.json"), &mut out)?;
        Ok(String::from_utf8(out).expect("output should be valid UTF-8"))
    }

    #[test]
    fn parse_args_defaults_to_package_json() {
        let path = parse_args(Vec::<OsString>::new()).unwrap();
        assert_eq!(path, PathBuf::from("package.json"));
    }

    #[test]
    fn parse_args_accepts_single_explicit_path() {
        let path = parse_args([OsString::from("custom/pkg.json")]).unwrap();
        assert_eq!(path, PathBuf::from("custom/pkg.json"));
    }

    #[test]
    fn parse_args_rejects_extra_arguments() {
        let err = parse_args([OsString::from("a.json"), OsString::from("b.json")]).unwrap_err();
        assert!(matches!(err, AppError::Usage));
        assert_eq!(err.to_string(), "usage: catp [path]");
    }

    #[test]
    fn formats_scripts_with_exact_ansi_and_insertion_order() {
        let json = r#"{
            "name": "demo",
            "scripts": {
                "zebra": "echo zebra",
                "alpha": "echo \"hi\"",
                "middle": "cargo test"
            }
        }"#;
        let output = format_to_string(json).unwrap();
        let expected = concat!(
            "\x1b[1;36mzebra\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho zebra\x1b[0m\n",
            "\x1b[1;36malpha\x1b[0m \x1b[2m->\x1b[0m \x1b[32mecho \"hi\"\x1b[0m\n",
            "\x1b[1;36mmiddle\x1b[0m \x1b[2m->\x1b[0m \x1b[32mcargo test\x1b[0m\n",
        );
        assert_eq!(output, expected);
    }

    #[test]
    fn formats_non_string_script_values_cleanly() {
        let json = r#"{
            "scripts": {
                "num": 42,
                "flag": true,
                "nothing": null,
                "list": [1, 2],
                "obj": {"b": 1, "a": 2}
            }
        }"#;
        let output = format_to_string(json).unwrap();
        let expected = concat!(
            "\x1b[1;36mnum\x1b[0m \x1b[2m->\x1b[0m \x1b[32m42\x1b[0m\n",
            "\x1b[1;36mflag\x1b[0m \x1b[2m->\x1b[0m \x1b[32mtrue\x1b[0m\n",
            "\x1b[1;36mnothing\x1b[0m \x1b[2m->\x1b[0m \x1b[32mnull\x1b[0m\n",
            "\x1b[1;36mlist\x1b[0m \x1b[2m->\x1b[0m \x1b[32m[1,2]\x1b[0m\n",
            "\x1b[1;36mobj\x1b[0m \x1b[2m->\x1b[0m \x1b[32m{\"b\":1,\"a\":2}\x1b[0m\n",
        );
        assert_eq!(output, expected);
    }

    #[test]
    fn missing_scripts_produces_empty_output() {
        assert_eq!(format_to_string(r#"{"name": "demo"}"#).unwrap(), "");
    }

    #[test]
    fn null_scripts_produces_empty_output() {
        assert_eq!(format_to_string(r#"{"scripts": null}"#).unwrap(), "");
    }

    #[test]
    fn empty_scripts_produces_empty_output() {
        assert_eq!(format_to_string(r#"{"scripts": {}}"#).unwrap(), "");
    }

    #[test]
    fn invalid_json_returns_parse_error() {
        let err = format_to_string("{not json").unwrap_err();
        assert!(matches!(err, AppError::ParseJson { .. }));
    }

    #[test]
    fn non_object_root_returns_invalid_root_error() {
        for input in ["[]", "null", "\"text\"", "123", "true"] {
            let err = format_to_string(input).unwrap_err();
            assert!(
                matches!(err, AppError::InvalidRoot { .. }),
                "expected InvalidRoot for {input}, got {err:?}"
            );
        }
    }

    #[test]
    fn non_object_scripts_returns_invalid_scripts_error() {
        for input in [
            r#"{"scripts": []}"#,
            r#"{"scripts": "echo hi"}"#,
            r#"{"scripts": 123}"#,
            r#"{"scripts": false}"#,
            r#"{"scripts": true}"#,
        ] {
            let err = format_to_string(input).unwrap_err();
            assert!(
                matches!(err, AppError::InvalidScripts { .. }),
                "expected InvalidScripts for {input}, got {err:?}"
            );
        }
    }

    #[test]
    fn broken_pipe_is_ignored_cleanly() {
        struct BrokenPipeWriter;

        impl Write for BrokenPipeWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let result = format_scripts(
            br#"{"scripts": {"dev": "vite"}}"#,
            Path::new("package.json"),
            BrokenPipeWriter,
        );
        assert!(result.is_ok());
    }
}
