use super::Result;
use serde_json::Value;
use subtle::ConstantTimeEq;

pub struct Access {
    token: String,
    pub flag: bool,
    pub send: bool,
}
impl Access {
    pub fn parse(token: &str, permissions: &str, password: &str) -> Result<Option<Self>> {
        if token.is_empty() {
            return Ok(None);
        }
        if token.len() != 64 || !token.bytes().all(|c| c.is_ascii_hexdigit()) || token == password {
            return Err("API_TOKEN must be 64 hex characters and different from PASSWORD".into());
        }
        let mut access = Self {
            token: token.to_owned(),
            flag: false,
            send: false,
        };
        for permission in permissions.split(',').map(str::trim) {
            match permission {
                "" | "read" => {}
                "flag" => access.flag = true,
                "send" => access.send = true,
                _ => return Err("API_PERMISSIONS accepts read,flag,send".into()),
            }
        }
        Ok(Some(access))
    }
    pub fn authorized(&self, header: &str) -> bool {
        header
            .strip_prefix("Bearer ")
            .is_some_and(|s| bool::from(self.token.as_bytes().ct_eq(s.as_bytes())))
    }
    pub fn validate(
        &self,
        op: &str,
        v: &Value,
    ) -> std::result::Result<(), (&'static str, &'static str)> {
        let invalid = ("400 Bad Request", "Invalid operation or parameters");
        match op {
            "status" => return Ok(()),
            "list" => {
                if v.get("folder").is_some_and(|f| {
                    !matches!(
                        f.as_str(),
                        Some("inbox" | "star" | "unread" | "archive" | "trash")
                    )
                }) || v
                    .get("page")
                    .is_some_and(|p| p.as_u64().is_none_or(|n| n > 249))
                    || v.get("q")
                        .is_some_and(|q| q.as_str().is_none_or(|s| s.len() > 512))
                {
                    return Err(invalid);
                }
                return Ok(());
            }
            "send" if !self.send => return Err(("403 Forbidden", "Sending is disabled")),
            "send" => {
                return if v["to"].is_string()
                    && v["body"].is_string()
                    && v.get("subject").is_none_or(Value::is_string)
                    && v.get("reply_to_id")
                        .is_none_or(|id| id.as_str().is_some_and(super::inbox::valid_id))
                {
                    Ok(())
                } else {
                    Err(invalid)
                };
            }
            "flag" if !self.flag => return Err(("403 Forbidden", "Flag changes are disabled")),
            "flag"
                if !v["on"].is_boolean()
                    || !matches!(
                        v["flag"].as_str(),
                        Some("read" | "star" | "archive" | "trash")
                    ) =>
            {
                return Err(invalid);
            }
            "read" | "download" | "flag" => {}
            _ => return Err(invalid),
        }
        let id = v["id"].as_str().ok_or(invalid)?;
        if !super::inbox::valid_id(id) {
            return Err(invalid);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn permissions() {
        let key = "d".repeat(64);
        assert!(Access::parse("", "", "").unwrap().is_none());
        assert!(Access::parse(&key, "", &key).is_err());
        assert!(Access::parse(&key, "all", "").is_err());
        let access = Access::parse(&key, "", "").unwrap().unwrap();
        assert!(!access.authorized("Bearer invalid"));
        assert!(access.authorized(&format!("Bearer {key}")));
        for op in ["send", "flag", "purge", "login"] {
            assert!(access.validate(op, &json!({})).is_err())
        }
        assert!(access.validate("list", &json!({"page":-1})).is_err());
    }
}
