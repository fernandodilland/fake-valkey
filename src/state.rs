//! What the server keeps.
use crate::resp::Reply;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    net::TcpStream,
    sync::mpsc::Sender,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(crate) type Bytes = Vec<u8>;
pub(crate) type Hash = BTreeMap<Bytes, Bytes>;
pub(crate) type List = VecDeque<Bytes>;
pub(crate) type Set = BTreeSet<Bytes>;
pub(crate) type Scores = BTreeMap<Bytes, f64>;

pub(crate) const DATABASES: usize = 16;
const WRONG_TYPE: &str = "WRONGTYPE Operation against a key holding the wrong kind of value";

#[derive(Debug, Clone)]
pub(crate) enum Value {
    String(Bytes),
    Hash(Hash),
    List(List),
    Set(Set),
    Scores(Scores),
}

impl Value {
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Self::String(_) => "string",
            Self::Hash(_) => "hash",
            Self::List(_) => "list",
            Self::Set(_) => "set",
            Self::Scores(_) => "zset",
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::String(_) => false,
            Self::Hash(hash) => hash.is_empty(),
            Self::List(list) => list.is_empty(),
            Self::Set(set) => set.is_empty(),
            Self::Scores(scores) => scores.is_empty(),
        }
    }
}

/// A type that a key can hold.
pub(crate) trait Kind: Default {
    fn into_value(self) -> Value;
    fn get(value: &Value) -> Option<&Self>;
    fn get_mut(value: &mut Value) -> Option<&mut Self>;
}

macro_rules! kind {
    ($type:ty, $variant:ident) => {
        impl Kind for $type {
            fn into_value(self) -> Value {
                Value::$variant(self)
            }
            fn get(value: &Value) -> Option<&Self> {
                if let Value::$variant(value) = value {
                    Some(value)
                } else {
                    None
                }
            }
            fn get_mut(value: &mut Value) -> Option<&mut Self> {
                if let Value::$variant(value) = value {
                    Some(value)
                } else {
                    None
                }
            }
        }
    };
}
kind!(Bytes, String);
kind!(Hash, Hash);
kind!(List, List);
kind!(Set, Set);
kind!(Scores, Scores);

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub(crate) value: Value,
    /// In milliseconds since 1970.
    pub(crate) expires: Option<i64>,
}

#[derive(Debug, Default)]
pub(crate) struct Database {
    entries: BTreeMap<Bytes, Entry>,
    /// How many times each key has changed, for `WATCH`.
    changes: HashMap<Bytes, u64>,
    /// Nothing expires before this.
    next_expiry: Option<i64>,
}

