//! Sync between copies of Inkreel through any shared folder, with no server
//! (design: `docs/sync-design.md`).
//!
//! * [`State`]: what one Profile knows, as a map of small registers. Each register holds the
//!   latest value (or a removal record) and the [`Stamp`] of the change that put it there.
//! * [`State::merge`]: the larger `(stamp, value)` wins, per register. That order is total, so
//!   merging is commutative, associative and idempotent: every device that has seen the same
//!   files holds the same state, whatever the order, however often, however stale.
//! * [`encode_file`] / [`decode_file`]: one device's whole state as one encrypted, padded file.
//! * [`store`]: the same for a real Profile database. [`sim`]: random schedules with faults.

pub mod komikku;
pub mod komikku_phone;
pub mod phone;
pub mod sim;
pub mod store;

use std::collections::BTreeMap;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};

/// When a change was made, and where. Ordered by time, then device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    /// Milliseconds since 1970 by the device's clock, pushed past the stamp the device already
    /// held for the register, so a change always beats what its device had seen.
    pub time: u64,
    /// The device's random id for this Profile.
    pub dev: u64,
}

/// A device's idea of the time shared by all devices of a Profile: its own clock plus an
/// offset. The offset only ever moves the shared time forward: to the newest stamp seen in
/// another device's file, and over a backwards jump of the device's own clock. So once devices
/// have synced with each other they count from the same point at the same rate, whatever their
/// own clocks say, and a change made later really is stamped later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedClock {
    pub offset: i64,
    /// The last shared time read: never goes back.
    pub last: u64,
    /// Which start of the computer `last` was read in, and its time-since-start then (see
    /// [`SharedClock::now_since_boot`]). `boot == 0`: not known.
    pub boot: u64,
    pub boot_ms: u64,
}

impl SharedClock {
    /// The shared time now, given the device's own clock (milliseconds).
    pub fn now(&mut self, wall_ms: u64) -> u64 {
        let t = (wall_ms as i128 + self.offset as i128).clamp(0, i64::MAX as i128) as u64;
        if t < self.last {
            // The device's clock was set back: carry on from where the shared time was.
            self.offset = (self.last as i128 - wall_ms as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            return self.last;
        }
        self.last = t;
        t
    }

    /// As [`SharedClock::now`], but while the computer has stayed on since the last reading
    /// the time that passed is taken from its time-since-start (which nobody sets), so setting
    /// the clock while the computer is on changes nothing.
    pub fn now_since_boot(&mut self, wall_ms: u64, boot: u64, boot_ms: u64) -> u64 {
        let t = if boot != 0 && boot == self.boot && boot_ms >= self.boot_ms {
            let t = self.last.saturating_add(boot_ms - self.boot_ms).min(i64::MAX as u64);
            self.offset = (t as i128 - wall_ms as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            self.last = t;
            t
        } else {
            self.now(wall_ms)
        };
        self.boot = boot;
        self.boot_ms = boot_ms;
        t
    }

    /// Another device's stamp was seen: if it is ahead, the shared time moves up to it.
    pub fn observe(&mut self, wall_ms: u64, stamp_time: u64) {
        let stamp_time = stamp_time.min(i64::MAX as u64 / 2);
        if stamp_time > self.now(wall_ms) {
            self.offset = (stamp_time as i128 - wall_ms as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            self.last = stamp_time;
        }
    }
}

/// One register: the latest change. `value: None` is a removal record.
/// Ordered by stamp, then value, so two different registers are never "equal" in a merge.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reg {
    pub stamp: Stamp,
    pub value: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub regs: BTreeMap<String, Reg>,
}

impl State {
    /// Takes `reg` if it beats what is held. True when it did.
    pub fn merge_reg(&mut self, key: &str, reg: &Reg) -> bool {
        match self.regs.get_mut(key) {
            Some(held) if *held >= *reg => false,
            Some(held) => {
                *held = reg.clone();
                true
            }
            None => {
                self.regs.insert(key.to_owned(), reg.clone());
                true
            }
        }
    }

    /// Merges another state in. Returns the keys that changed here.
    pub fn merge(&mut self, other: &State) -> Vec<String> {
        let mut changed = Vec::new();
        for (key, reg) in &other.regs {
            if self.merge_reg(key, reg) {
                changed.push(key.clone());
            }
        }
        changed
    }

    /// The newest stamp time held (for [`SharedClock::observe`]).
    pub fn newest(&self) -> u64 {
        self.regs.values().map(|r| r.stamp.time).max().unwrap_or(0)
    }

    /// A change made on this device. Nothing happens (false) when the value is already held.
    /// The stamp is the clock's time, or just past the held stamp if the clock is behind it.
    pub fn set_local(&mut self, key: &str, value: Option<Vec<u8>>, now_ms: u64, dev: u64) -> bool {
        let held = self.regs.get(key);
        if held.is_some_and(|h| h.value == value) || (held.is_none() && value.is_none()) {
            return false;
        }
        let time = held.map_or(now_ms, |h| now_ms.max(h.stamp.time.saturating_add(1)));
        self.regs.insert(key.to_owned(), Reg { stamp: Stamp { time, dev }, value });
        true
    }
}

/// The secret every device of one Profile shares: 256 random bits. Whoever has it can read and
/// write that Profile's sync files; nobody else can tell them from random bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; 32]);

impl SyncKey {
    pub fn generate() -> Self {
        let mut k = [0u8; 32];
        OsRng.fill_bytes(&mut k);
        Self(k)
    }

    pub fn from_bytes(k: [u8; 32]) -> Self {
        Self(k)
    }

    /// Tells keys apart without being one: kept to notice when the key was changed.
    pub fn fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"inkreel sync key id\0");
        h.update(self.0);
        hex::encode(&h.finalize()[..16])
    }

