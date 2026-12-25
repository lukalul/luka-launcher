# Code signing policy

The luka launcher's releases are not code-signed yet. This page will name the certificate once there is one.

The Windows program (`luka.exe`) and its installer (`luka-launcher-setup.exe`, Tauri's ordinary NSIS installer) are
built from this repository. Files to be signed are built on GitHub's own machines by
[build.yml](.github/workflows/build.yml), only for a version tag, and an approver confirms each signature by hand. The
installer installs for the current Windows user only and needs no administrator rights.

## Team

| Role | Who |
|---|---|
| Authors and committers | [lukalul/luka-launcher contributors](https://github.com/lukalul/luka-launcher/graphs/contributors) |
| Reviewers | [lukalul](https://github.com/lukalul) |
| Approvers | [lukalul](https://github.com/lukalul) |

Everybody named here has to use two-factor authentication for GitHub once releases are signed.

## Privacy

See [what the launcher connects to](PRIVACY.md). This program does not transfer information to other systems except
as that page describes.

## Removing the launcher

Use **Add or remove programs** in Windows (entry "luka launcher"). Your game files, settings and accounts in
`%LOCALAPPDATA%\Luka\luka` are left alone.
