use std::fs;
use std::io::{Seek, Write};
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::tempdir;

const MODEL: &[u8] = include_bytes!("../examples/record.json");
const SETTINGS: &[u8] = include_bytes!("../examples/settings.json");
const PROVIDER: &str = env!("CARGO_BIN_EXE_smithplates-capn-proto-rust");
const FILES: [&str; 6] = [
    "Cargo.toml",
    "Cargo.lock",
    "build.rs",
    "wire.capnp",
    "src/lib.rs",
    "src/model.rs",
];

fn run(command: &mut Command, input: &[u8]) -> Output {
    // Invalid settings can make the provider exit before reading stdin.
    let mut stdin = tempfile::tempfile().unwrap();
    stdin.write_all(input).unwrap();
    stdin.rewind().unwrap();
    command.stdin(stdin).output().unwrap()
}

fn success(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn invoke(dir: &Path, model: &[u8], settings: &[u8]) -> Output {
    let settings_file = dir.with_extension("json");
    fs::write(&settings_file, settings).unwrap();
    run(
        Command::new(PROVIDER)
            .env_clear()
            .arg("--settings")
            .arg(settings_file)
            .arg("--output")
            .arg(dir),
        model,
    )
}

fn generate(dir: &Path, model: &[u8]) {
    let output = invoke(dir, model, SETTINGS);
    assert!(success(output).is_empty());
    for file in FILES {
        assert!(dir.join(file).is_file(), "{file}");
    }
}

#[test]
fn environment_free_generation_is_reproducible_after_member_reordering() {
    let tmp = tempdir().unwrap();
    let first = tmp.path().join("first");
    let second = tmp.path().join("second");
    fs::create_dir(&first).unwrap();
    generate(&first, MODEL);
    // The source projection starts with title; serde_json orders object keys lexically.
    let sorted = serde_json::from_slice::<Value>(MODEL).unwrap().to_string();
    assert!(sorted.find("\"count\"") < sorted.find("\"title\""));
    generate(&second, sorted.as_bytes());
    for file in FILES {
        assert_eq!(
            fs::read(first.join(file)).unwrap(),
            fs::read(second.join(file)).unwrap(),
            "{file}"
        );
    }
    let schema = fs::read_to_string(first.join("wire.capnp")).unwrap();
    assert!(schema.contains("title @0 :Text; # required: null is invalid"));
    assert!(schema.contains("count @1 :Int32 = 7; # default: 7"));
    assert!(schema.contains("isActive @2 :BoolValue; # optional: null means absent"));
    assert!(schema.contains("payload @3 :Data; # optional: null means absent"));
}

#[test]
fn presence_comments_distinguish_empty_defaults_without_changing_wire_declarations() {
    let tmp = tempdir().unwrap();
    let original = tmp.path().join("original");
    let defaulted = tmp.path().join("defaulted");
    generate(&original, MODEL);
    let mut model: Value = serde_json::from_slice(MODEL).unwrap();
    let fields = &mut model["shapes"]["demo#Record"]["members"];
    fields["title"]["traits"]
        .as_object_mut()
        .unwrap()
        .remove("smithy.api#required");
    for name in ["title", "payload"] {
        fields[name]["traits"]["smithy.api#default"] = json!("");
    }
    generate(&defaulted, model.to_string().as_bytes());
    let before = fs::read_to_string(original.join("wire.capnp")).unwrap();
    let after = fs::read_to_string(defaulted.join("wire.capnp")).unwrap();
    assert!(after.contains("title @0 :Text; # default: empty string"));
    assert!(after.contains("payload @3 :Data; # default: empty blob"));
    fn declaration(line: &str) -> &str {
        line.split_once(" #").map_or(line, |(field, _)| field)
    }
    assert!(
        before
            .lines()
            .map(declaration)
            .eq(after.lines().map(declaration))
    );
}

#[test]
fn sensitive_models_fail_before_writing() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("wire");
    for (pointer, context) in [
        ("/shapes/demo#Record", "root demo#Record"),
        ("/shapes/demo#Record/members/title", "demo#Record$title"),
        ("/shapes/demo#Count", "target demo#Count"),
    ] {
        let mut model: Value = serde_json::from_slice(MODEL).unwrap();
        model.pointer_mut(pointer).unwrap()["traits"]["smithy.api#sensitive"] = json!({});
        let output = invoke(&dir, model.to_string().as_bytes(), SETTINGS);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && output.stdout.is_empty() && !dir.exists());
        assert!(
            error.contains(context) && error.contains("smithy.api#sensitive"),
            "{error}"
        );
    }
}

