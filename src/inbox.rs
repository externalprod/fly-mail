use super::*;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub(super) enum StoreError {
    Full,
    Missing,
    InvalidId,
    Unconfirmed,
}
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for StoreError {}

// Only server-generated names can be turned directly into filesystem paths.
fn native_time(id: &str) -> Option<u64> {
    let (time, nonce) = id.split_once('-')?;
    if time.len() != 20
        || !time.bytes().all(|c| c.is_ascii_digit())
        || nonce.len() != 32
        || !nonce.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    time.parse().ok()
}
pub(super) fn valid_id(id: &str) -> bool {
    native_time(id).is_some()
        || id
            .strip_prefix("i-")
            .is_some_and(|h| h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()))
}
pub(super) fn resolve(a: &App, id: &str) -> Result<PathBuf> {
    let path = if native_time(id).is_some() {
        Path::new("mail").join(format!("{id}.eml"))
    } else if valid_id(id) {
        a.imports.get(id).ok_or(StoreError::Missing)?.path.clone()
    } else {
        return Err(StoreError::InvalidId.into());
    };
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(path),
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Err(StoreError::Missing.into()),
    }
}

fn import_id(stem: &std::ffi::OsStr) -> String {
    // Opaque, stable across restarts, independent of file contents and mtime.
    use ring::digest::{SHA256, digest};
    use std::fmt::Write;
    let mut id = String::from("i-");
    for byte in digest(&SHA256, stem.as_encoded_bytes()).as_ref() {
        write!(id, "{byte:02x}").unwrap();
    }
    id
}

pub(super) struct Imported {
    path: PathBuf,
    pop_size: u64,
}
pub(super) type Imports = std::collections::HashMap<String, Imported>;

// Keep disk bytes intact. Only the POP wire representation normalizes LF to CRLF.
fn pop_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<()> {
    line.clear();
    input.take(2049).read_until(b'\n', line)?;
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    if line.len() > 2046 || line.contains(&b'\r') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    line.extend_from_slice(b"\r\n");
    Ok(())
}
pub(super) fn imports(files: &[Msg]) -> Result<Imports> {
    let mut index = Imports::new();
    for m in files.iter().filter(|m| m.imported()) {
        let mut f = BufReader::new(File::open(&m.path)?);
        let mut line = Vec::with_capacity(2049);
        let mut pop_size = 0;
        while !f.fill_buf()?.is_empty() {
            pop_line(&mut f, &mut line).map_err(|_| {
                format!(
                    "Invalid line endings or oversized line in imported EML {}",
                    m.id
                )
            })?;
            pop_size += line.len() as u64;
        }
        index.insert(
            m.id.clone(),
            Imported {
                path: m.path.clone(),
                pop_size,
            },
        );
    }
    Ok(index)
}

