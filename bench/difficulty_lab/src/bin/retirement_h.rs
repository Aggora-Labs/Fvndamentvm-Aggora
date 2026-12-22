//! Story 19.20: the checkpoint-retirement threshold H from a Monero header (`docs/security/launch-security.md` section A.3). `[CANDIDATE]`.
//! `retirement_h <header.json|-> [tip_height]`: the reply of `get_block_header_by_height`, from a file or stdin. Exit 1 on a refusal, 2 on bad usage or an
//! unreadable input; it never panics.
use agc_difficulty_lab::{retirement::threshold_from_header, Constants};
use std::io::Read;

fn usage(msg: &str) -> ! {
    eprintln!("{msg}\nusage: retirement_h <header.json|-> [tip_height]");
    std::process::exit(2);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let Some(path) = a.get(1) else { usage("no header given") };
    if a.len() > 3 {
        usage("too many arguments");
    }
    let mut s = String::new();
    let read = if path == "-" { std::io::stdin().read_to_string(&mut s).map(|_| ()) } else { std::fs::read_to_string(path).map(|t| s = t) };
    if let Err(e) = read {
        usage(&format!("cannot read {path}: {e}"));
    }
    let tip = match a.get(2) {
        None => None,
        Some(t) => match t.parse::<u64>() {
            Ok(v) => Some(v),
            Err(_) => usage(&format!("the tip height is not a number: {t}")),
        },
    };
    match threshold_from_header(&s, tip, &Constants::mainnet()) {
        Ok(t) => println!("B_g height {}\nB_g hash {}\nD_M {}\nH = floor(D_M * 60 / 240) = {}", t.height, t.hash, t.monero_difficulty, t.h),
        Err(e) => {
            eprintln!("refused: {e}");
            std::process::exit(1);
        }
    }
}
