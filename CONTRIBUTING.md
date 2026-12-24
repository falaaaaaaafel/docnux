# Contributing

Thank you for helping. Bug reports, ideas, translations and pull requests are all welcome. For a larger change, open an issue first so we can agree on the direction.

## Set up

You need a [Rust toolchain](https://rustup.rs), a C compiler, `pkg-config` and the fontconfig headers (`libfontconfig1-dev`, `fontconfig-devel` or `fontconfig`, depending on your distribution).

```sh
git clone https://github.com/falaaaaaaafel/docnux && cd docnux && cargo run -p docnux
```

## Try it on fake data

Do not test cleaning on your own home folder. Point Docnux at a scratch one:

```sh
mkdir -p /tmp/demo/.cache/thumbnails && head -c 20M /dev/urandom > /tmp/demo/.cache/thumbnails/a.png
HOME=/tmp/demo XDG_CONFIG_HOME=/tmp/demo/.config XDG_CACHE_HOME=/tmp/demo/.cache XDG_DATA_HOME=/tmp/demo/.local/share target/debug/docnux
```

System folders such as `/var/cache` are still the real ones, so leave system categories unselected.

| Variable | Effect |
|---|---|
| `DOCNUX_PAGE=4` | Opens a page directly. The numbers are in `Pg` in `crates/app/ui/state.slint`. |
| `DOCNUX_AUTOSCAN=1` | Starts a scan |
| `LANG=id_ID.UTF-8` | Shows the Indonesian translation |
| `SLINT_BACKEND=winit-software` | Draws without a graphics card |

**On a Mac**, start DocMac with `cargo run -p docmac`. [`packaging/docmac/demo.sh`](packaging/docmac/demo.sh) opens an installed DocMac on made-up files. What only macOS needs is in `crates/core/src/mac` and `crates/app/src/mac.rs`, and its safety tests are in `crates/core/tests/mac_safety.rs`.

## Before you open a pull request

```sh
cargo test --workspace && python3 crates/app/tests/contrast.py
```

## Rules of the code

**Cleanup rules** live in `crates/core/src/catalog.rs`. A new rule needs a root folder, how well the data comes back by itself, how personal it is, and a guard mode. Never bypass `guard`. Mark data that cannot be recreated as sensitive. Add the rule to [docs/what-it-cleans.md](docs/what-it-cleans.md). The rules of DocMac are in `crates/core/src/mac/rules.rs` and [docs/docmac/what-it-cleans.md](docs/docmac/what-it-cleans.md). A rule there goes to Quarantine unless it is marked `.known()`.

**The helper** runs as administrator. It accepts only folders and commands from fixed lists. Do not add anything that takes free-form input. On a Mac, `crates/core/src/mac/admin.rs` has that role. It must check by itself whatever the app asks for, and `mac_admin.rs` tests it with files that try to trick it. That test runs only on GitHub, because it changes `/Applications` and `/Library`.

**Interface**

- Colours, sizes and durations come from `crates/app/ui/theme.slint`. Do not write them in a page.
- Give layouts inside a page an explicit position and size. Deriving them from the content causes binding loops.
- Every animation must stop when **Settings → Animations** is off.

## Translate

1. In `crates/app`, run `python3 gen_pot.py`. It collects all text and lists what a translation is missing.
2. Copy `lang/id/LC_MESSAGES/docnux.po` to `lang/<language>/LC_MESSAGES/docnux.po` and translate it.
3. Build and start with `LANG=<language>`.

Wrap new text in `@tr(...)`, with a plural form where a count is shown.

## More

[How Docnux works](docs/how-it-works.md) · [Packaging and releases](packaging/README.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md)
