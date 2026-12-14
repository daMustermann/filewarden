# For AI coding agents working on Filewarden

Short rules for a tool that writes code here (and for the person driving it). The
human version is [CONTRIBUTING.md](CONTRIBUTING.md); where the two differ, this
file is the stricter one.

## Before you write anything

1. **Work only in this repository.** Do not fetch, rebase or open pull requests
   against `gelenmedya/rustyfiles`. Filewarden is independent and has no upstream
   remote.
2. **Read the code as it is here.** Do not copy a fix from another project without
   checking that this tree has the same problem.
3. **Find the cause before the fix.** Reproduce the problem, or measure it, and say
   what the cause was. A change that only hides the symptom is not enough.

## What goes into a change

- **One change.** No refactoring, renaming or tidying beside it.
- **Never run `cargo fmt`** and do not reformat lines you did not change.
- **Only the files of the change.** Keep screenshots, plans, notes and logs out of
  the commit.
- **No new dependency** without asking the user first.
- **A new setting is off by default** (unless it fixes something) and has its own
  switch in Settings.
- **Update the docs.** User-visible behavior changes go into `README.md`,
  `README.de.md` and the page under `docs/` that describes it.

## The code

- `crates/rf-app` is the interface (GPUI); `rf-win` talks to Windows; `rf-core`,
  `rf-archive` and `rf-nearby` are shared with the macOS app; `rf-dialog` is the
  Open/Save dialog DLL; `rf-shellguard` watches the Explorer replacement;
  `rf-convert` is the converter core. The macOS app (`macos/`, `crates/rf-mac`) is
  outside the Windows workspace and builds on a Mac only.
- **Nothing waits on the interface thread.** Disk, shell and network calls run on a
  background executor.
- **Comments say why**, in plain English, with the issue number when there is one.
- **Interface texts** are keyed in Turkish from the inherited code. Put new English
  text in `crates/rf-app/src/i18n_en.rs` and new German text in
  `crates/rf-app/locales/de-DE.json`. Do not edit the other locale files.
- **No upstream connections.** Updates are disabled (`UPDATES_ENABLED = false`).
  Add-ons and themes load from this repository; never point them back to
  `gelenmedya/rustyfiles`.

## Building and trying

```sh
cargo test -p rf-app -p rf-win -p rf-core
cargo test -p rf-ai -p rf-agent
cargo run -p rf-app --bin filewarden -- C:\some\folder
```

- **Try it in a copy with its own settings**, never on the user's real ones:
  `FILEWARDEN_CONFIG_DIR=<empty folder>` and `RUSTYFILES_MULTI_INSTANCE=1`.
- Do not end `explorer.exe`, change the shell in the registry, or do anything that
  asks for administrator rights as part of a test.
- Add a test for logic that can break (parsing, sorting, file operations). Tests
  that measure speed depend on the machine: if one fails, run it alone before
  believing it, and never loosen its limit.
- **A test fails?** Run it on a clean checkout first. If it fails there too, it is
  not yours: say so, and do not skip or delete it.

## Commits and the pull request's text

- **Commit titles** are short, plain English, under 72 characters, and say what
  changed for the person using the program: "The tab menu has Open in terminal",
  not "feat: add menu item".
- **Body:** what was wrong and why, what you changed, and how you tried it (Windows
  version, the steps, a picture for anything visible).
- **Try it, and show it.** As far as you can, run the change on a real window and do
  what the issue describes. A change we have seen working is reviewed sooner.
- **Say what you did not try.** "Compiles and the tests pass" is not "works". If
  the change was never run on a real window, write that.
