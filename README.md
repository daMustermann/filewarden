<p align="center">
  <b>English</b> ·
  <a href="README.de.md">Deutsch</a>
</p>

# Filewarden

**A file manager for Windows with an AI assistant, fast search and a disk-usage map.**

Filewarden is an independent, MIT-licensed project. It builds on the open-source
rustyfiles code base by Özer Güzel and contributors (see [NOTICE](NOTICE)) and adds
an assistant that can read, search and plan changes in your files.

## Features

### AI assistant

- Works with any OpenAI-compatible endpoint: llama.cpp, Ollama, LM Studio, OpenAI,
  OpenRouter, vLLM.
- Reads text, Office documents (DOCX, XLSX, PPTX, ODF, RTF, HTML) and, when asked,
  text in images with Windows OCR. These readers run on your PC.
- Suggests changes as a **plan**. Nothing runs until you press **Apply**. Moves and
  copies use the app's engine, deletes go to the Recycle Bin, and one click takes a
  whole plan back.
- One chat per folder. Each folder keeps its lines, its plan and its undo button for the session; closing the window clears them.
- Every part is optional: context menu, file tools, documents, OCR, plans, vision,
  remote endpoints and history length have their own switches.
- Setup, privacy and limits: [docs/ai.md](docs/ai.md).

### Search

- **Name search** with an index of file names: results from local drives in
  milliseconds, like Everything. Everything can serve as a fallback when it runs.
- **Content search** with `inhalt:word` (also `content:` and `içerik:`): reads text
  files, Office documents and, when switched on, text in images. PDFs and archives
  are not read.
- **Saved searches** under the search box. One click runs a saved search again.
- Details and limits: [docs/search.md](docs/search.md).

### Disk usage

A TreeSize-like Treemap shows what takes space: the largest folders first, then
files. Details: [docs/disk-usage.md](docs/disk-usage.md).

### File manager

Tabs, dual panes, bookmarks, a folder tree, archives that open like folders, a
preview with <kbd>Space</kbd> (DirectLook), batch rename, tags, undo, network and
FTP/SFTP places, the Recycle Bin, converters for images, audio, video, documents,
tables and archives, and a copy engine that runs off the interface thread.

## Requirements

- Windows 11, x64 or ARM64. Windows 10 is untested.
- [Rust](https://rustup.rs) stable.
- Visual Studio Build Tools with the **Desktop development with C++** workload.
- Optional: a Windows OCR language pack for text in images.

The inherited code base also contains a macOS app. This repository does not test
it; the Windows build is the supported one.

## Build and run

```sh
cargo build --release -p rf-app --bin filewarden
target\release\filewarden.exe
```

For development:

```sh
cargo run -p rf-app --bin filewarden -- C:\some\folder
```

Test a build without touching your own settings:

```sh
set FILEWARDEN_CONFIG_DIR=%TEMP%\filewarden-test
set RUSTYFILES_MULTI_INSTANCE=1
target\release\filewarden.exe
```

(`RUSTYFILES_MULTI_INSTANCE` is a legacy variable name and still works.)

## Tests

```sh
cargo test -p rf-app -p rf-core -p rf-win
cargo test -p rf-ai -p rf-agent
```

## Set up the assistant

1. Start a local OpenAI-compatible server (llama.cpp, Ollama or LM Studio), or use
   a remote service.
2. Open the assistant panel (the **AI** button) and press the gear.
3. Enter the endpoint, load the model list, pick a model and, only if the service
   needs one, an API key.
4. Ask in the panel, or type `?` in the address bar.

Remote endpoints are blocked until you allow them in the options. API keys are
encrypted for your Windows account with DPAPI and stored in `ai_keys.dat`, never in
`settings.toml`. The full guide is [docs/ai.md](docs/ai.md).

## Privacy

- No telemetry, no analytics, no accounts.
- The assistant talks only to the endpoint you configure.
- OCR and document text are read on your PC. Only the excerpt the model receives as
  a tool result leaves the machine, and only after you allow a remote endpoint.
- Automatic updates are switched off in this build.
- The add-on catalogue and themes are read from this repository, not from the
  rustyfiles project.
- The complete list of connections is in [PRIVACY.md](PRIVACY.md).

## Documentation

| Page | Content |
|---|---|
| [docs/ai.md](docs/ai.md) | Assistant: setup, options, plans, undo, privacy, limits |
| [docs/search.md](docs/search.md) | Name index, content search, saved searches |
| [docs/disk-usage.md](docs/disk-usage.md) | Disk-usage Treemap |
| [PRIVACY.md](PRIVACY.md) | Every network connection and how to turn it off |
| [SECURITY.md](SECURITY.md) | How to report a security problem |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Build, tests, pull requests |
| [AGENTS.md](AGENTS.md) | Rules for AI coding tools |
| [NOTICE](NOTICE) | Attribution and license of the base code |

## Status and limits

Filewarden is a young project. The assistant, content search, saved searches and
per-folder chats are new. Expect rough edges.

- No releases yet; automatic updates are off.
- PDF text is not extracted. The preview shows PDF pages as images.
- No semantic search.
- The macOS part is inherited and untested here.
- The project is independent and is not endorsed by the rustyfiles authors.

## Contributing

Issues and pull requests are welcome:
<https://github.com/daMustermann/filewarden/issues>.

Read [CONTRIBUTING.md](CONTRIBUTING.md) first. For AI tools, [AGENTS.md](AGENTS.md)
has the short rules.

## License and credit

Filewarden is released under the MIT license (see [LICENSE](LICENSE)). The base code
is Copyright (c) Özer Güzel and contributors. [NOTICE](NOTICE) lists the origin and
the changes in this project.