    /// 64 hex digits in groups of eight, to copy to the other device.
    pub fn to_text(&self) -> String {
        let h = hex::encode(self.0);
        h.as_bytes().chunks(8).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let h: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        let bytes = hex::decode(h).ok()?;
        Some(Self(bytes.try_into().ok()?))
    }
}

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncKey(..)")
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    /// Half-written, damaged, or another Profile's file: the key doesn't open it. Skipped.
    #[error("not a complete file for this key")]
    NotOurs,
    /// Opened with the key, but written by a newer Inkreel.
    #[error("written by a newer version of Inkreel")]
    Newer,
    /// Opened with the key but the inside is wrong (a bug in the writer).
    #[error("damaged inside")]
    Malformed,
}

const FORMAT: u8 = 1;
const NONCE: usize = 24;
const TAG: usize = 16;
/// Smallest padded size; states below this are also too small to be worth compressing.
const MIN_PLAIN: usize = 4096;
const COMPRESS_FROM: usize = 1024;

/// Sizes a file is padded to: 4 KiB, then eight steps per doubling (at most 12.5% padding),
/// so a file's length says only roughly how big the Library is.
pub fn padded_len(n: usize) -> usize {
    if n <= MIN_PLAIN {
        return MIN_PLAIN;
    }
    let step = n.next_power_of_two() / 16;
    n.div_ceil(step) * step
}

fn put(out: &mut Vec<u8>, key: &str, reg: &Reg) {
    out.extend_from_slice(&(key.len() as u32).to_le_bytes());
    out.extend_from_slice(key.as_bytes());
    out.extend_from_slice(&reg.stamp.time.to_le_bytes());
    out.extend_from_slice(&reg.stamp.dev.to_le_bytes());
    match &reg.value {
        None => out.push(0),
        Some(v) => {
            out.push(1);
            out.extend_from_slice(&(v.len() as u32).to_le_bytes());
            out.extend_from_slice(v);
        }
    }
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], FileError> {
        if self.0.len() < n {
            return Err(FileError::Malformed);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, FileError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, FileError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, FileError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

/// The state's plain bytes (before compression): also what [`state_digest`] hashes.
fn payload(state: &State) -> Vec<u8> {
    let mut out = Vec::with_capacity(state.regs.len() * 96 + 8);
    out.extend_from_slice(&(state.regs.len() as u64).to_le_bytes());
    for (key, reg) in &state.regs {
        put(&mut out, key, reg);
    }
    out
}

/// SHA-256 of the state, to tell whether anything changed since the last file was written.
pub fn state_digest(state: &State) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(payload(state)))
}

