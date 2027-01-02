# Building and releasing

## Building

```powershell
cargo build --release
```

Set `LIBRETRV_SERVER` first to build one that opens with your server. Pushing a tag named after the version in `src/main.rs` builds and publishes a release with the repository variable of the same name.

`LIBRETRV_UPDATE_KEY` is the public key of its updates, a raw Ed25519 key as hex. Without it the launcher does not update itself. The `signature` in `builds/launcher.json` is the hex of the signature over this line, without a line end:

```
LibreTRV-Launcher <version> <size> <SHA-256>
```

The one for Linux is in `builds/launcher-linux.json`, and its line begins with `LibreTRV-Launcher-Linux`.

## Languages

`src/texts` has one file for each language, `key = text` under the `[part]` of the window that shows it. Forms for one and for many are parted by `|`, and `^` in Thai is where a line may break. `cargo test` fails when a language lacks a text, has one too many, or fills in something else than the English one.

`cargo test` with a folder in `TRV_PICTURES` draws the window there in every language.
