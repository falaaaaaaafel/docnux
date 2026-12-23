# Contributing

Bug reports and pull requests are welcome. For a larger change, open an issue first.

**Before you push**, run `cargo test --workspace` and `python3 crates/app/tests/contrast.py`.

**Cleanup rules** live in `crates/core/src/catalog.rs`. A new rule needs a root folder, a risk estimate and a guard mode. Never bypass `guard`, and never add a rule for data that cannot be recreated without marking it as sensitive.

**The helper** runs as root. It accepts only folders and commands from fixed lists. Do not add anything that takes free-form input.

**Interface**

- Colours, sizes and durations come from `crates/app/ui/theme.slint`. Do not write them in a page.
- Give layouts inside a page an explicit position and size. Deriving them from the content causes binding loops.
- Wrap text in `@tr(...)`, with a plural form where a count is shown, then run `python3 gen_pot.py` in `crates/app`.

**Try it on fake data.** Point `HOME` and `XDG_CONFIG_HOME` at a scratch folder. `DOCNUX_PAGE=<n>` opens a page directly and `DOCNUX_AUTOSCAN=1` starts a scan.
