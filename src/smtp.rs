use super::*;
fn path<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if !s.get(..prefix.len())?.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let (v, rest) = s[prefix.len()..]
        .trim_start()
        .strip_prefix('<')?
        .split_once('>')?;
    if !rest.is_empty() && !rest.starts_with(' ') {
        return None;
    }
    Some(v)
}
fn plain_fields(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut fields = data.split(|b| *b == 0);
    let (identity, user, password) = (fields.next()?, fields.next()?, fields.next()?);
    if fields.next().is_some()
        || user.is_empty()
        || password.is_empty()
        || (!identity.is_empty() && !identity.eq_ignore_ascii_case(user))
    {
        return None;
    }
    Some((user, password))
}
#[test]
fn plain_requires_matching_identity() {
    assert!(plain_fields(b"\0a\0pass").is_some());
    assert!(plain_fields(b"A\0a\0pass").is_some());
    for invalid in [
        b"b\0a\0pass".as_slice(),
        b"a\0pass",
        b"\0a\0pass\0",
        b"\0a\0",
    ] {
        assert!(plain_fields(invalid).is_none())
    }
}

fn address(s: &str) -> Option<lettre::Address> {
    if s.len() > 254
        || !s
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'<' | b'>'))
    {
        return None;
    }
    s.parse().ok()
}

fn trace(
    peer: std::net::IpAddr,
    hello: &str,
    host: &str,
    protocol: &str,
    from: &str,
    to: &str,
    local: bool,
) -> String {
    let literal = match peer {
        std::net::IpAddr::V4(ip) => format!("[{ip}]"),
        std::net::IpAddr::V6(ip) => format!("[IPv6:{ip}]"),
    };
    let client = if !hello.is_empty()
        && hello.len() <= 253
        && hello
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        format!("{hello} ({literal})")
    } else {
        literal
    };
    let date = mail_parser::DateTime::from_timestamp(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
    )
    .to_rfc822();
    let received = format!(
        "Received: from {client}\r\n\tby {host} with {protocol}\r\n\tfor <{to}>; {date}\r\n"
    );
    if local {
        format!("Return-Path: <{from}>\r\n{received}Delivered-To: {to}\r\n")
    } else {
        received
    }
}

// Separate SMTP envelope from MIME From and To. Trace data in imported EML is untrusted.
pub(super) fn envelope(bytes: &[u8]) -> Option<(&str, &str)> {
    let mut lines = bytes.split(|b| *b == b'\n').take(5);
    let sender = std::str::from_utf8(lines.next()?)
        .ok()?
        .strip_prefix("Return-Path: <")?
        .strip_suffix(">\r")?;
    if !lines.next()?.starts_with(b"Received: from ")
        || !lines.next()?.starts_with(b"\tby ")
        || !lines.next()?.starts_with(b"\tfor <")
    {
        return None;
    }
    let to = std::str::from_utf8(lines.next()?)
        .ok()?
        .strip_prefix("Delivered-To: ")?
        .strip_suffix('\r')?;
    Some((sender, to))
}