/// One device's whole state as a file: `nonce(24) ‖ XChaCha20-Poly1305(key, nonce, plain)`.
/// `plain = format(1) ‖ compressed(1) ‖ body_len(8) ‖ body ‖ zero padding`. No name, magic
/// number or anything else outside the encryption.
pub fn encode_file(key: &SyncKey, state: &State) -> Vec<u8> {
    use std::io::Write;
    let raw = payload(state);
    let (compressed, body) = if raw.len() >= COMPRESS_FROM {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
        z.write_all(&raw).expect("writing to memory");
        (1u8, z.finish().expect("writing to memory"))
    } else {
        (0u8, raw)
    };
    let mut plain = Vec::with_capacity(padded_len(body.len() + 10));
    plain.push(FORMAT);
    plain.push(compressed);
    plain.extend_from_slice(&(body.len() as u64).to_le_bytes());
    plain.extend_from_slice(&body);
    plain.resize(padded_len(plain.len()), 0);

    let mut nonce = [0u8; NONCE];
    OsRng.fill_bytes(&mut nonce);
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let sealed = cipher.encrypt(XNonce::from_slice(&nonce), plain.as_slice()).expect("in-memory encryption");
    let mut out = Vec::with_capacity(NONCE + sealed.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    out
}

pub fn decode_file(key: &SyncKey, file: &[u8]) -> Result<State, FileError> {
    use std::io::Read;
    if file.len() < NONCE + TAG {
        return Err(FileError::NotOurs);
    }
    let (nonce, sealed) = file.split_at(NONCE);
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let plain = cipher.decrypt(XNonce::from_slice(nonce), sealed).map_err(|_| FileError::NotOurs)?;
    let mut c = Cursor(&plain);
    if c.u8()? != FORMAT {
        return Err(FileError::Newer);
    }
    let compressed = c.u8()?;
    let len = c.u64()? as usize;
    let body = c.take(len)?;
    let raw;
    let mut c = match compressed {
        0 => Cursor(body),
        1 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(body).read_to_end(&mut out).map_err(|_| FileError::Malformed)?;
            raw = out;
            Cursor(&raw)
        }
        _ => return Err(FileError::Newer),
    };
    let count = c.u64()?;
    let mut state = State::default();
    for _ in 0..count {
        let klen = c.u32()? as usize;
        let key = std::str::from_utf8(c.take(klen)?).map_err(|_| FileError::Malformed)?.to_owned();
        let stamp = Stamp { time: c.u64()?, dev: c.u64()? };
        let value = match c.u8()? {
            0 => None,
            1 => {
                let vlen = c.u32()? as usize;
                Some(c.take(vlen)?.to_vec())
            }
            _ => return Err(FileError::Malformed),
        };
        state.regs.insert(key, Reg { stamp, value });
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(time: u64, dev: u64, v: Option<&str>) -> Reg {
        Reg { stamp: Stamp { time, dev }, value: v.map(|s| s.as_bytes().to_vec()) }
    }

    #[test]
    fn merge_is_a_join() {
        let mut a = State::default();
        a.regs.insert("x".into(), reg(5, 1, Some("a")));
        a.regs.insert("y".into(), reg(9, 1, None));
        let mut b = State::default();
        b.regs.insert("x".into(), reg(5, 2, Some("b")));
        b.regs.insert("y".into(), reg(3, 2, Some("old")));
        b.regs.insert("z".into(), reg(1, 2, Some("z")));
        let (mut ab, mut ba) = (a.clone(), b.clone());
        ab.merge(&b);
        ba.merge(&a);
        assert_eq!(ab, ba);
        assert_eq!(ab.regs["x"], reg(5, 2, Some("b")));
        assert_eq!(ab.regs["y"], reg(9, 1, None), "the newer removal beats the older value");
        let again = ab.clone();
        assert!(ab.merge(&again).is_empty() && ab.merge(&a).is_empty());
    }

    #[test]
    fn a_local_change_beats_what_the_device_held_even_with_a_clock_far_behind() {
        let mut s = State::default();
        s.regs.insert("x".into(), reg(1_000_000, 7, Some("from a device whose clock is ahead")));
        assert!(s.set_local("x", Some(b"mine".to_vec()), 5, 1));
        assert_eq!(s.regs["x"].stamp, Stamp { time: 1_000_001, dev: 1 });
        assert!(!s.set_local("x", Some(b"mine".to_vec()), 6, 1), "same value: no new change");
    }

    #[test]
    fn files_round_trip_and_reject_damage_and_other_keys() {
        let key = SyncKey::generate();
        let mut s = State::default();
        for i in 0..500 {
            s.regs.insert(format!("c\u{1f}123\u{1f}/manga/{i}\u{1f}/chapter/{i}"), reg(i, 9, (i % 7 != 0).then_some("[1,0,0]")));
        }
        for state in [State::default(), s] {
            let file = encode_file(&key, &state);
            assert_eq!(decode_file(&key, &file).unwrap(), state);
            assert_eq!(file.len(), NONCE + TAG + padded_len(file.len() - NONCE - TAG));
            assert_eq!(decode_file(&SyncKey::generate(), &file), Err(FileError::NotOurs));
            for cut in [0, 10, 40, file.len() / 2, file.len() - 1] {
                assert_eq!(decode_file(&key, &file[..cut]), Err(FileError::NotOurs));
            }
            let mut flipped = file.clone();
            flipped[file.len() / 2] ^= 1;
            assert_eq!(decode_file(&key, &flipped), Err(FileError::NotOurs));
        }
        assert_eq!(SyncKey::from_text(&key.to_text()), Some(key));
    }

    #[test]
    fn shared_clock_follows_the_fastest_and_never_goes_back() {
        let mut c = SharedClock::default();
        assert_eq!(c.now(1000), 1000);
        c.observe(1100, 9_000_000); // another device is far ahead
        assert_eq!(c.now(1200), 9_000_100, "counting on from its time at this device's rate");
        assert_eq!(c.now(200), 9_000_100, "own clock set back: the shared time stays");
        assert_eq!(c.now(260), 9_000_160);
        c.observe(300, 5); // an old stamp changes nothing
        assert_eq!(c.now(300), 9_000_200);
    }

    #[test]
    fn padded_sizes() {
        assert_eq!(padded_len(1), 4096);
        assert_eq!(padded_len(4097), 4608);
        for n in [5000usize, 70_000, 1 << 20, (1 << 20) + 1, 9_999_999] {
            let p = padded_len(n);
            assert!(p >= n && (p - n) * 8 <= n + 8, "{n} -> {p}");
        }
    }
}
