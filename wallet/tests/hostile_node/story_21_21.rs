//! Story 21.21 (D-835, T5, T22; DW-1114): the REAL `agc-wallet` binary, its real store and a scripted node, for the lines a user reads about money received: how deep
//! each received payment is (the command-level pin DW-1114 asked for), and `list` with settled and arriving notes apart, the node and block its figures rest on, and a
//! change note labelled as the user's own. `[CANDIDATE]`: one stub on loopback; it clears nothing (I-9).
use super::*;

fn scan_out(r: &Rig, node: &str) -> String {
    let (ok, out, err) = r.cli(&["scan", "--node", node, "--network", "local"]);
    assert!(ok, "{out}{err}");
    out
}

/// ⭐ **DW-1114.** The line a scan prints for each received payment says how deep it is, and that a reorganisation can still undo it until it is 1,440 blocks deep. The
/// chain here has twelve blocks, so every payment is shallower than that: block 1 is 11 blocks deep and block 12 is 0 deep. (The line at and beyond the depth is pinned
/// where it is made: `words::receive_depth`, `wallet/tests/story_21_17.rs`.)
#[test]
fn story_21_21_the_scan_command_prints_the_receive_depth_line_for_each_payment() {
    let r = rig("2121-depth");
    let chain = chain_with(|_| r.pk);
    let root = chain.root;
    let node = scan_node(chain, root, |_| {});
    let out = scan_out(&r, &node);
    let last = HEIGHT;
    for (block, depth) in [(1, last - 1), (6, last - 6), (last, 0)] {
        let line = format!("Found a payment of 1000.000000000 AGC in block {block}, {depth} blocks deep; until it is 1440 blocks deep a reorganisation can still undo it.");
        assert!(out.contains(&line), "{line}\n{out}");
    }
    assert_eq!(out.matches("Found a payment").count(), HEIGHT as usize, "{out}");
    assert!(!out.contains("on your node's word"), "no payment is at the depth: {out}");
    // The scan's own closing line names the node and the block.
    assert!(out.contains(&format!("Your node ({node})")) || out.contains(&format!("your node ({node})")), "{out}");
}

/// ⭐ **T5.** After a scan, `list` shows the twelve young notes as ARRIVING (and spendable), the settled class empty, the total, and the node and block the figures rest on.
/// A rescan lists the same. The control is the same wallet with its notes deep: settled.
#[test]
fn story_21_21_list_shows_arriving_notes_apart_and_names_the_node_and_block() {
    let r = rig("2121-arriving");
    let chain = chain_with(|_| r.pk);
    let root = chain.root;
    let node = scan_node(chain, root, |_| {});
    scan_out(&r, &node);
    let (ok, listed, err) = r.cli(&["list", "--network", "local"]);
    assert!(ok, "{listed}{err}");
    assert_eq!(listed.matches(" Arriving (").count(), HEIGHT as usize, "every row is arriving: {listed}");
    assert!(listed.contains("Settled (found 1440 or more blocks below the last block scanned): 0.000000000 AGC in 0 note(s)."), "{listed}");
    // Each note is 1,000 AGC stamped epoch 0 and listed at the scan's tip, block 12, which is LocalNet's epoch 1: held one epoch, each owes its city
    // 5.000000001 AGC (995/1000, floored) and is listed at 994.999999999 AGC, so twelve are 11,939.999999988 AGC (`list` shows a note's value after what
    // it owes, since Story 3.1). The figure 12,000 was written without a run (no-test window) and was the face value; corrected on the owed run of 2026-12-10.
    assert!(listed.contains("spendable, and a reorganisation can still undo it): 11939.999999988 AGC in 12 note(s)."), "{listed}");
    assert!(listed.contains("Total: 11939.999999988 AGC"), "{listed}");
    assert!(listed.contains(&format!("your node ({node})")) && listed.contains(&format!("up to block {HEIGHT}")) && listed.contains("this wallet's own scan"), "{listed}");
    // The store holds the node the scan came from.
    assert_eq!(Store::open(&r.path, "pw").unwrap().scanned_from(), Some(node.as_str()));
    let (ok, again, err) = r.cli(&["rescan", "--node", &node, "--network", "local"]);
    assert!(ok, "{again}{err}");
    let (_, relisted, _) = r.cli(&["list", "--network", "local"]);
    assert_eq!(relisted, listed, "a rescan lists the same");
}

/// ⭐ A wallet file with notes at three depths: the deep one is SETTLED, the two shallow ones ARRIVING, each class totalled, both together, and the file's own record of the node
/// it scanned. A note that is the change of a payment this wallet's file records building says so. A file that records no node says that.
#[test]
fn story_21_21_list_separates_settled_from_arriving_and_labels_a_change_note() {
    let d = std::env::temp_dir().join(format!("agc-hostile-{}-2121-classes", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("w.agcw");
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let (deep, young, change) = {
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, keys.address(), true).unwrap();
        let mk = |h: &mut Hasher, amount: u64, seed: u64| Note::new(h, keys.address().pk, amount * COIN, from_u64(seed), 0).unwrap();
        let (deep, young, change) = (mk(&mut h, 10, 1), mk(&mut h, 20, 2), mk(&mut h, 30, 3));
        s.add_note(&deep, 100).unwrap();
        s.add_note(&young, 2_000).unwrap();
        s.add_note(&change, 2_100).unwrap();
        s.set_last_scanned_height(2_100).unwrap();
        // The change note is the second output of a payment this wallet's file records building.
        let paid = wallet::send::Paid { recipient: keys.address().clone(), amount: COIN, rseed: [9; 32], stamp: 0 };
        let record = wallet::store::SentRecord {
            paid,
            commitment: from_u64(99),
            change_commitment: change.commitment,
            payment: "00".into(),
            network: agc_constants::Network::MainNet,
            anchor_height: None,
            anchor_leaves: None,
        };
        s.record_sent(&[record]).unwrap();
        (deep, young, change)
    };
    let _ = (&deep, &young);
    let r = Rig { path: path.clone(), wire: vec![], nullifier: [0; 32], pk: keys.address().pk };
    // No node recorded yet: said.
    let (ok, out, err) = r.cli(&["list"]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("Settled (found 1440 or more blocks below the last block scanned): 10.000000000 AGC in 1 note(s)."), "{out}");
    assert!(out.contains("a reorganisation can still undo it): 50.000000000 AGC in 2 note(s)."), "{out}");
    assert!(out.contains("Total: 60.000000000 AGC"), "{out}");
    assert!(out.contains("up to block 2100") && out.contains("does not record which node"), "{out}");
    // 2,000 is 100 blocks below the tip, and 2,100 is 0: both arriving; block 100 is 2,000 below, settled.
    assert!(out.contains("100 blocks deep") && out.contains("0 blocks deep"), "{out}");
    let change_row = out.lines().find(|l| l.starts_with("30.")).unwrap_or_else(|| panic!("{out}"));
    assert!(change_row.contains("Your own change") && change_row.contains("Arriving"), "{change_row}");
    assert_eq!(out.matches("Your own change").count(), 1, "{out}");
    let _ = change;
    // With a node recorded, it is named.
    Store::open(&path, "pw").unwrap().set_scanned_from("127.0.0.1:18142").unwrap();
    let (ok, out, err) = r.cli(&["list"]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("your node (127.0.0.1:18142)") && out.contains("up to block 2100"), "{out}");
}