#[test]
fn reports_settings_errors_before_reading_large_input() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("wire");
    let out = invoke(&dir, &vec![b' '; 2 * 1024 * 1024], b"{}");
    assert!(!out.status.success() && out.stdout.is_empty() && !dir.exists());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid settings"));
}

#[test]
fn invalid_requests_never_create_output() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("wire");
    for settings in [
        "{}",
        r#"{"root":"Record"}"#,
        r#"{"root":"demo#Other"}"#,
        r#"{"root":"demo#Record","extra":true}"#,
        r#"["demo#Record"]"#,
        r#"{"root":"demo#Record","root":"demo#Record"}"#,
    ] {
        let out = invoke(&dir, MODEL, settings.as_bytes());
        assert!(!out.status.success(), "{settings}");
        assert!(!out.stderr.is_empty() && out.stdout.is_empty() && !dir.exists());
    }
    let original = std::str::from_utf8(MODEL).unwrap();
    for model in [
        "bad json".to_owned(),
        original.replace("\"title\"", "\"gen\""),
        original
            .replace("demo#Count", "missing#Count")
            .replacen("missing#Count", "demo#Count", 1),
        original.replace("smithy.api#Boolean", "smithy.api#Timestamp"),
        original.replace("ordinal\": 0", "ordinal\": 4"),
        original.replace("ordinal\": 2", "ordinal\": 1"),
        original.replace("0xeedc", "0x1edc"),
    ] {
        let out = invoke(&dir, model.as_bytes(), SETTINGS);
        assert!(!out.status.success(), "{model}");
        assert!(!out.stderr.is_empty() && out.stdout.is_empty() && !dir.exists());
    }
    let bad_args = Command::new(PROVIDER)
        .env_clear()
        .args(["--settings", "a", "--settings", "b", "--output"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(!bad_args.status.success() && !dir.exists());
    assert!(String::from_utf8_lossy(&bad_args.stderr).contains("usage:"));
}

#[test]
fn refuses_occupied_destinations_and_links() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("wire");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("Cargo.toml"), "preserve").unwrap();
    assert!(!invoke(&dir, MODEL, SETTINGS).status.success());
    assert_eq!(
        fs::read_to_string(dir.join("Cargo.toml")).unwrap(),
        "preserve"
    );
    assert!(!dir.join("src").exists());
    #[cfg(unix)]
    {
        let target = tmp.path().join("target");
        let link = tmp.path().join("link");
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(!invoke(&link, MODEL, SETTINGS).status.success());
        assert!(fs::read_dir(target).unwrap().next().is_none());
    }
}

fn capnp(dir: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    success(run(
        Command::new("capnp").current_dir(dir).args(args),
        input,
    ))
}

fn cpp_encode(dir: &Path, value: &str) -> Vec<u8> {
    capnp(dir, &["encode", "wire.capnp", "Record"], value.as_bytes())
}

fn cpp_decode(dir: &Path, bytes: &[u8]) -> String {
    let decoded = capnp(dir, &["decode", "--short", "wire.capnp", "Record"], bytes);
    String::from_utf8(decoded).unwrap()
}

fn run_consumer(dir: &Path, test: &str) {
    assert!(!capnp(dir, &["compile", "-o-", "wire.capnp"], b"").is_empty());
    fs::create_dir(dir.join("tests")).unwrap();
    fs::write(dir.join("tests/codec.rs"), test).unwrap();
    let output = Command::new(env!("CARGO"))
        .current_dir(dir)
        .args(["test", "--locked", "--test", "codec"])
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .unwrap();
    print!("{}", String::from_utf8_lossy(&success(output)));
}