impl Database {
    /// Removes what has expired.
    pub(crate) fn expire(&mut self, now: i64) {
        if self.next_expiry.is_none_or(|next| now < next) {
            return;
        }
        let gone = |entry: &Entry| entry.expires.is_some_and(|expires| expires <= now);
        let expired: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, e)| gone(e))
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            self.remove(&key);
        }
        self.next_expiry = self
            .entries
            .values()
            .filter_map(|entry| entry.expires)
            .min();
    }

    pub(crate) fn keys(&self) -> impl ExactSizeIterator<Item = &Bytes> {
        self.entries.keys()
    }

    pub(crate) fn entry(&self, key: &[u8]) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// Reads a value. Fails if it has another type.
    pub(crate) fn get<K: Kind>(&self, key: &[u8]) -> Result<Option<&K>, String> {
        let entry = self.entries.get(key);
        entry
            .map(|entry| K::get(&entry.value).ok_or_else(|| WRONG_TYPE.into()))
            .transpose()
    }

    /// Returns a value to change it. Call [`changed`](Self::changed) afterwards.
    pub(crate) fn get_mut<K: Kind>(&mut self, key: &[u8]) -> Result<Option<&mut K>, String> {
        let entry = self.entries.get_mut(key);
        entry
            .map(|entry| K::get_mut(&mut entry.value).ok_or_else(|| WRONG_TYPE.into()))
            .transpose()
    }

    /// The same, but creates the value if it is missing.
    pub(crate) fn get_or_create<K: Kind>(&mut self, key: &[u8]) -> Result<&mut K, String> {
        let new = || Entry {
            value: K::default().into_value(),
            expires: None,
        };
        let entry = self.entries.entry(key.to_vec()).or_insert_with(new);
        K::get_mut(&mut entry.value).ok_or_else(|| WRONG_TYPE.into())
    }

    /// Takes note of a change, and removes the key if nothing is left in it.
    pub(crate) fn changed(&mut self, key: &[u8]) {
        if self
            .entries
            .get(key)
            .is_some_and(|entry| entry.value.is_empty())
        {
            self.entries.remove(key);
        }
        *self.changes.entry(key.to_vec()).or_default() += 1;
    }

    pub(crate) fn insert(&mut self, key: &[u8], entry: Entry) {
        let expires = entry.expires;
        self.entries.insert(key.to_vec(), entry);
        self.expiry_added(expires);
        self.changed(key);
    }

    pub(crate) fn remove(&mut self, key: &[u8]) -> Option<Entry> {
        let entry = self.entries.remove(key)?;
        self.changed(key);
        Some(entry)
    }

    /// Changes when a key expires.
    pub(crate) fn set_expiry(&mut self, key: &[u8], expires: Option<i64>) {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.expires = expires;
            self.expiry_added(expires);
            self.changed(key);
        }
    }

    fn expiry_added(&mut self, expires: Option<i64>) {
        self.next_expiry = self.next_expiry.into_iter().chain(expires).min();
    }

    pub(crate) fn clear(&mut self) {
        for key in std::mem::take(&mut self.entries).into_keys() {
            self.changed(&key);
        }
    }

    /// Changes whenever the key does.
    pub(crate) fn version(&self, key: &[u8]) -> u64 {
        self.changes.get(key).copied().unwrap_or(0)
    }
}

/// What others need to know about a connection.
#[derive(Debug)]
pub(crate) struct Client {
    pub(crate) socket: TcpStream,
    /// Sends bytes without waiting for the client to read them.
    pub(crate) outbox: Sender<Bytes>,
    pub(crate) version: u8,
    pub(crate) channels: BTreeSet<Bytes>,
    pub(crate) patterns: BTreeSet<Bytes>,
}

impl Client {
    pub(crate) fn send(&self, reply: &Reply) {
        let mut bytes = Vec::new();
        reply.write(self.version, &mut bytes);
        // Fails if the client has left, which its own thread notices.
        let _ = self.outbox.send(bytes);
    }

    pub(crate) fn subscriptions(&self) -> usize {
        self.channels.len() + self.patterns.len()
    }
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) databases: [Database; DATABASES],
    pub(crate) clients: BTreeMap<i64, Client>,
    /// How far the clock has been moved.
    pub(crate) advanced: Duration,
    pub(crate) failure: Option<String>,
    pub(crate) stopped: bool,
    random: u64,
}

impl State {
    /// Milliseconds since 1970.
    pub(crate) fn now(&self) -> i64 {
        i64::try_from(self.time().as_millis()).unwrap_or(i64::MAX)
    }

    pub(crate) fn time(&self) -> Duration {
        let real = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        real.saturating_add(self.advanced)
    }

    /// A number below `limit`, which must not be zero.
    pub(crate) fn random(&mut self, limit: usize) -> usize {
        // `SplitMix64`.
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((z ^ (z >> 31)) % limit as u64).unwrap_or(0)
    }
}

/// What a connection keeps to itself.
#[derive(Debug, Default)]
pub(crate) struct Session {
    pub(crate) id: i64,
    pub(crate) database: usize,
    pub(crate) name: Bytes,
    pub(crate) transaction: Option<Transaction>,
    /// Database, key and version.
    pub(crate) watched: Vec<(usize, Bytes, u64)>,
    pub(crate) closing: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Transaction {
    pub(crate) commands: Vec<Vec<Bytes>>,
    pub(crate) broken: bool,
}
