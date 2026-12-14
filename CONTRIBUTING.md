# Contributing to Filewarden

Thanks for wanting to help. Filewarden is a small, independent project. Small,
focused changes are the easiest to review.

## Where to start

- **Bugs and requests:** [open an issue](https://github.com/daMustermann/filewarden/issues).
- **Security problems:** never in public. See [SECURITY.md](SECURITY.md).
- **A bigger change:** say in the issue that you are on it, so two people do not
  build the same thing.

## Building

You need [Rust](https://rustup.rs) (stable) and, on Windows, the Visual Studio
Build Tools with the **Desktop development with C++** workload.

```sh
cargo run --release -p rf-app --bin filewarden -- C:\some\folder
cargo test -p rf-app -p rf-win -p rf-core
cargo test -p rf-ai -p rf-agent
```

Try your change in a copy that does not touch your own settings:

```sh
set FILEWARDEN_CONFIG_DIR=%TEMP%\filewarden-test
set RUSTYFILES_MULTI_INSTANCE=1
cargo run -p rf-app --bin filewarden -- C:\some\folder
```

The macOS app (`macos/`, `crates/rf-mac`) is built on a Mac only; it is not part of
the Windows workspace.

## Pull requests

Working with an AI coding tool? Point it at [AGENTS.md](AGENTS.md) first: the same
rules, written for it.

- **One change per pull request.** No refactoring, renaming or tidying beside it.
- **Say what was wrong and how you tried the fix**, with a picture for anything
  visible.
- **Try it yourself**, as far as you can: run the build, do what the issue
  describes, and show the result. If you could not try it, say so.
- **New settings are off by default** unless the change fixes something, and each
  has its own switch in Settings.
- **Commit titles:** short and plain English, under 72 characters.
- **Code comments** explain *why*, in plain English, the way the code around them
  does. The project does not run `rustfmt` on the whole tree: do not reformat files
  you did not change.
- **Tests:** add one for logic that can break (parsing, sorting, file operations).
  The suites must pass.
- **Do not send this project's changes to the rustyfiles repository.** Filewarden
  is independent.

## Texts in the interface

The source keys are Turkish from the inherited code. New text goes through
`t!("...")`, with its English in `crates/rf-app/src/i18n_en.rs` and its German in
`crates/rf-app/locales/de-DE.json`. Do not edit the other locale files; they are
maintained separately.

## License

Filewarden is MIT licensed. By sending a pull request you agree that your
contribution is released under the same license.
