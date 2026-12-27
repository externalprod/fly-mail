# Resource limits

Edit `postbox.conf` in the working directory or `/etc/postbox/postbox.conf` for systemd. Add each key once. Missing keys use the defaults below. Empty, duplicate or out-of-range values for these limits prevent startup. Values are decimal integers. One MiB is 1,048,576 bytes.

| Key | Default | Range | Controls |
| --- | ---: | ---: | --- |
| MEMORY_MIB | 768 | 256–900 | Process address space on Linux or committed memory on Windows |
| MESSAGE_MIB | 5 | 1–10 | Full message including MIME encoding |
| MAILBOX_MIB | 5120 | 1–1048576 | Combined stored EML bytes |
| MAX_MESSAGES | 10000 | 1–10000 | Stored messages, including Archive and Trash |
| MX_WORKERS | 12 | 1–24 | Concurrent incoming SMTP sessions |
| SUBMIT_WORKERS | 4 | 1–4 | Concurrent submission sessions |
| POP_WORKERS | 4 | 1–8 | POP3 connections, still one authenticated session |
| WEB_SESSION_HOURS | 8 | 1–24 | Lifetime of a browser session from sign-in |

For a small mailbox, try these settings in place of the corresponding defaults.

```ini
MEMORY_MIB=512
MESSAGE_MIB=2
MAILBOX_MIB=1024
MAX_MESSAGES=2500
MX_WORKERS=6
SUBMIT_WORKERS=2
POP_WORKERS=2
WEB_SESSION_HOURS=2
```

Restart the process after editing. On Ubuntu run `sudo systemctl restart postbox` and check `sudo journalctl -u postbox -n 20`. Restarting invalidates active sessions.

The message limit must fit the mailbox. The SMTP size limit applies to client data. The mailbox quota and POP3 sizes include the stored delivery headers. Allow extra space for these headers. For LF imports POP3 reports the normalized CRLF size while disk usage counts the original bytes. Reducing the quota preserves existing mail. Incoming delivery fails until both the byte and count limits have room. Empty Trash permanently to reclaim space. Allow disk headroom for unfinished deliveries and metadata. The web and API request body limit is separately fixed at 256 KiB.

The supplied service has a separate cgroup ceiling of 768 MiB and a soft threshold of 512 MiB. Raising the process ceiling alone leaves the service ceiling intact. To change the service budget as well, use `sudo systemctl edit postbox`, set the following values to match your needs, then restart. Keep the hard cap under 1 GB.

```ini
[Service]
MemoryHigh=384M
MemoryMax=512M
```

Check the service with `systemctl show postbox -p MemoryCurrent -p MemoryMax -p MemoryHigh`. Low limits combined with many workers can cause allocation failures or service restarts. The process limit does not cover the whole machine.
