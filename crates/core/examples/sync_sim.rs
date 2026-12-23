//! `cargo run --release -p inkreel-core --example sync_sim -- <schedules> [threads] [first seed]`
//! Random sync schedules with faults (see `inkreel_core::sync::sim`). Exit code 1 on any failure.

use inkreel_core::sync::sim::{Config, Rule, Totals, run_many};

fn run(name: &str, cfg: Config, first: u64, n: u64, threads: u64) -> Totals {
    let start = std::time::Instant::now();
    let per = n.div_ceil(threads);
    let handles: Vec<_> = (0..threads)
        .map(|i| {
            let (a, b) = (first + i * per, first + ((i + 1) * per).min(n));
            std::thread::spawn(move || run_many(a..b, &cfg))
        })
        .collect();
    let mut t = Totals::default();
    for h in handles {
        t.add(&h.join().unwrap());
    }
    println!(
        "{name}: {} schedules (seeds {first}..{}), {} changes, {} syncs, {} crashes, {} bad or other-Profile files skipped, {} restores of an old copy, {:.0} s",
        t.schedules, first + n, t.edits, t.syncs, t.crashes, t.bad_reads, t.rollbacks, start.elapsed().as_secs_f64()
    );
    println!(
        "  devices that ended different: {}   a change lost to one its author had seen: {}   damaged file accepted: {}   final value not the last by true time: {} ({:.3}%)   first failing seed: {:?}",
        t.diverged, t.lost, t.accepted_damaged, t.not_latest_by_true_time,
        100.0 * t.not_latest_by_true_time as f64 / t.schedules.max(1) as f64, t.first_failure
    );
    t
}

fn main() {
    let mut args = std::env::args().skip(1);
    let n: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(100_000);
    let threads: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(2);
    let first: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    let full = run("Inkreel rule, faults + wrong clocks", Config { rule: Rule::Inkreel, faults: true, wrong_clocks: true, steps: 40 }, first, n, threads);
    let side = n / 10;
    run("Inkreel rule, faults, right clocks", Config { rule: Rule::Inkreel, faults: true, wrong_clocks: false, steps: 40 }, first, side, threads);
    run("Inkreel rule, no faults, clocks within 2 s", Config { rule: Rule::Inkreel, faults: false, wrong_clocks: false, steps: 40 }, first, side, threads);
    run("Komikku tie rule, no faults (comparison)", Config { rule: Rule::KomikkuTie, faults: false, wrong_clocks: false, steps: 40 }, first, side, threads);
    if full.diverged + full.lost + full.accepted_damaged > 0 {
        std::process::exit(1);
    }
}
