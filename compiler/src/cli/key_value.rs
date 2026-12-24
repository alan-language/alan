use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct KeyValue {
    pub(super) key: String,
    pub(super) value: Option<String>
}

impl KeyValue {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }
}

impl FromStr for KeyValue {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (k, n) = match s.split_once('=') {
            Some((_, n)) if n.is_empty() => {
                return Err(format!("missing name after '=' in '{s}'"));
            }
            Some((k, n)) => (k, Some(n.to_string())),
            None => (s, None),
        };

        Ok(KeyValue { key: k.into(), value: n })
    }
}
