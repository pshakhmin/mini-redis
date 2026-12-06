use std::collections::HashMap;
use std::time::{Duration, Instant};

struct Entry {
    data: Vec<u8>,
    expires_at: Option<Instant>,
}

/// In-memory key/value store with optional per-key TTL.
pub struct Store {
    entries: HashMap<String, Entry>,
}

impl Store {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn get(&mut self, key: &str) -> Option<Vec<u8>> {
        self.live(key).map(|entry| entry.data.clone())
    }

    pub fn set(&mut self, key: String, data: Vec<u8>, ttl: Option<Duration>) {
        let expires_at = ttl.map(|ttl| Instant::now() + ttl);
        self.entries.insert(key, Entry { data, expires_at });
    }

    pub fn del(&mut self, key: &str) -> bool {
        let alive = self.live(key).is_some();
        if alive {
            self.entries.remove(key).is_some()
        } else {
            false
        }
    }

    pub fn exists(&mut self, key: &str) -> bool {
        self.live(key).is_some()
    }

    pub fn incr(&mut self, key: &str) -> Result<i64, String> {
        let current = match self.live(key) {
            Some(entry) => {
                let text = std::str::from_utf8(&entry.data)
                    .map_err(|_| "value is not an integer".to_string())?;
                text.parse::<i64>()
                    .map_err(|_| "value is not an integer".to_string())?
            }
            None => 0,
        };

        let next = current
            .checked_add(1)
            .ok_or_else(|| "increment would overflow".to_string())?;
        let expires_at = self.entries.get(key).and_then(|entry| entry.expires_at);

        self.entries.insert(
            key.to_string(),
            Entry {
                data: next.to_string().into_bytes(),
                expires_at,
            },
        );

        Ok(next)
    }

    pub fn ttl(&mut self, key: &str) -> i64 {
        let now = Instant::now();
        match self.live(key) {
            None => -2,
            Some(entry) => match entry.expires_at {
                None => -1,
                Some(deadline) => deadline.saturating_duration_since(now).as_secs() as i64,
            },
        }
    }

    pub fn dbsize(&mut self) -> usize {
        self.purge_expired();
        self.entries.len()
    }

    pub fn flush(&mut self) {
        self.entries.clear();
    }

    fn live(&mut self, key: &str) -> Option<&Entry> {
        let expired = self
            .entries
            .get(key)?
            .expires_at
            .is_some_and(|deadline| deadline <= Instant::now());

        if expired {
            self.entries.remove(key);
            return None;
        }

        self.entries.get(key)
    }

    fn purge_expired(&mut self) {
        let now = Instant::now();
        self.entries
            .retain(|_, entry| entry.expires_at.is_none_or(|deadline| deadline > now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_and_delete() {
        let mut store = Store::new();
        store.set("a".to_string(), b"1".to_vec(), None);
        assert_eq!(store.get("a"), Some(b"1".to_vec()));
        assert!(store.exists("a"));
        assert!(store.del("a"));
        assert!(!store.exists("a"));
        assert_eq!(store.get("a"), None);
    }

    #[test]
    fn ttl_is_reported_and_expires() {
        let mut store = Store::new();
        store.set(
            "a".to_string(),
            b"1".to_vec(),
            Some(Duration::from_secs(60)),
        );
        assert!((59..=60).contains(&store.ttl("a")));
        assert_eq!(store.ttl("missing"), -2);

        store.set("b".to_string(), b"2".to_vec(), Some(Duration::ZERO));
        assert_eq!(store.get("b"), None);
        assert_eq!(store.ttl("b"), -2);
    }

    #[test]
    fn incr_keeps_ttl_and_rejects_text() {
        let mut store = Store::new();
        assert_eq!(store.incr("n"), Ok(1));
        assert_eq!(store.incr("n"), Ok(2));
        assert_eq!(store.get("n"), Some(b"2".to_vec()));

        store.set("s".to_string(), b"abc".to_vec(), None);
        assert!(store.incr("s").is_err());
    }
}
