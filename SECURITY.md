# Security policy

## Supported versions

Filewarden has no releases yet. Security fixes go to `main`; there is no older
release to support.

| Version | Supported |
|---|---|
| `main` | Yes |
| Anything older | No: use the current `main` |

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue:

- **GitHub:** [Report a vulnerability](https://github.com/daMustermann/filewarden/security/advisories/new)
  (the repository's private security advisories). This is the preferred way.

Tell us what an attacker can do, on which version, and how to reproduce it (a proof
of concept helps). A file manager touches many things that come from elsewhere:
archives, folders from other users or the network, Git repositories, settings
imports, other apps' Open / Save dialogs, Ferry connections on the local network.
Reports about any of them are welcome.

## What happens next

- We confirm the report as soon as we can.
- We fix it on `main`.
- The advisory is published once the fix is out, crediting you unless you prefer
  otherwise.

This is a small project without a bounty program.

## Scope

In scope: the Filewarden app for Windows, its Open / Save dialog component, the
Dock and desktop, DirectLook, Ferry, the archive and copy engines, the assistant,
content search, the add-on and theme loaders, and the update check.

Out of scope: problems that need an attacker who already runs code as your user or
as an administrator, and bugs in Windows or macOS themselves (report those to
Microsoft or Apple).
