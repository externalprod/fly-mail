**English** · [Русский](README.ru.md)

# FlyMail

A Rust mail server for one mailbox on your own domain. A single binary receives SMTP, serves POP3 over TLS and runs local webmail. Messages stream to disk as EML files. The server needs neither a database nor Node.js.

[Install](Ubuntu.md) · [Limits](LIMITS.md) · [API](API.md) · [Tests](TESTS.md) · [Security](SECURITY.md)

## Performance at a glance · 1.2.1

| Verified messages | Payload | Parallel clients | Peak RSS |
| ---: | ---: | ---: | ---: |
| **120 / 120** | **599.9 MiB** | **12** | **5.32 MiB** |

Ubuntu 24.04 on WSL 2 · x86-64 · SMTP with STARTTLS · 10 rounds of 12 messages, each 5,242,017 bytes.

![Server RSS in MiB, starting at 4.12 and ending at 4.91 after ten rounds. Peak 5.32.](rss-1.2.1.svg)

**0** marks the baseline. **1–10** show server RSS after each batch was verified and deleted via POP3S. The dashed line marks the peak across the run, including time between samples. [Reproduce the benchmark](TESTS.md).

<details>
<summary>Test coverage and results</summary>

| Check | Result |
| --- | --- |
| Rust / Node.js | 13 / 13 and 2 / 2 passed |
| SMTP delivery | 120 original payloads matched byte for byte after checking delivery headers |
| Mailbox | EML import, flags, restart and POP3 retrieval passed |
| Recovery | Quota, storage and relay failure checks passed |
| Webmail and API | Desktop, mobile and API checks passed |

[Verified CI run](https://github.com/externalprod/fly-mail/actions/runs/52096299875) · [All runs](https://github.com/externalprod/fly-mail/actions/workflows/ci.yml)

</details>

## What you can do

- Receive mail for `me@example.org` and tagged addresses such as `me+shop@example.org` in one inbox.
- Search subjects and senders, star messages, archive them, and restore them from Trash.
- Preview headers with POP3 `TOP`, read text previews, copy detected verification codes, and download original EML files with attachments.
- Deliver mail locally or send through an authenticated SMTP relay over TLS.

## Getting started

The source on `main` is **1.2.1**. See [Releases](https://github.com/externalprod/fly-mail/releases) for published versions. Build with current stable Rust and a native C toolchain.

```sh
git clone https://github.com/externalprod/fly-mail.git
cd fly-mail
cargo build --release --locked
./target/release/postbox --version
```

Follow the [installation guide](Ubuntu.md) to set the address, generate a password and install your TLS certificate and key. Run `postbox check` before starting the service. Then open [local webmail](http://127.0.0.1:8787/).

To try the protocols without a domain or live mailbox, run the [isolated test suite](TESTS.md).

## Connect

The [example configuration](postbox.conf.example) uses these listeners.

| Service | Address | Purpose |
| --- | --- | --- |
| SMTP | 127.0.0.1:2525 | Incoming mail with optional STARTTLS |
| Submission | 127.0.0.1:465 | Authenticated sending over TLS |
| POP3S | 127.0.0.1:995 | Mail client access over TLS |
| Webmail | [127.0.0.1:8787](http://127.0.0.1:8787/) | Local browser access |

The installer keeps SMTP on loopback. Set `MX=0.0.0.0:25` explicitly for public mail. Check the configuration before starting the service. Internet delivery requires a reachable mail host, inbound TCP port 25 and DNS records for the domain.

## Operating limits

Default limits are 768 MiB of process memory, 5 MiB per MIME message, 10,000 messages and 5 GiB of mail storage. FlyMail accepts one recipient per transaction and one authenticated POP3 session at a time. Archive and Trash are webmail labels. POP3 sees those messages until permanent deletion.

Keep webmail on loopback. Messages, credentials and private keys require protected storage. FlyMail has no built-in spam filter, inbound sender verification, IMAP or outbound retry queue. Set up filtering, monitoring and backups before public deployment.

## Changes in 1.2.1

- Local SMTP delivery records Received, Return-Path and Delivered-To. Tagged recipients survive mailing lists and blind copies. Both postmaster and postmaster at the mailbox domain go to this inbox.
- Webmail supports imported EML, shows the delivery address and uses Reply-To for replies. When several reply addresses are supplied, select one and confirm the To field before sending. Replies reference the parent message when available.
- Flag writes use atomic replacement. The API reports quota, storage and delivery failures separately. See [API errors](API.md#errors).
- For an existing installation, stop the service and back up mail and credentials before upgrading. Existing FlyMail IDs and flags are preserved.

### Importing existing mail

Use a stopped server and a private, local mail directory. Copy regular files with the lowercase .eml extension. For an unowned, nonempty directory verify the mailbox, set IMPORT_MAIL=yes for the first successful launch, then remove the setting. Never edit the directory while the server is running. An existing owner must match ADDRESS.

Non-native filenames are indexed at startup. The files keep their names and contents. Use the opaque IDs returned by list. Dates for these imports use file modification time. POP3 normalizes LF and missing final newlines to CRLF. A line may contain up to 2,046 bytes before the newline. Fix longer lines or stray CR in a separate copy before importing. Preserve the original filenames and adjacent .flags files when restoring. Renaming an imported file changes its identity.

## Node.js package

For an unprivileged Linux account, use `npx fly-mail init --unprivileged` instead of `init`. It selects loopback ports 1465 for submission and 1995 for POP3S. Existing configurations are never overwritten.

The `fly-mail` package includes the Rust source, CLI and a zero-dependency JavaScript client for Node.js 20+. Installing it runs no build scripts. Use the local tarball before registry publication.

```sh
npm install ./fly-mail-1.2.1.tgz
npx fly-mail --version
npx fly-mail init
```

From a Git checkout, create the tarball with `npm pack`.

### Run a server

The CLI builds from source with Cargo and a native C toolchain. Run in a private working directory. The init command creates `postbox.conf` with a random password and refuses to overwrite an existing file. Set your address, provide `fullchain.pem` and `key.pem`, then run `npx fly-mail check` followed by `npx fly-mail start`. Build artifacts go in `.fly-mail/target`. The [limits guide](LIMITS.md) lists the available settings.

### Connect to a running server

Only Node.js is required for the client. [Enable the API](API.md) with a dedicated token, which you can generate with `npx fly-mail token`. Set `FLY_MAIL_TOKEN` in your client environment. The optional `FLY_MAIL_PORT` defaults to 8787. Run `npx fly-mail status` or use the ES module.

```js
import { FlyMail } from 'fly-mail';

const mail = new FlyMail();
const { items } = await mail.list({ folder: 'unread' });
for (const message of items) {
  console.log(message.subject);
}
```

The client also provides `status()`, `read(id)`, `download(id)` returning a Buffer, `flag(id, flag, on)` and `send({ to, subject, body })`. It connects only to 127.0.0.1 and refuses redirects. API errors expose their HTTP status on `error.status` and the API fields `error.code` and `error.retryable`.

## License

FlyMail source code is licensed under the [GNU General Public License, version 2 only](LICENSE) (`GPL-2.0-only`). Dependencies retain their own licenses.
