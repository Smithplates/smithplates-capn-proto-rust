mod render;

use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use smithplates_capn_proto_core::Plan;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    root: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("smithplates-capn-proto-rust: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let (settings, output) = arguments()?;
    let file = File::open(&settings).with_context(|| format!("opening {}", settings.display()))?;
    let bytes = read(file, 64 * 1024)?;
    ensure!(
        bytes.trim_ascii_start().starts_with(b"{"),
        "expected a settings object"
    );
    let settings: Settings = serde_json::from_slice(&bytes)
        .context("invalid settings (expected {\"root\":\"namespace#Structure\"})")?;
    let ast = read(io::stdin().lock(), 64 * 1024 * 1024).context("reading Smithy model")?;
    let plan = Plan::from_json(&ast, &settings.root)?;
    let schema = plan.schema();
    let model = render::model(&plan)?;
    let files = [
        ("Cargo.toml", include_str!("../templates/Cargo.toml.in")),
        ("Cargo.lock", include_str!("../templates/Cargo.lock")),
        ("build.rs", include_str!("../templates/build.rs")),
        ("wire.capnp", schema.as_str()),
        ("src/lib.rs", include_str!("../templates/src/lib.rs")),
        ("src/model.rs", model.as_str()),
    ];
    publish(&output, files).with_context(|| format!("writing {}", output.display()))
}

fn arguments() -> Result<(PathBuf, PathBuf)> {
    const USAGE: &str = "usage: smithplates-capn-proto-rust --settings FILE --output DIR";
    let mut args = env::args_os().skip(1);
    let (mut settings, mut output) = (None, None);
    while let Some(key) = args.next() {
        let value = args.next().filter(|v| !v.is_empty()).context(USAGE)?;
        match key.to_str() {
            Some("--settings") if settings.is_none() => settings = Some(PathBuf::from(value)),
            Some("--output") if output.is_none() => output = Some(PathBuf::from(value)),
            _ => bail!(USAGE),
        }
    }
    Ok((settings.context(USAGE)?, output.context(USAGE)?))
}

fn read(source: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "input exceeds {limit} bytes");
    Ok(bytes)
}

fn publish<'a>(
    output: &Path,
    files: impl IntoIterator<Item = (&'static str, &'a str)>,
) -> Result<()> {
    for path in output.ancestors() {
        match fs::symlink_metadata(path) {
            Ok(meta) => ensure!(meta.is_dir(), "{} is not a plain directory", path.display()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    fs::create_dir_all(output)?;
    ensure!(
        fs::read_dir(output)?.next().is_none(),
        "expected an empty output directory"
    );
    fs::create_dir(output.join("src"))?;
    for (path, text) in files {
        File::create_new(output.join(path))?.write_all(text.as_bytes())?;
    }
    Ok(())
}