pub(super) struct Msg {
    pub(super) path: PathBuf,
    pub(super) size: u64,
    pub(super) id: String,
    pub(super) received_us: u64,
    deleted: bool,
}
impl Msg {
    fn pop_size(&self, a: &App) -> u64 {
        a.imports.get(&self.id).map_or(self.size, |m| m.pop_size)
    }
    fn imported(&self) -> bool {
        self.id.starts_with("i-")
    }
    fn uidl(&self) -> &str {
        self.path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && s.len() <= 70 && s.bytes().all(|b| b.is_ascii_graphic()))
            .unwrap_or(&self.id)
    }
}
pub(super) fn list() -> io::Result<Vec<Msg>> {
    let mut files = vec![];
    for e in fs::read_dir("mail")? {
        let e = e?;
        if e.path().extension().is_some_and(|x| x == "eml") && e.file_type()?.is_file() {
            if files.len() >= limits::MAX_FILES {
                return Err(io::Error::other("Mailbox over limit"));
            }
            let path = e.path();
            let stem = path.file_stem().unwrap();
            let meta = e.metadata()?;
            let (id, received_us) = if let Some((name, time)) =
                stem.to_str().and_then(|n| native_time(n).map(|t| (n, t)))
            {
                (name.to_owned(), time)
            } else {
                let time = meta
                    .modified()?
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                (import_id(stem), time.as_micros() as u64)
            };
            files.push(Msg {
                id,
                received_us,
                path,
                size: meta.len(),
                deleted: false,
            })
        }
    }
    files.sort_unstable_by(|a, b| {
        a.received_us
            .cmp(&b.received_us)
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok(files)
}
// A partial message is never visible to POP. Only one server owns the directory.
pub(super) fn cleanup() -> Result {
    for entry in fs::read_dir("mail")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type()?.is_file() && name.starts_with(".postbox-") && name.ends_with(".part")
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
pub(super) struct Pending {
    path: PathBuf,
    writer: Option<BufWriter<File>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        drop(self.writer.take());
        let _ = fs::remove_file(&self.path);
    }
}
impl Pending {
    pub(super) fn new() -> io::Result<Self> {
        let path = PathBuf::from(format!(
            "mail/.postbox-{:032x}.part",
            rand::random::<u128>()
        ));
        let f = File::create_new(&path)?;
        Ok(Self {
            path,
            writer: Some(BufWriter::with_capacity(32768, f)),
        })
    }
    pub(super) fn append(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.writer.as_mut().unwrap().write_all(chunk)
    }
    fn finish(&mut self) -> io::Result<u64> {
        let mut f = self.writer.take().unwrap();
        f.flush()?;
        f.get_ref().sync_all()?;
        Ok(f.get_ref().metadata()?.len())
    }
    // The SMTP SIZE limit applies to client data. The disk quota includes trace headers.
    pub(super) fn commit(mut self, a: &App, trace_bytes: u64) -> Result {
        let size = self.finish()?;
        let payload = size
            .checked_sub(trace_bytes)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
        let mut usage = a.delivery.lock().unwrap();
        if !a.limits.accepts(usage.0, usage.1, payload, trace_bytes) {
            return Err(StoreError::Full.into());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros();
        let id = format!("{now:020}-{:032x}", rand::random::<u128>());
        fs::rename(&self.path, format!("mail/{id}.eml"))?;
        usage.0 += 1;
        usage.1 += size;
        if let Err(e) = sync_directory() {
            eprintln!(
                "Mailbox directory sync failed after delivery {id}: {}",
                e.kind()
            );
            return Err(StoreError::Unconfirmed.into());
        }
        Ok(())
    }
}

pub(super) fn sync_directory() -> io::Result<()> {
    #[cfg(unix)]
    File::open("mail")?.sync_all()?;
    Ok(())
}

pub(super) fn flags(path: &Path) -> io::Result<u8> {
    match File::open(path.with_extension("flags")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Ok(mut f) => {
            let mut buf = [0; 1];
            if f.metadata()?.len() != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            f.read_exact(&mut buf)?;
            Ok(buf[0])
        }
        Err(e) => Err(e),
    }
}
pub(super) fn set_flags(path: &Path, value: u8) -> io::Result<()> {
    let mut pending = Pending::new()?;
    pending.append(&[value])?;
    pending.finish()?;
    fs::rename(&pending.path, path.with_extension("flags"))?;
    sync_directory()
}

// Caller owns both the POP session lock and delivery counters.
pub(super) fn remove(path: &Path, size: u64, usage: &mut (usize, u64)) -> io::Result<()> {
    fs::remove_file(path)?;
    usage.0 -= 1;
    usage.1 -= size;
    if let Err(e) = fs::remove_file(path.with_extension("flags"))
        && e.kind() != io::ErrorKind::NotFound
    {
        eprintln!("Could not remove obsolete flags: {}", e.kind());
    }
    Ok(())
}

pub(super) fn pop(a: &App, c: &mut Channel) -> Result {
    say(c, "+OK FlyMail")?;
    let mut user = String::new();
    let mut files = vec![];
    let mut guard = None;
    let start = Instant::now();
    while start.elapsed().as_secs() < 900 {
        let (op, arg) = command(c)?;
        let (number, body_lines) = if op == "TOP" {
            let Some((number, count)) = arg.split_once(' ') else {
                say(c, "-ERR Expected message number and line count")?;
                continue;
            };
            let Ok(count) = count.parse::<usize>() else {
                say(c, "-ERR Invalid line count")?;
                continue;
            };
            (number, Some(count))
        } else {
            (arg.as_str(), None)
        };
        let index = number
            .parse::<usize>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .filter(|&i| files.get(i).is_some_and(|m: &Msg| !m.deleted));
        match op.as_str() {
            "CAPA" => say(c, "+OK\r\nUSER\r\nUIDL\r\nTOP\r\n.")?,
            "QUIT" => {
                let mut usage = a.delivery.lock().unwrap();
                let mut removed = false;
                let deleted = files.iter().filter(|m| m.deleted).try_for_each(|m| {
                    remove(&m.path, m.size, &mut usage)?;
                    removed = true;
                    Ok::<_, io::Error>(())
                });
                let synced = !removed || sync_directory().is_ok();
                drop(usage);
                if deleted.is_err() || !synced {
                    say(c, "-ERR Delete failed, check mailbox")?;
                    return Ok(());
                }
                say(c, "+OK Bye")?;
                return Ok(());
            }
            "USER" if guard.is_none() => {
                user = arg;
                say(c, "+OK")?
            }
            "PASS" if guard.is_none() => {
                if !a.auth(user.as_bytes(), arg.as_bytes()) {
                    say(c, "-ERR Login failed")?;
                    return Ok(());
                }
                let Ok(g) = a.pop.try_lock() else {
                    say(c, "-ERR Mailbox busy")?;
                    return Ok(());
                };
                guard = Some(g);
                let _snapshot = a.delivery.lock().unwrap();
                files = list()?;
                drop(_snapshot);
                say(c, "+OK")?
            }
            _ if guard.is_none() => say(c, "-ERR Login required")?,
            "STAT" => {
                let live = files.iter().filter(|m| !m.deleted);
                say(
                    c,
                    &format!(
                        "+OK {} {}",
                        live.clone().count(),
                        live.map(|m| m.pop_size(a)).sum::<u64>()
                    ),
                )?
            }
            "LIST" | "UIDL" => {
                if !arg.is_empty() && index.is_none() {
                    say(c, "-ERR No message")?;
                    continue;
                }
                let mut out = BufWriter::new(c.get_mut());
                if index.is_none() {
                    write!(out, "+OK\r\n")?
                }
                for (i, m) in files.iter().enumerate() {
                    if m.deleted || index.is_some_and(|j| j != i) {
                        continue;
                    }
                    let val = if op == "LIST" {
                        m.pop_size(a).to_string()
                    } else {
                        m.uidl().to_owned()
                    };
                    write!(
                        out,
                        "{}{} {val}\r\n",
                        if index.is_some() { "+OK " } else { "" },
                        i + 1
                    )?
                }
                if index.is_none() {
                    write!(out, ".\r\n")?
                }
                out.flush()?
            }
            "RETR" | "TOP" if index.is_some() => {
                let mut f = BufReader::new(File::open(&files[index.unwrap()].path)?);
                say(c, "+OK")?;
                stream_message(&mut f, &mut BufWriter::new(c.get_mut()), body_lines)?;
            }
            "DELE" if index.is_some() => {
                files[index.unwrap()].deleted = true;
                say(c, "+OK")?
            }
            "RSET" => {
                for m in &mut files {
                    m.deleted = false
                }
                say(c, "+OK")?
            }
            "NOOP" => say(c, "+OK")?,
            _ => say(c, "-ERR Invalid command or message")?,
        }
    }
    Ok(())
}

// POP3 TOP always includes the header/body separator, even for a zero-line preview.
fn stream_message(
    input: &mut impl BufRead,
    output: &mut impl Write,
    mut remaining: Option<usize>,
) -> io::Result<()> {
    let mut line = Vec::with_capacity(2049);
    let mut headers = true;
    while (headers || remaining != Some(0)) && !input.fill_buf()?.is_empty() {
        pop_line(input, &mut line)?;
        if headers {
            if line == b"\r\n" {
                headers = false
            }
        } else if let Some(count) = &mut remaining {
            *count -= 1
        }
        if line.starts_with(b".") {
            output.write_all(b".")?
        }
        output.write_all(&line)?;
    }
    output.write_all(b".\r\n")?;
    output.flush()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_are_validated_in_one_place() {
        let id = import_id("receipt 1".as_ref());
        assert!(valid_id(&id));
        assert_eq!(id, import_id("receipt 1".as_ref()));
        assert_ne!(id, import_id("receipt 2".as_ref()));
        assert!(valid_id(&format!("{:020}-{:032x}", 42, 3)));
        for invalid in ["receipt", "i-1", "mixed.eml", "../receipt", &"-".repeat(53)] {
            assert!(!valid_id(invalid));
        }
    }

    #[test]
    fn pop_normalizes_imported_lines_without_changing_content() {
        let mut out = vec![];
        stream_message(
            &mut b"Subject: test\n\n.one\ntwo".as_slice(),
            &mut out,
            None,
        )
        .unwrap();
        assert_eq!(out, b"Subject: test\r\n\r\n..one\r\ntwo\r\n.\r\n");
        assert!(pop_line(&mut b"bad\rline\n".as_slice(), &mut vec![]).is_err());
    }

    #[test]
    fn pop_previews_preserve_headers_line_endings_and_dot_stuffing() {
        let original = b"Subject: sample\r\n\tcontinued\r\n\r\n.first\r\nlast\r\n";
        for (count, expected) in [
            (Some(0), ""),
            (Some(1), "..first\r\n"),
            (Some(9), "..first\r\nlast\r\n"),
            (None, "..first\r\nlast\r\n"),
        ] {
            let mut output = vec![];
            stream_message(&mut original.as_slice(), &mut output, count).unwrap();
            assert_eq!(
                output,
                format!("Subject: sample\r\n\tcontinued\r\n\r\n{expected}.\r\n").as_bytes()
            );
        }
    }
}