#[test]
fn local_trace_round_trips_and_relay_only_adds_received() {
    let peer = "::1".parse().unwrap();
    let local = trace(
        peer,
        "[::1]",
        "site.test",
        "ESMTPS",
        "",
        "me+foo@site.test",
        true,
    );
    assert!(local.contains("from [IPv6:::1]"));
    assert_eq!(envelope(local.as_bytes()), Some(("", "me+foo@site.test")));
    let relay = trace(
        peer,
        "test.local",
        "site.test",
        "ESMTPSA",
        "me@site.test",
        "other@else.test",
        false,
    );
    assert!(relay.starts_with("Received: from test.local"));
    assert_eq!(envelope(relay.as_bytes()), None);
    assert!(!relay.contains("Return-Path"));
}
pub(super) fn smtp(
    a: &App,
    mut c: Channel,
    mut raw: Option<Timed>,
    peer: std::net::IpAddr,
) -> Result {
    let max = a.limits.message_bytes;
    let submission = raw.is_none();
    let mut auth = !submission;
    let mut hello = false;
    let host = a.addr.rsplit_once('@').unwrap().1;
    let mut client = String::new();
    let mut sender = None;
    let mut recipient = None;
    let start = Instant::now();
    say(&mut c, "220 FlyMail ESMTP")?;
    for _ in 0..200 {
        if start.elapsed().as_secs() > 600 {
            break;
        }
        let (op, arg) = command(&mut c)?;
        let response = match op.as_str() {
            "EHLO" | "HELO" => {
                hello = true;
                client = arg;
                sender = None;
                recipient = None;
                let extra = if submission {
                    "250-AUTH PLAIN\r\n"
                } else if raw.is_some() {
                    "250-STARTTLS\r\n"
                } else {
                    ""
                };
                if op == "HELO" {
                    "250 FlyMail"
                } else {
                    say(
                        &mut c,
                        &format!("250-FlyMail\r\n{extra}250-8BITMIME\r\n250 SIZE {max}"),
                    )?;
                    continue;
                }
            }
            "STARTTLS" if raw.is_some() && hello && sender.is_none() => {
                if !c.buffer().is_empty() {
                    return Ok(());
                }
                say(&mut c, "220 Begin TLS")?;
                c = a.secure(raw.take().unwrap())?;
                hello = false;
                continue;
            }
            "AUTH" if hello && !auth => {
                let mut parts = arg.split_whitespace();
                if !parts.next().unwrap_or("").eq_ignore_ascii_case("PLAIN") {
                    say(&mut c, "504 Use PLAIN")?;
                    continue;
                }
                let token = if let Some(v) = parts.next() {
                    v.to_string()
                } else {
                    say(&mut c, "334 ")?;
                    String::from_utf8(line(&mut c)?)?
                };
                let data = STANDARD.decode(token.trim()).unwrap_or_default();
                if parts.next().is_some()
                    || !plain_fields(&data).is_some_and(|(user, pass)| a.auth(user, pass))
                {
                    say(&mut c, "535 Authentication failed")?;
                    return Ok(());
                }
                auth = true;
                "235 Authenticated"
            }
            "MAIL" if !auth => "530 Authentication required",
            "MAIL" if hello && sender.is_none() => {
                let Some(from) = path(&arg, "FROM:") else {
                    say(&mut c, "501 Bad sender")?;
                    continue;
                };
                if !from.is_empty() && address(from).is_none() {
                    "501 Bad sender"
                } else if submission && !from.eq_ignore_ascii_case(&a.addr) {
                    "553 Sender denied"
                } else if arg.split_whitespace().any(|v| {
                    v.to_ascii_uppercase()
                        .strip_prefix("SIZE=")
                        .and_then(|n| n.parse::<usize>().ok())
                        .is_some_and(|n| n > max)
                }) {
                    "552 Too large"
                } else {
                    sender = Some(from.to_owned());
                    "250 OK"
                }
            }
            "RCPT" if sender.is_some() => {
                let Some(to) = path(&arg, "TO:") else {
                    say(&mut c, "501 Bad recipient")?;
                    continue;
                };
                let postmaster;
                let to = if to.eq_ignore_ascii_case("postmaster") {
                    postmaster = format!("postmaster@{host}");
                    &postmaster
                } else {
                    to
                };
                if recipient.is_some() {
                    "452 One recipient per transaction"
                } else if !is_local(&a.addr, to) && (!submission || a.relay.is_none()) {
                    "550 Relay denied"
                } else if let Some(addr) = address(to) {
                    recipient = Some(addr);
                    "250 OK"
                } else {
                    "550 Invalid recipient"
                }
            }
            "DATA" if recipient.is_some() && arg.is_empty() => {
                let to = recipient.take().unwrap();
                let from = sender.take().unwrap();
                let local = is_local(&a.addr, to.as_ref());
                let protocol = if submission {
                    "ESMTPSA"
                } else if raw.is_none() {
                    "ESMTPS"
                } else {
                    "ESMTP"
                };
                let prefix = trace(peer, &client, host, protocol, &from, to.as_ref(), local);
                let mut pending = if local {
                    match inbox::Pending::new() {
                        Ok(f) => Some(f),
                        Err(_) => {
                            say(&mut c, "452 Storage unavailable")?;
                            continue;
                        }
                    }
                } else {
                    None
                };
                if let Some(file) = pending.as_mut()
                    && file.append(prefix.as_bytes()).is_err()
                {
                    say(&mut c, "452 Storage unavailable")?;
                    continue;
                }
                let mut size = 0;
                let mut in_headers = true;
                let mut skip_return_path = false;
                say(&mut c, "354 End with CRLF dot CRLF")?;
                let mut body = if local {
                    Vec::new()
                } else {
                    prefix.as_bytes().to_vec()
                };
                let mut v = Vec::with_capacity(2049);
                loop {
                    read_line_into(&mut c, &mut v)?;
                    if v == b".\r\n" {
                        break;
                    }
                    let chunk = v.strip_prefix(b".").unwrap_or(&v);
                    if size + chunk.len() > max || start.elapsed().as_secs() > 600 {
                        say(&mut c, "552 Size or time limit")?;
                        return Ok(());
                    }
                    size += chunk.len();
                    if let Some(f) = pending.as_mut() {
                        // Replace only the old transport Return-Path, including continuations.
                        if in_headers && !chunk.starts_with(b" ") && !chunk.starts_with(b"\t") {
                            in_headers = chunk != b"\r\n";
                            skip_return_path = chunk
                                .get(..12)
                                .is_some_and(|s| s.eq_ignore_ascii_case(b"Return-Path:"));
                        }
                        if skip_return_path {
                            continue;
                        }
                        if f.append(chunk).is_err() {
                            say(&mut c, "452 Storage unavailable")?;
                            return Ok(());
                        }
                    } else {
                        body.extend_from_slice(chunk)
                    }
                }
                if size == 0 {
                    "554 Empty message"
                } else if let Some(f) = pending {
                    match f.commit(a, prefix.len() as u64) {
                        Ok(()) => "250 Stored",
                        Err(_) => "452 Storage unavailable",
                    }
                } else {
                    let env = Envelope::new(Some(a.addr.parse()?), vec![to])?;
                    match a.relay.as_ref().unwrap().send_raw(&env, &body) {
                        Ok(_) => "250 Relayed",
                        Err(e) if e.is_permanent() => "554 Relay rejected message",
                        Err(_) => "451 Relay unavailable",
                    }
                }
            }
            "NOOP" => "250 OK",
            "RSET" => {
                sender = None;
                recipient = None;
                "250 Reset"
            }
            "QUIT" => {
                say(&mut c, "221 Bye")?;
                return Ok(());
            }
            _ => "503 Invalid command or sequence",
        };
        say(&mut c, response)?
    }
    say(&mut c, "421 Session limit")?;
    Ok(())
}
