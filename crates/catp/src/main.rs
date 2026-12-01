use std::borrow::Cow;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fmt, fs};

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;

struct Root(Vec<u8>);
struct Scripts(Vec<u8>);

impl<'de> Deserialize<'de> for Root {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_map(Self(Vec::new()))
    }
}

impl<'de> Visitor<'de> for Root {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> Result<Self, M::Error> {
        while let Some(k) = map.next_key::<Cow<'de, str>>()? {
            if k == "scripts" {
                self.0 = map
                    .next_value::<Option<Scripts>>()?
                    .map_or_else(Vec::new, |s| s.0);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(self)
    }
}

impl<'de> Deserialize<'de> for Scripts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_map(Self(Vec::new()))
    }
}

impl<'de> Visitor<'de> for Scripts {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object for \"scripts\"")
    }
    fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> Result<Self, M::Error> {
        while let Some((k, raw)) = map.next_entry::<Cow<'de, str>, &'de RawValue>()? {
            let s = raw.get();
            let dec;
            let v = match s.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                Some(t) if !t.contains('\\') => t,
                Some(_) => {
                    dec = serde_json::from_slice::<String>(s.as_bytes())
                        .map_err(serde::de::Error::custom)?;
                    &dec
                }
                None => s,
            };
            let _ = writeln!(
                self.0,
                "\x1b[1;36m{k}\x1b[0m \x1b[2m->\x1b[0m \x1b[32m{v}\x1b[0m"
            );
        }
        Ok(self)
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let path = match (args.next(), args.next()) {
        (None, _) => PathBuf::from("package.json"),
        (Some(p), None) => PathBuf::from(p),
        _ => return Err("usage: catp [path]".into()),
    };
    let bytes = fs::read(&path).map_err(|e| format!("catp: {}: {e}", path.display()))?;
    let Root(out) =
        serde_json::from_slice(&bytes).map_err(|e| format!("catp: {}: {e}", path.display()))?;
    match io::stdout().lock().write_all(&out) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(format!("catp: {e}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "{e}");
            ExitCode::FAILURE
        }
    }
}
