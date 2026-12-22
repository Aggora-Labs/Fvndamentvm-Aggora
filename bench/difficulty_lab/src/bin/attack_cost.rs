//! Story 19.20: prints the tables of `RESULTS.md` section "Story 19.20". `cargo run --release --no-default-features --bin attack_cost`.
use agc_difficulty_lab::attack_cost::*;
use agc_difficulty_lab::{reward_agc_per_block, Constants};

fn si(x: f64) -> String {
    if !x.is_finite() {
        return "inf".into();
    }
    format!("{x:.3e}")
}

fn main() {
    let c = Constants::mainnet();
    let inp = Inputs::dated_2026_12_06();
    println!("inputs: {inp:?}\nMonero hashrate {} H/s; USD per hash (opportunity-cost price) {}; block target {} s; floor {}; epoch {}; rewind cap {}; reward {} AGC", si(inp.monero_hashrate()), si(inp.usd_per_hash()), c.target_time, c.min_difficulty, EPOCH_BLOCKS, MAX_REWIND_DEPTH, reward_agc_per_block());

    println!("\nPART 1: selfish miner, two branches, 4,000,000 blocks found, seed 1 (revenue = share of canonical blocks; Eyal-Sirer in brackets)");
    for gamma in [0.0, 0.5, 1.0] {
        for alpha in [0.25, 0.33, 0.40] {
            let t = two_branch(alpha, gamma, 4_000_000, 1, true);
            let (honest, held, retargeted) = selfish_daily_agc(&t, &c);
            println!("  gamma {gamma:.1} alpha {alpha:.2}: share {:.4} [{:.4}] stale {:.4} orphaned (selfish {}, honest {}); AGC a day: honest {:.0}; selfish, difficulty held {:.0} (cost of starting {:+.0}); selfish after retarget {:.0} (gain {:+.0})", t.share(), eyal_sirer_revenue(alpha, gamma), t.stale_rate(), t.selfish_orphaned, t.honest_orphaned, honest, held, honest - held, retargeted, retargeted - honest);
        }
    }

    println!("\nPART 2: a pool's share of AGC by participation and its share of Monero (marginal hashes for AGC: 0)");
    for phi in [0.01, 0.10, 0.50] {
        let d = agc_difficulty(&inp, &c, phi);
        println!("  participation {:>4.0} % of Monero: AGC hashrate {} H/s, difficulty {}", phi * 100.0, si(inp.monero_hashrate() * phi), si(d));
        for s in [0.01, 0.05, 0.25, 0.33] {
            match pool_agc_share(s, phi) {
                Ok(share) => println!("    pool with {:>4.0} % of Monero holds {:>5.1} % of AGC", s * 100.0, share * 100.0),
                Err(_) => println!("    pool with {:>4.0} % of Monero: impossible (more than the participating share)", s * 100.0),
            }
        }
    }
    println!("  Monero share a pool needs for 51 % of AGC = 0.51 x participation");

    println!("\nPARTS 3 and 4: rewriting history. n = blocks of history when the attacker starts; the reorg at overtaking is n r/(r-1) blocks deep and costs that many blocks of work (hashes = depth x D). r = attacker / honest hashrate. USD at {} USD a hash is an OPPORTUNITY-COST price, neither a floor nor a ceiling (an owner pays electricity; a merge-miner's marginal hash cost is ~0; a winning branch also earns its block rewards). A row whose depth exceeds the rewind cap ({}) applies only to nodes that accept a deep branch (a fresh sync, or before checkpoints): synced nodes refuse it whatever the work.", si(inp.usd_per_hash()), MAX_REWIND_DEPTH);
    let rows: Vec<(String, f64)> = vec![
        ("the floor (difficulty 600,000)".into(), c.min_difficulty as f64),
        ("launch assumption 100 kH/s".into(), agc_difficulty_at(100_000.0, &c)),
        ("1 % of Monero participates".into(), agc_difficulty(&inp, &c, 0.01)),
        ("10 % of Monero participates".into(), agc_difficulty(&inp, &c, 0.10)),
        ("50 % of Monero participates".into(), agc_difficulty(&inp, &c, 0.50)),
    ];
    for (name, d) in &rows {
        println!("  {name}: difficulty {}", si(*d));
        for (n_name, b) in history_spans(&c) {
            let mut line = format!("    {n_name} (n = {b}):");
            for r in [2.0, 10.0] {
                let w = rewrite(b, *d, c.target_time, r);
                line += &format!("  r={r}: depth {:.0}{}, {} hashes, {:.1} h, {} USD;", w.reorg_depth, if w.within_cap { "" } else { " (past the cap)" }, si(w.hashes), w.hours, si(w.hashes * inp.usd_per_hash()));
            }
            let w = rewrite(b, *d, c.target_time, 0.5);
            line += &format!("  r=0.5: success probability {}", si(w.success_probability));
            println!("{line}");
        }
        let mut line = format!("    a split past the cap (reorg depth {}):", MAX_REWIND_DEPTH + 1);
        for r in [2.0, 10.0] {
            let w = split_past_rewind_cap(*d, c.target_time, r);
            line += &format!("  r={r}: {} hashes, {:.1} h, {} USD;", si(w.hashes), w.hours, si(w.hashes * inp.usd_per_hash()));
        }
        println!("{line}");
    }
}

fn agc_difficulty_at(hashrate: f64, c: &Constants) -> f64 {
    (hashrate * c.target_time as f64).max(c.min_difficulty as f64)
}
