# D-Bus header extensions in zbus 5.19.0

The base is the crates.io release in `6d2dad8e`. AccessKit's Unix adapter
and AT-SPI require zbus 5. Remove this directory and the workspace patch
when both accept zbus 6.9.0 or later.

This backports the behavior of the [upstream fix](https://github.com/z-galaxy/zbus/pull/2251)
for [RUSTSEC-2026-0724](https://github.com/RustSec/advisory-db/blob/main/crates/zbus/RUSTSEC-2026-0724.md)
to the Serde parser in version 5. Unknown fields and flag bits used to
disconnect the accessibility adapter. The parser now consumes the whole
variant for an unknown field, rejects reserved field code zero and keeps
only the flag bits it understands.

The vendored crate is outside the workspace. Run its message tests without
connecting to a bus with the following command.

```sh
flock /tmp/caskade-heavy.lock cargo test --manifest-path vendor/zbus-5.19.0/Cargo.toml --lib message::
```
