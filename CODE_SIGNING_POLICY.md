# Code signing policy

The luka launcher's releases are not code-signed yet. This page describes how releases are built and approved, and
will name the certificate once there is one.

The Windows installer (`luka-launcher-setup.exe`) is Tauri's ordinary NSIS installer, built from this repository with
`npm run tauri build` by the maintainer, who approves each release before it is published. It installs for the current
Windows user only and needs no administrator rights.

## Team

| Role | Who |
|---|---|
| Authors and committers | [lukalul/luka-launcher contributors](https://github.com/lukalul/luka-launcher/graphs/contributors) |
| Reviewers | The repository's maintainers |
| Approvers | The repository's maintainers |

## Privacy

See [what the launcher connects to](PRIVACY.md). This program does not transfer information to other systems except
as that page describes.

## Removing the launcher

Use **Add or remove programs** in Windows (entry "luka launcher"). Your game files, settings and accounts in
`%LOCALAPPDATA%\Luka\luka` are left alone.
