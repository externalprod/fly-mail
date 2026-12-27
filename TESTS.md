**English** · [Русский](TESTS.ru.md)

# Reproduce the FlyMail 1.2.1 checks

From the repository root, use stable Rust with rustfmt and Clippy, a native C toolchain, Node.js 20+ and Python 3.11+. Install Python packages in a virtual environment. Use `python` on Windows.

```sh
python3 -m pip install -r requirements-test.txt
python3 verify.py
```

The runner checks README links, package metadata and formatting, treats Clippy warnings as errors, runs Rust tests, builds the locked release, tests the Node client and runs four integration suites. Allow 65 MiB of temporary space beyond the build. An interrupted MX connection is intentional. The suites generate temporary credentials, certificates, a mock relay and loopback listeners. No external mailbox is required.

## Linux measurement for 1.2.1

Ubuntu 24.04 on WSL 2, x86-64, glibc. Running `ROUNDS=10 python3 test.py ./target/release/postbox` with 12 STARTTLS clients produced 120 matches out of 120. RSS before load was 4.12 MiB and VmHWM peaked at 5.32 MiB. Delivery headers are checked separately from the original payload. Both figures exclude the clients and the VM.

## Extended checks for 1.2.1

The delivery suite covers imported filenames, LF/CRLF and UIDL, restart, flag errors, quota recovery, SMTP trace and postmaster, reply threading, and three relay failure modes. Both MX and POP disconnects are intentional. The full command also requires cargo-audit and Chromium. The package test builds a second release from the local tarball.

```sh
python3 -m playwright install chromium
cargo install cargo-audit --locked
ROUNDS=10 python3 verify.py --browser --package --audit
```

Use FLY_MAIL_CHROMIUM to select a locally installed Chromium executable. The CI workflow runs the release and isolated package tests on Linux and Windows, with Chromium on Linux. The SMTP load test validates each generated trace header, compares the remaining bytes with the original payload and checks POP3 sizes including trace bytes.

## Archived results for 1.2.0 · 2026-12-27

| Release binary | Rounds × clients | Exact matches | Before load | Peak |
| --- | ---: | ---: | ---: | ---: |
| Linux x86-64, Ubuntu 24.04 on WSL 2 | 10 × 12 | 120/120 | 4.01 MiB | 4.91 MiB |
| Windows x64 | 5 × 12 | 60/60 | 9.49 MiB | 11.86 MiB |

Rust 1.100.1 built both binaries on Windows. The Linux binary was cross-compiled with cargo-zigbuild for glibc 2.35. All three integration suites passed on both systems. The Windows run also passed 9 Rust and 2 Node.js tests, formatting and Clippy.

Each client sends 5,242,017 bytes over STARTTLS and waits at a barrier before finishing DATA. The test checks each message ID and every byte on disk, verifies POP3 counts and deletes the batch before repeating. Total payload excludes protocol overhead. The server runs with `MALLOC_ARENA_MAX=2`. Peak means Linux VmHWM or Windows peak working set for the server process. The Python clients, WSL VM and systemd cgroup are outside that measurement. The test fails at 768 MiB. A short run cannot rule out slow leaks or predict capacity under sustained traffic.

## Run individual suites

```sh
cargo build --release --locked
ROUNDS=10 python3 test.py ./target/release/postbox
python3 test_web.py ./target/release/postbox
python3 test_api.py ./target/release/postbox
python3 test_delivery.py ./target/release/postbox
```

- **Mail** covers SMTP routing, authentication, relay restrictions, interrupted writes, persistence, POP3 TOP, UIDL and retrieval. The default is five rounds.
- **Web** covers the configuration check, expired and reused login keys, quota enforcement, trash, restore, deletion and logout.
- **API** covers disabled access, bearer authorization, permission checks, origin rejection, EML download and disabled relay behavior.

## Dependency review

The [audit report](audit.json) found zero matches across 102 locked dependencies using 1,691 advisories at [RustSec revision 3efcfee](https://github.com/RustSec/advisory-db/commit/3efcfee55d810116c8a14adfd04077b56cf006b0). Install cargo-audit and run `python3 verify.py --audit` for a fresh check. See [security scope](SECURITY.md).
