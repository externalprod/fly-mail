use base64::{Engine, engine::general_purpose::STANDARD};
use lettre::{
    SmtpTransport, Transport,
    address::Envelope,
    transport::smtp::{
        authentication::Credentials,
        client::{Certificate, Tls, TlsParameters},
    },
};
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
mod api;
mod config;
mod limits;
use limits::Limits;
#[cfg(windows)]
fn limit(bytes: usize) -> io::Result<()> {
    use windows_sys::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    // Keep this unnamed job handle alive until process exit.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.ProcessMemoryLimit = bytes;
        if job.is_null()
            || SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            ) == 0
            || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
#[cfg(unix)]
fn limit(bytes: usize) -> io::Result<()> {
    let r = libc::rlimit {
        rlim_cur: bytes as _,
        rlim_max: bytes as _,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &r) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
struct Timed(TcpStream, Instant);
impl Timed {
    fn check(&self) -> io::Result<()> {
        if Instant::now() >= self.1 {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(())
        }
    }
}
impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.0.read(buf)
    }
}
impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
struct App {
    api: Option<api::Access>,
    limits: Limits,
    addr: String,
    secret: String,
    tls: Arc<ServerConfig>,
    relay: Option<SmtpTransport>,
    pop: Mutex<()>,
    delivery: Mutex<(usize, u64)>,
    imports: inbox::Imports,
}
fn is_local(addr: &str, to: &str) -> bool {
    if addr.eq_ignore_ascii_case(to) {
        return true;
    }
    let (Some((user, domain)), Some((target, host))) = (addr.rsplit_once('@'), to.rsplit_once('@'))
    else {
        return false;
    };
    if !host.eq_ignore_ascii_case(domain) || target.len() > 64 {
        return false;
    }
    if target.eq_ignore_ascii_case("postmaster") {
        return true;
    }
    let Some((base, tag)) = target.split_once('+') else {
        return false;
    };
    base.eq_ignore_ascii_case(user)
        && !tag.is_empty()
        && tag
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}
#[test]
fn routing() {
    for (dest, expected) in [
        ("A@site.test", true),
        ("a+bank42@site.test", true),
        ("a+@site.test", false),
        ("PoStMaStEr@site.test", true),
        ("postmaster@other.test", false),
        ("a+news@other.test", false),
        ("b@site.test", false),
    ] {
        assert_eq!(is_local("a@site.test", dest), expected);
    }
}
impl App {
    fn auth(&self, user: &[u8], pass: &[u8]) -> bool {
        let ok = self.addr.as_bytes().eq_ignore_ascii_case(user)
            && bool::from(self.secret.as_bytes().ct_eq(pass));
        if !ok {
            std::thread::sleep(Duration::from_millis(350))
        }
        ok
    }
    fn secure(&self, s: Timed) -> Result<Channel> {
        Ok(BufReader::new(Box::new(StreamOwned::new(
            ServerConnection::new(self.tls.clone())?,
            s,
        ))))
    }
}
trait Wire: Read + Write {}
impl<T: Read + Write> Wire for T {}
type Channel = BufReader<Box<dyn Wire>>;
fn say(c: &mut Channel, s: &str) -> io::Result<()> {
    write!(c.get_mut(), "{s}\r\n")?;
    c.get_mut().flush()
}
fn line(c: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    read_line_into(c, &mut v)?;
    Ok(v)
}
fn read_line_into(c: &mut impl BufRead, v: &mut Vec<u8>) -> io::Result<()> {
    v.clear();
    c.take(2049).read_until(b'\n', v)?;
    if v.len() > 2048 || !v.ends_with(b"\r\n") || v[..v.len() - 2].contains(&b'\r') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}
