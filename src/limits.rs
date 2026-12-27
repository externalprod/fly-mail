use super::Result;

pub const MIB: usize = 1024 * 1024;
pub const MAX_FILES: usize = 10_000;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory_mib: usize,
    pub message_bytes: usize,
    pub mailbox_bytes: u64,
    pub messages: usize,
    pub mx_workers: usize,
    pub submit_workers: usize,
    pub pop_workers: usize,
    pub session_hours: usize,
}
impl Limits {
    pub fn parse(config: &str) -> Result<Self> {
        let read = |name: &str, default: usize, min: usize, max: usize| -> Result<usize> {
            let mut rows = config
                .lines()
                .filter_map(|line| line.split_once('='))
                .filter(|(k, _)| k.trim() == name);
            let Some((_, raw)) = rows.next() else {
                return Ok(default);
            };
            if rows.next().is_some() {
                return Err(format!("Duplicate setting {name}").into());
            }
            raw.trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| format!("{name} must be an integer in {min}..={max}").into())
        };
        let limits = Self {
            memory_mib: read("MEMORY_MIB", 768, 256, 900)?,
            message_bytes: read("MESSAGE_MIB", 5, 1, 10)? * MIB,
            mailbox_bytes: read("MAILBOX_MIB", 5120, 1, 1048576)? as u64 * MIB as u64,
            messages: read("MAX_MESSAGES", MAX_FILES, 1, MAX_FILES)?,
            mx_workers: read("MX_WORKERS", 12, 1, 24)?,
            submit_workers: read("SUBMIT_WORKERS", 4, 1, 4)?,
            pop_workers: read("POP_WORKERS", 4, 1, 8)?,
            session_hours: read("WEB_SESSION_HOURS", 8, 1, 24)?,
        };
        if limits.message_bytes as u64 > limits.mailbox_bytes {
            return Err("MESSAGE_MIB exceeds MAILBOX_MIB".into());
        }
        Ok(limits)
    }
    pub fn accepts(&self, count: usize, used: u64, incoming: u64, trace: u64) -> bool {
        count < self.messages
            && incoming <= self.message_bytes as u64
            && used
                .checked_add(incoming)
                .and_then(|n| n.checked_add(trace))
                .is_some_and(|sum| sum <= self.mailbox_bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_bounds() {
        let l = Limits::parse("").unwrap();
        assert_eq!(l.memory_mib, 768);
        assert_eq!(l.message_bytes, 5 * MIB);
        for invalid in [
            "MEMORY_MIB=901",
            "MEMORY_MIB=0",
            "POP_WORKERS=hello",
            "MAX_MESSAGES=10001",
            "MX_WORKERS=2\nMX_WORKERS=5",
            "MAILBOX_MIB=2",
        ] {
            assert!(Limits::parse(invalid).is_err(), "{invalid}");
        }
    }
    #[test]
    fn applies_quotas() {
        let l = Limits::parse("MAX_MESSAGES=2\nMESSAGE_MIB=1\nMAILBOX_MIB=2").unwrap();
        let mb = MIB as u64;
        assert!(l.accepts(1, mb, mb, 0));
        assert!(!l.accepts(2, mb, 1, 0));
        assert!(!l.accepts(0, 0, mb + 1, 0));
        assert!(l.accepts(0, 0, mb, 128));
        assert!(!l.accepts(0, mb, mb, 128));
        assert!(!l.accepts(1, mb + 1, mb, 0));
        assert!(!l.accepts(1, u64::MAX, 1, 0));
    }
}
