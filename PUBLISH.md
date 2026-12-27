# Archived publication instructions for fly-mail 1.1.0

These checksums and the pinned script apply only to 1.1.0. Do not use this script for any other version. For 1.2.1 run the local package check in [TESTS.md](TESTS.md). No registry upload is performed.

This release contains the JavaScript client, CLI, Rust server source, documentation and tests under GPL-2.0-only. Publishing to npm will make the package contents public.

Use the tested archive from commit `da45383155f9256ac92127f90468b70e6e34947a`. The release script is pinned to this exact file. Repacking on a different platform may change line endings and checksums.

| Property | Value |
| --- | --- |
| Package | `fly-mail@1.1.0` |
| Registry | `https://registry.npmjs.org/` |
| Access and tag | Public, latest |
| Files | 33 |
| Size | 58,579 bytes |
| SHA-256 | `f5ab33a45aca4d74c99754113de9c97d8002349265961bc3aefb999b608b3dc6` |

## Check without publishing

Extract the release kit. Open PowerShell in the folder containing the script and the original .tgz file. Use Node.js 20 or newer with npm. The script runs a dry run by default and checks package identity, file count and both digests.

```powershell
.\publish-fly-mail.ps1
```

## Publish once

Complete npm login in the browser. Confirm that the account shown by whoami is the intended public publisher. If the site temporarily restricts access, wait for the restriction to clear or contact npm support. Keep credentials and two-factor codes out of Git and chat.

```powershell
npm login --registry=https://registry.npmjs.org/
npm whoami --registry=https://registry.npmjs.org/
.\publish-fly-mail.ps1 -Publish
```

The script verifies the local file again before publishing and compares the SHA-512 integrity returned by npm. If verification fails after upload, check the exact package version before doing anything else.

```powershell
npm view fly-mail@1.1.0 dist.integrity --prefer-online --registry=https://registry.npmjs.org/
```

Expected integrity is `sha512-PYJBLdWZ4UmZrVajGVcPgFyB9Dmf7YRf/ukieeh7NIzmOc9SoBoG4sRL/X8MS7+tGuxSulXvKTFeaPJ1Ea5g6A==`. Never reuse this script to publish a different build.