fn command(c: &mut Channel) -> Result<(String, String)> {
    let s = String::from_utf8(line(c)?)?;
    let (op, arg) = s.trim_end().split_once(' ').unwrap_or((s.trim_end(), ""));
    Ok((op.to_ascii_uppercase(), arg.to_string()))
}
fn main() -> Result {
    #[cfg(unix)]
    unsafe {
        libc::umask(0o077);
    }

    let arg = env::args().nth(1);
    let checking = match arg.as_deref() {
        Some("check") => true,
        None | Some("password") => false,
        Some("--version") => {
            println!("FlyMail {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--help") => {
            println!("Usage: postbox [check | password | --version]");
            return Ok(());
        }
        _ => return Err("Unknown command. Use postbox --help".into()),
    };
    if arg.as_deref() == Some("password") {
        println!(
            "{:032x}{:032x}",
            rand::random::<u128>(),
            rand::random::<u128>()
        );
        return Ok(());
    }
    let dir = env::var_os("CREDENTIALS_DIRECTORY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let config = fs::read_to_string(dir.join("postbox.conf"))
        .map_err(|_| "Cannot read postbox.conf. See README.md")?;
    let config = config.trim_start_matches('\u{feff}');
    let settings = config::Config::parse(config)?;
    let limits = Limits::parse(config)?;
    limit(limits.memory_mib * limits::MIB)?;
    let get = |key: &str| settings.get(key);
    let addr = get("ADDRESS").to_ascii_lowercase();
    addr.parse::<lettre::Address>()?;
    let secret = get("PASSWORD").to_owned();
    if secret.len() < 32 || secret.len() > 128 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Use postbox password to generate PASSWORD".into());
    }
    #[allow(deprecated)] // Use the same ring provider as the SMTP client.
    let tls = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(
                CertificateDer::pem_file_iter(dir.join("fullchain.pem"))?
                    .collect::<std::result::Result<Vec<_>, _>>()?,
                PrivateKeyDer::from_pem_file(dir.join("key.pem"))?,
            )?,
    );
    let host = get("RELAY_HOST");
    let relay = if host.is_empty() {
        None
    } else {
        let mut builder = TlsParameters::builder(host.to_string());
        if !get("RELAY_CA").is_empty() {
            builder =
                builder.add_root_certificate(Certificate::from_pem(&fs::read(get("RELAY_CA"))?)?)
        }
        let tls = builder.build()?;
        let port = get("RELAY_PORT").parse()?;
        if get("RELAY_USER").is_empty() || get("RELAY_PASSWORD").is_empty() {
            return Err("Missing relay credentials".into());
        }
        Some(
            SmtpTransport::builder_dangerous(host)
                .port(port)
                .tls(if port == 587 {
                    Tls::Required(tls)
                } else {
                    Tls::Wrapper(tls)
                })
                .timeout(Some(Duration::from_secs(30)))
                .credentials(Credentials::new(
                    get("RELAY_USER").into(),
                    get("RELAY_PASSWORD").into(),
                ))
                .build(),
        )
    };
    let api = api::Access::parse(get("API_TOKEN"), get("API_PERMISSIONS"), &secret)?;
    if checking {
        println!(
            "Configuration and TLS key pair OK. Memory cap {} MiB. API {}.",
            limits.memory_mib,
            if api.is_some() { "enabled" } else { "disabled" }
        );
        return Ok(());
    }
    fs::create_dir_all("mail")?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open("mail/lock")?;
    lock.try_lock()?;
    let files = inbox::list()?;
    let owner = std::path::Path::new("mail/owner");
    let first = !owner.try_exists()?;
    if !first && fs::read_to_string(owner)? != addr {
        return Err("Use a separate mail directory for each ADDRESS".into());
    }
    if first && !files.is_empty() && get("IMPORT_MAIL") != "yes" {
        return Err("Verify existing mailbox before setting IMPORT_MAIL=yes".into());
    }
    let imports = inbox::imports(&files)?;
    if first {
        let mut f = File::create_new(owner)?;
        f.write_all(addr.as_bytes())?;
        f.sync_all()?;
        inbox::sync_directory()?;
    }
    inbox::cleanup()?;
    let usage = (files.len(), files.iter().map(|m| m.size).sum());
    drop(files);
    let app = Arc::new(App {
        imports,
        api,
        limits,
        addr,
        secret,
        tls,
        relay,
        pop: Mutex::new(()),
        delivery: Mutex::new(usage),
    });
    let mut threads = vec![];
    for (key, n) in [
        ("MX", limits.mx_workers),
        ("SUBMIT", limits.submit_workers),
        ("POP", limits.pop_workers),
    ] {
        let listener = Arc::new(TcpListener::bind(get(key))?);
        println!("{key} {}", listener.local_addr()?);
        for _ in 0..n {
            let a = app.clone();
            let l = listener.clone();
            threads.push(
                std::thread::Builder::new()
                    .stack_size(1024 * 1024)
                    .spawn(move || {
                        loop {
                            let Ok((s, _)) = l.accept() else {
                                std::thread::sleep(Duration::from_millis(250));
                                continue;
                            };
                            if serve(&a, s, key).is_err() {
                                eprintln!("{key} connection interrupted")
                            }
                        }
                    })?,
            )
        }
    }
    if !get("WEB_PORT").is_empty() {
        web::start(app.clone(), get("WEB_PORT").parse()?)?;
    }
    println!("Ready. Memory limit {} MiB", limits.memory_mib);
    for t in threads {
        t.join().unwrap()
    }
    Ok(())
}
fn serve(a: &App, s: TcpStream, key: &str) -> Result {
    let timeout = Some(Duration::from_secs(45));
    s.set_read_timeout(timeout)?;
    s.set_write_timeout(timeout)?;
    s.set_nodelay(true)?;
    let peer = s.peer_addr()?.ip();
    let s = Timed(
        s,
        Instant::now() + Duration::from_secs(if key == "POP" { 900 } else { 600 }),
    );
    match key {
        "POP" => pop(a, &mut a.secure(s)?),
        "SUBMIT" => smtp(a, a.secure(s)?, None, peer),
        _ => smtp(
            a,
            BufReader::new(Box::new(Timed(s.0.try_clone()?, s.1))),
            Some(s),
            peer,
        ),
    }
}
mod inbox;
use inbox::pop;
mod smtp;
mod web;
use smtp::smtp;
