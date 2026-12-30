# smithplates-capn-proto-rust

Generate a Rust library that encodes and decodes one Smithy structure as a
Cap'n Proto message. A prebuilt provider reads a Smithy 2.0 JSON AST on stdin
and writes six files. Generation works with an empty environment.

## Select the provider

Import `smithplates.capnp.smithy` from
[`smithplates-capn-proto-core`](https://github.com/Smithplates/smithplates-capn-proto-core).
Use the core version pinned by the provider. For version `0.1.0`, the exact
model prerequisite is `Smithplates/smithplates-capn-proto-core:v0.1.0`.
Declare both packages explicitly in the host.

In the `smithplates` plugin settings:

```json
{
  "providers": {
    "smithplates-capn-proto-rust": {
      "output": "wire",
      "settings": { "root": "demo#Record" }
    }
  }
}
```

`output` selects the subdirectory. Only `settings` goes to this provider.
`root` must be an absolute Smithy structure ID.

## Run the example

The [example projection](examples/record.json) comes from the core package's
`examples/record.smithy`. To build the provider from source, use Rust
1.101.0. Cargo fetches the pinned schema planner on the first build:

```sh
cargo build --locked
env -i target/debug/smithplates-capn-proto-rust \
  --settings examples/settings.json --output build/wire < examples/record.json
```

Use an absent or empty directory for each run. The provider validates the
model and settings before writing. The input limits are 64 MiB for the
projection and 64 KiB for settings. Failures go to stderr with a nonzero
exit status.

The generated `smithplates-wire` crate contains:

| Path | Purpose |
| --- | --- |
| `wire.capnp` | Complete schema for independent readers |
| `Cargo.toml`, `Cargo.lock` | Standalone crate with pinned `capnp` and `capnpc` |
| `build.rs` | Compile the schema into Rust bindings in Cargo's `OUT_DIR` |
| `src/lib.rs` | Framing, limits and public `wire_capnp` bindings |
| `src/model.rs` | Owned structure and typed `encode` and `decode` functions |

Building the **generated crate** requires Rust 1.101.0 and the Cap'n Proto
compiler `capnp` on `PATH` (tested with 1.5.0). Cargo fetches the locked
dependencies on first use. Once cached, use `--frozen` for offline builds.
The compiled application uses the Rust runtime directly.

```sh
mkdir -p build/wire/examples
cp examples/roundtrip.rs.in build/wire/examples/roundtrip.rs
cargo run --locked --manifest-path build/wire/Cargo.toml --example roundtrip
```

To use the library in another crate, add `smithplates-wire = { path = "wire" }`
under `[dependencies]` and adjust the relative path. For the example model:

```rust
use smithplates_wire::{Record, decode, encode};

let record = Record {
    title: "sample".into(),
    count: 7,
    is_active: Some(false),
    payload: None,
};
let frame = encode(&record)?;
assert_eq!(decode(&frame)?, record);
```

## Data and limits

The core maps a flat structure of 1–256 fields. Boolean, signed integers
and floats retain their widths. String becomes `String`, Blob becomes
`Vec<u8>`. The Rust type keeps the root name. Each interior capital in a
field starts a new word (`isActive` → `is_active`, `rowID` → `row_i_d`).
Reserved Rust names and conflicting type names are rejected.

Generation rejects `@sensitive` on the selected structure, its members or
their primitive targets, including named aliases. The derived `Debug`
implementation and public `wire_capnp` bindings can reveal field values.

Required and defaulted fields have plain Rust types. Optional fields use
`Option<T>`; `Some(false)`, `Some(0)` and empty values survive a round trip.
Required or optional scalars use a struct pointer on the wire. Defaulted
scalars use native fields. For example:

```sh
echo '(title = "sample", isActive = (value = false))' |
  capnp encode build/wire/wire.capnp Record |
  capnp decode build/wire/wire.capnp Record
```

The absent `count` decodes to `7`. Keep the schema ID, field ordinals,
types, presence and defaults stable. Append optional or defaulted fields
at the next ordinal. Review each field's presence comment in `wire.capnp`.
Tightening presence is incompatible: making an optional field required
rejects older messages that omit it, even when the wire layout is unchanged.
See the core package for the full mapping and exclusions.
Application-level Smithy constraints belong to the caller.

`encode(&Record) -> capnp::Result<Vec<u8>>` and
`decode(&[u8]) -> capnp::Result<Record>` use one **unpacked, stream-framed**
message with its segment table. The frame has no schema identifier.
Select the agreed schema out of band.

- Maximum frame: 8 MiB, including the table. Encoding checks aggregate
  text and blob lengths before copying.
- Maximum traversal: 2,097,152 words across pointer validation and decoding.
  Nesting limit: 16. Unknown pointers are traversed under the same limits.
- Decoding rejects trailing bytes, truncation, invalid pointers, capabilities,
  null roots, absent required fields and invalid UTF-8 in known text fields.
  Re-encoding the owned type drops unknown fields.

## Tests

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --include-ignored --test-threads=1
```

The last command needs `capnp` and the consumer dependencies. It builds
fresh base, extended and required-field crates in temporary directories,
exchanges messages with the independent CLI in both directions and tests
the frame limits. The provider runs with its environment cleared throughout.

## Registry release

On PRs and manual runs, [Release](.github/workflows/release.yml) checks
`rusty-smithy.json` against the Cargo version, exact prerequisite and SHA-256
of the locked `x86_64-unknown-linux-gnu` build. The staged executable generates
`wire.capnp` and Rust code from the example in an empty directory outside the checkout.
Before tagging the provider, confirm the [model tag](#select-the-provider)
is selectable (`active` or `deprecated`) on the registry's `main` branch.

1. Keep `SMITHPLATES_RELEASES_ENABLED` unset until registry activation,
   immutable releases and protected `v*` tags are in place. Restrict both
   environments to those tags and require independent approval. Store
   `REGISTRY_ISSUE_TOKEN` only in `registry-request`, scoped to Issues write
   access on the registry alone.
2. With rollout approval, set the repository variable to `true`. Before tagging,
   verify the reviewed commit is in the first-parent history of `main`
   (`git fetch origin main` then `git log --first-parent FETCH_HEAD`).
   Create a protected `vX.Y.Z` tag matching `Cargo.toml` at that commit. Approve
   `plugin-release`, then `registry-request` to submit for catalog review.
   Only the first attempt can publish or submit.
3. On failure, inspect the release and uploads. Search open and closed requests.
   [Submit manually](https://github.com/Smithplates/rusty-smithy-plugin-registry/blob/main/docs/publisher.md)
   only for a verified release with no request. Never move tags or replace
   assets. Use a new version for changed bytes.
