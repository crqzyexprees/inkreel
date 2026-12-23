//! Random schedules against the real merge and the real encrypted file code, with a separate
//! record of who had seen what, to say afterwards whether every device ended the same and
//! whether any change lost to one its author had already seen.
//!
//! One schedule: 2–4 devices of one Profile share a folder that also holds another Profile's
//! file. Steps are picked at random: a change or removal on a device; a sync (read every file
//! in the folder, merge, write this device's file); a clock set wrong; a device put back to an
//! older copy of itself. With faults on, a sync can stop before it saves, after it saves but
//! before it writes, or half-way through writing (the half file stays visible); the folder can
//! hand back an older version of a file, a cut-off one, one with a flipped bit, or keep a
//! stale "conflicted copy" under another name. Then faults stop and every device syncs twice.

use std::collections::BTreeMap;

use super::{Reg, SharedClock, Stamp, State, SyncKey, decode_file, encode_file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Inkreel: larger (stamp, value) wins.
    Inkreel,
    /// Komikku's `SyncService` rule on the same schedules: a counter per item goes up by one on
    /// each change, and the other side's copy is taken only when its counter is higher.
    KomikkuTie,
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub rule: Rule,
    pub faults: bool,
    pub wrong_clocks: bool,
    /// Stamp with [`SharedClock`] (what the app does) rather than each device's raw clock.
    pub shared_clock: bool,
    /// Of 100 wrong settings of a clock, how many happen while the computer is off (the rest
    /// happen while it is on, where time-since-start still counts right).
    pub set_while_off: u64,
    pub steps: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Outcome {
    /// After the final syncs, two devices hold different states.
    pub diverged: bool,
    /// The final value of some register is one that a surviving change had already seen
    /// (or a value nobody wrote).
    pub lost: bool,
    /// The final value isn't the change made last by true time (can happen with wrong clocks
    /// when neither device had seen the other's change).
    pub not_latest_by_true_time: bool,
    /// A cut-off or damaged file was accepted as a state.
    pub accepted_damaged: bool,
    pub edits: u32,
    pub syncs: u32,
    pub crashes: u32,
    pub bad_reads: u32,
    pub rollbacks: u32,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

struct Dev {
    id: u64,
    state: State,
    /// Bit per change this device has made or received (the simulator's own record).
    seen: u64,
    clock_offset: i64,
    clock: SharedClock,
    boot: u64,
    file: String,
    snapshots: Vec<(State, u64, SharedClock)>,
}

struct Edit {
    reg_key: usize,
    reg: Reg,
    seen_before: u64,
    true_time: u64,
}

/// One version of a file in the folder: bytes, what its writer had seen, whether it is whole.
type Version = (Vec<u8>, u64, bool);

fn merge(rule: Rule, into: &mut State, from: &State) {
    match rule {
        Rule::Inkreel => {
            into.merge(from);
        }
        Rule::KomikkuTie => {
            for (k, r) in &from.regs {
                match into.regs.get(k) {
                    Some(l) if l.stamp.time >= r.stamp.time => {}
                    _ => {
                        into.regs.insert(k.clone(), r.clone());
                    }
                }
            }
        }
    }
}

pub fn run_one(seed: u64, cfg: &Config) -> Outcome {
    let mut r = Rng(seed);
    let mut out = Outcome::default();
    let key = SyncKey::from_bytes(std::array::from_fn(|i| (seed >> (i % 8)) as u8 ^ i as u8));
    let n_dev = 2 + r.below(3) as usize;
    let n_reg = 1 + r.below(5) as usize;
    let big = r.chance(12);
    let keys: Vec<String> = (0..n_reg).map(|i| format!("c\u{1f}7\u{1f}/m/{i}\u{1f}/c/{i}")).collect();
    let mut devs: Vec<Dev> = (0..n_dev)
        .map(|i| Dev {
            id: r.next() | 1,
            state: State::default(),
            seen: 0,
            clock_offset: if cfg.wrong_clocks { r.below(4000) as i64 - 2000 } else { 0 },
            clock: SharedClock::default(),
            boot: r.next() | 1,
            file: format!("dev{i}"),
            snapshots: vec![(State::default(), 0, SharedClock::default())],
        })
        .collect();
    let mut folder: BTreeMap<String, Vec<Version>> = BTreeMap::new();
    // Another Profile's file in the same folder: must be skipped, never merged.
    let other = SyncKey::from_bytes([seed as u8; 32]);
    let mut foreign = State::default();
    foreign.regs.insert(keys[0].clone(), Reg { stamp: Stamp { time: u64::MAX, dev: 1 }, value: Some(b"other profile".to_vec()) });
    folder.insert("foreign".into(), vec![(encode_file(&other, &foreign), 0, false)]);

    let mut edits: Vec<Edit> = Vec::new();
    let mut t: u64 = 1_800_000_000_000;

    let sync = |devs: &mut Vec<Dev>, i: usize, t: u64, folder: &mut BTreeMap<String, Vec<Version>>, r: &mut Rng, faults: bool, out: &mut Outcome| {
        out.syncs += 1;
        let mut merged = devs[i].state.clone();
        let mut seen = devs[i].seen;
        for versions in folder.values() {
            let mut idx = versions.len() - 1;
            if faults && r.chance(15) {
                // The folder hasn't caught up: an older version, or the file isn't there yet.
                let pick = r.below(versions.len() as u64 + 1) as usize;
                if pick == versions.len() {
                    continue;
                }
                idx = pick;
            }
            let (bytes, mask, whole) = &versions[idx];
            let mut damaged = !*whole;
            let mut data = std::borrow::Cow::Borrowed(bytes.as_slice());
            if faults && !bytes.is_empty() && r.chance(8) {
                let cut = r.below(bytes.len() as u64) as usize;
                data = std::borrow::Cow::Owned(bytes[..cut].to_vec());
                damaged = true;
            } else if faults && !bytes.is_empty() && r.chance(3) {
                let mut b = bytes.clone();
                let at = r.below(b.len() as u64) as usize;
                b[at] ^= 1 << r.below(8);
                data = std::borrow::Cow::Owned(b);
                damaged = true;
            }
            match decode_file(&key, &data) {
                Ok(s) => {
                    if damaged {
                        out.accepted_damaged = true;
                    }
                    merge(cfg.rule, &mut merged, &s);
                }
                Err(_) => out.bad_reads += 1,
            }
            if !damaged {
                seen |= mask;
            }
        }
        if faults && r.chance(5) {
            out.crashes += 1; // stopped before saving: the database transaction never happened
            return;
        }
        devs[i].state = merged;
        devs[i].seen = seen;
        if cfg.shared_clock {
            let wall = (t as i64 + devs[i].clock_offset).max(0) as u64;
            let newest = devs[i].state.newest();
            let (boot, clock) = (devs[i].boot, &mut devs[i].clock);
            clock.now_since_boot(wall, boot, t);
            clock.observe(wall, newest);
        }
        let snap = (devs[i].state.clone(), devs[i].seen, devs[i].clock);
        devs[i].snapshots.push(snap);
        if faults && r.chance(5) {
            out.crashes += 1; // saved, but stopped before writing its file
            return;
        }
        let bytes = encode_file(&key, &devs[i].state);
        let versions = folder.entry(devs[i].file.clone()).or_default();
        if faults && r.chance(5) {
            out.crashes += 1; // stopped half-way through writing; the half file stays visible
            let cut = r.below(bytes.len() as u64) as usize;
            versions.push((bytes[..cut].to_vec(), 0, false));
        } else {
            versions.push((bytes, devs[i].seen, true));
        }
        if faults && r.chance(3) {
            // A "conflicted copy": some older version of some file under a new name.
            let names: Vec<String> = folder.keys().cloned().collect();
            let name = &names[r.below(names.len() as u64) as usize];
            let v = &folder[name];
            let copy = v[r.below(v.len() as u64) as usize].clone();
            let new_name = format!("{name} (conflicted copy {})", out.syncs);
            folder.insert(new_name, vec![copy]);
        }
    };

    for _ in 0..cfg.steps {
        t += 1 + r.below(600_000);
        let i = r.below(n_dev as u64) as usize;
        let what = r.below(100);
        if what < 50 {
            if edits.len() >= 64 {
                continue;
            }
            let k = r.below(n_reg as u64) as usize;
            let id = edits.len();
            let value = if r.chance(15) {
                None
            } else {
                let mut v = vec![id as u8, 0xED];
                if big {
                    v.resize(400, id as u8);
                }
                Some(v)
            };
            let d = &mut devs[i];
            let changed = match cfg.rule {
                Rule::Inkreel => {
                    let wall = (t as i64 + d.clock_offset).max(0) as u64;
                    let now = if cfg.shared_clock { d.clock.now_since_boot(wall, d.boot, t) } else { wall };
                    d.state.set_local(&keys[k], value, now, d.id)
                }
                Rule::KomikkuTie => {
                    let version = d.state.regs.get(&keys[k]).map_or(0, |h| h.stamp.time) + 1;
                    d.state.regs.insert(keys[k].clone(), Reg { stamp: Stamp { time: version, dev: 0 }, value });
                    true
                }
            };
            if changed {
                edits.push(Edit { reg_key: k, reg: d.state.regs[&keys[k]].clone(), seen_before: d.seen, true_time: t });
                d.seen |= 1 << id;
                out.edits += 1;
                let snap = (d.state.clone(), d.seen, d.clock);
                d.snapshots.push(snap);
            }
        } else if what < 88 {
            sync(&mut devs, i, t, &mut folder, &mut r, cfg.faults, &mut out);
        } else if what < 94 {
            if cfg.wrong_clocks {
                // Seconds off, days off, or years off, either way.
                let scale = [5_000i64, 3 * 86_400_000, 2 * 365 * 86_400_000][r.below(3) as usize];
                devs[i].clock_offset = r.below(2 * scale as u64) as i64 - scale;
                if r.chance(cfg.set_while_off) {
                    devs[i].boot = r.next() | 1; // it was off: a new start
                }
            }
        } else if cfg.faults {
            // The device is put back to an older copy of itself (a restored disk image).
            let d = &mut devs[i];
            let (s, seen, clock) = d.snapshots[r.below(d.snapshots.len() as u64) as usize].clone();
            d.state = s;
            d.seen = seen;
            d.clock = clock;
            out.rollbacks += 1;
        }
    }

    // Faults stop; everyone syncs twice.
    for _ in 0..2 {
        for i in 0..n_dev {
            sync(&mut devs, i, t, &mut folder, &mut r, false, &mut out);
        }
    }

    out.diverged = devs.iter().any(|d| d.state != devs[0].state);
    let alive = devs.iter().fold(0u64, |m, d| m | d.seen);
    for d in &devs {
        // Judge each device's own result, so a divergent device can't hide behind device 0.
        for (k, key) in keys.iter().enumerate() {
            let on_reg: Vec<usize> = (0..edits.len()).filter(|&e| edits[e].reg_key == k && alive & (1 << e) != 0).collect();
            let winner = d.state.regs.get(key);
            if on_reg.is_empty() {
                if winner.is_some() && !edits.iter().any(|e| e.reg_key == k && Some(&e.reg) == winner) {
                    out.lost = true; // a value nobody wrote (e.g. the other Profile's)
                }
                continue;
            }
            let candidates: Vec<usize> = on_reg.iter().copied().filter(|&e| Some(&edits[e].reg) == winner).collect();
            let clean = candidates.iter().any(|&c| !on_reg.iter().any(|&e| e != c && edits[e].seen_before & (1 << c) != 0));
            if !clean {
                out.lost = true;
            }
            let latest = on_reg.iter().copied().max_by_key(|&e| edits[e].true_time).unwrap();
            if !candidates.contains(&latest) {
                out.not_latest_by_true_time = true;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Totals {
    pub schedules: u64,
    pub diverged: u64,
    pub lost: u64,
    pub not_latest_by_true_time: u64,
    pub accepted_damaged: u64,
    pub edits: u64,
    pub syncs: u64,
    pub crashes: u64,
    pub bad_reads: u64,
    pub rollbacks: u64,
    pub first_failure: Option<u64>,
}

impl Totals {
    pub fn add(&mut self, other: &Totals) {
        self.schedules += other.schedules;
        self.diverged += other.diverged;
        self.lost += other.lost;
        self.not_latest_by_true_time += other.not_latest_by_true_time;
        self.accepted_damaged += other.accepted_damaged;
        self.edits += other.edits;
        self.syncs += other.syncs;
        self.crashes += other.crashes;
        self.bad_reads += other.bad_reads;
        self.rollbacks += other.rollbacks;
        self.first_failure = self.first_failure.or(other.first_failure);
    }
}

pub fn run_many(seeds: std::ops::Range<u64>, cfg: &Config) -> Totals {
    let mut t = Totals::default();
    for seed in seeds {
        let o = run_one(seed, cfg);
        t.schedules += 1;
        t.diverged += o.diverged as u64;
        t.lost += o.lost as u64;
        t.not_latest_by_true_time += o.not_latest_by_true_time as u64;
        t.accepted_damaged += o.accepted_damaged as u64;
        t.edits += o.edits as u64;
        t.syncs += o.syncs as u64;
        t.crashes += o.crashes as u64;
        t.bad_reads += o.bad_reads as u64;
        t.rollbacks += o.rollbacks as u64;
        if (o.diverged || o.lost || o.accepted_damaged) && t.first_failure.is_none() {
            t.first_failure = Some(seed);
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inkreel_rule_survives_faults_and_wrong_clocks() {
        let cfg = Config { rule: Rule::Inkreel, faults: true, wrong_clocks: true, shared_clock: true, set_while_off: 50, steps: 40 };
        let t = run_many(0..3000, &cfg);
        assert_eq!((t.diverged, t.lost, t.accepted_damaged), (0, 0, 0), "{t:?}");
        assert!(t.crashes > 1000 && t.bad_reads > 3000 && t.rollbacks > 1000, "faults did happen: {t:?}");
    }

    #[test]
    fn the_simulator_can_see_a_bad_rule() {
        // Komikku's tie rule on the same kind of schedule, with no faults at all.
        let cfg = Config { rule: Rule::KomikkuTie, faults: false, wrong_clocks: false, shared_clock: false, set_while_off: 50, steps: 40 };
        let t = run_many(0..2000, &cfg);
        // Its counter does go up past what the device had seen, so nothing is "lost" in that
        // sense; what fails is that devices never agree, and which change stays is arbitrary.
        assert!(t.diverged > 200 && t.not_latest_by_true_time > 200, "{t:?}");
    }
}