fn extended_model() -> Vec<u8> {
    let mut model: Value = serde_json::from_slice(MODEL).unwrap();
    let fields = &mut model["shapes"]["demo#Record"]["members"];
    for (i, (name, target, default)) in [
        ("label", "String", None),
        ("revision", "Long", Some(json!(-9))),
        ("tiny", "Byte", None),
        ("small", "Short", None),
        ("medium", "Integer", None),
        ("score", "Float", None),
        ("weight", "Double", None),
        ("enabled", "Boolean", Some(json!(true))),
        ("note", "String", Some(json!(""))),
        ("mask", "Blob", Some(json!(""))),
    ]
    .into_iter()
    .enumerate()
    {
        fields[name] = json!({
            "target": format!("smithy.api#{target}"),
            "traits": {"smithplates.capnp#ordinal": i + 4}
        });
        if let Some(value) = default {
            fields[name]["traits"]["smithy.api#default"] = value;
        }
    }
    serde_json::to_vec(&model).unwrap()
}

#[test]
#[ignore = "requires capnp on PATH and the locked consumer dependencies"]
fn exchange_with_capnp_and_across_schema_revisions() {
    let tmp = tempdir().unwrap();
    let base = tmp.path().join("base");
    let extended = tmp.path().join("extended");
    generate(&base, MODEL);
    generate(&extended, &extended_model());

    let from_cpp = cpp_encode(
        &base,
        r#"(title = "from C++", count = 42, isActive = (value = false), payload = 0x"00ff42")"#,
    );
    let newer = cpp_encode(
        &extended,
        r#"(title = "newer", label = "extra", revision = 18, tiny = (value = -4))"#,
    );
    fs::write(base.join("cpp.bin"), from_cpp).unwrap();
    fs::write(base.join("newer.bin"), newer).unwrap();
    fs::write(base.join("missing.bin"), cpp_encode(&base, "(count = 8)")).unwrap();
    run_consumer(&base, include_str!("consumer/base.rs"));
    let rust = fs::read(base.join("rust.bin")).unwrap();
    assert_eq!(
        cpp_decode(&base, &rust).trim(),
        r#"(title = "from Rust", count = -13, isActive = (value = true), payload = "bytes")"#
    );
    assert!(cpp_decode(&extended, &rust).contains("revision = -9"));

    fs::write(extended.join("old.bin"), rust).unwrap();
    run_consumer(&extended, include_str!("consumer/extended.rs"));
    let added = fs::read(extended.join("rust.bin")).unwrap();
    let decoded = cpp_decode(&extended, &added);
    assert!(decoded.contains("label = \"added\""), "{decoded}");
    assert!(decoded.contains("tiny = (value = -128)"), "{decoded}");
    assert!(
        decoded.contains("revision = 9223372036854775807"),
        "{decoded}"
    );
    assert_eq!(
        cpp_decode(&base, &added).trim(),
        r#"(title = "from Rust", count = -13, isActive = (value = true), payload = "bytes")"#
    );
}

#[test]
#[ignore = "requires capnp on PATH and the locked consumer dependencies"]
fn required_scalar_presence() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("required");
    let old = tmp.path().join("optional");
    let mut model: Value = serde_json::from_slice(MODEL).unwrap();
    model["shapes"]["demo#Record"]["members"] = json!({
        "rowID": {
            "target": "smithy.api#Long",
            "traits": {"smithplates.capnp#ordinal": 0}
        },
        "delta": {
            "target": "smithy.api#Byte",
            "traits": {"smithplates.capnp#ordinal": 1, "smithy.api#default": -128}
        }
    });
    generate(&old, model.to_string().as_bytes());
    model["shapes"]["demo#Record"]["members"]["rowID"]["traits"]["smithy.api#required"] = json!({});
    generate(&dir, model.to_string().as_bytes());
    for (path, presence) in [(&old, "optional"), (&dir, "required")] {
        let schema = fs::read_to_string(path.join("wire.capnp")).unwrap();
        assert!(schema.contains(&format!("rowID @0 :Int64Value; # {presence}:")));
    }
    // Both schemas encode the same bytes, but the new decoder rejects an omitted rowID.
    for (file, input) in [("missing.bin", "()"), ("zero.bin", "(rowID = (value = 0))")] {
        let bytes = cpp_encode(&old, input);
        assert_eq!(bytes, cpp_encode(&dir, input));
        fs::write(dir.join(file), bytes).unwrap();
    }
    run_consumer(&dir, include_str!("consumer/required.rs"));
}
