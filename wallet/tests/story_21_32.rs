//! Story 21.32 (D-835, D-837 R1; finding N-5): a holder can learn what makes two nodes independent, and where to find one. `[CANDIDATE]`; nothing clears I-9.
//! WRITTEN on the laptop (build checks only), owed to the server: `cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets cargo test --release -- story_21_32_ story_21_23_what_this_cannot_show_is_written`.

const PAGE: &str = include_str!("../../docs/operations/second-node.md");

/// The page names the three layers, says what the wallet cannot tell, says the list is empty and why, and names no host.
#[test]
fn story_21_32_the_page_says_what_independence_is_and_that_the_list_is_empty() {
    let lower = PAGE.to_lowercase();
    for layer in ["operator", "host", "network path"] {
        assert!(lower.contains(layer), "the page names the layer `{layer}`");
    }
    assert!(lower.contains("same machine") || lower.contains("one machine"), "the page says same machine");
    assert!(lower.contains("intermediary"), "the page says why one intermediary adds nothing");
    assert!(lower.contains("one operator running two nodes"), "the page says what the wallet cannot tell");
    assert!(PAGE.contains("No list of public nodes exists yet"), "the empty list is stated");
    assert!(PAGE.contains("D-837") && PAGE.contains("20.27b"), "the list waits on the operators, and the page says where that is recorded");
    assert!(PAGE.contains("[CANDIDATE]") && PAGE.contains("I-9"), "the page says it is a candidate and unaudited");
    assert!(lower.contains("never as independent"), "the project's own node is never called independent");

    // A page that names no address cannot send a holder to a bad one.
    for forbidden in [".org", ".com", ".net", "http"] {
        assert!(!lower.contains(forbidden), "the page names a host or a URL (`{forbidden}`)");
    }
    // Nor an address by number: no run of four dot-separated groups of digits (an IPv4 address).
    let mut chars = PAGE.char_indices();
    while let Some((at, c)) = chars.next() {
        if !c.is_ascii_digit() || (at > 0 && PAGE.as_bytes()[at - 1].is_ascii_digit()) {
            continue;
        }
        let run: String = PAGE[at..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let groups: Vec<&str> = run.trim_end_matches('.').split('.').collect();
        assert!(!(groups.len() >= 4 && groups.iter().all(|g| !g.is_empty())), "the page names an address by number (`{run}`)");
    }

    // The four documents that point to it carry a Markdown link to the page, by the path that resolves from where each one is.
    for (name, text, target) in [
        ("wallet/README.md", include_str!("../README.md"), "](../docs/operations/second-node.md)"),
        ("docs/wallet/wallet-ux.md", include_str!("../../docs/wallet/wallet-ux.md"), "](../operations/second-node.md)"),
        ("docs/README.md", include_str!("../../docs/README.md"), "](operations/second-node.md)"),
        ("docs/design.md", include_str!("../../docs/design.md"), "](operations/second-node.md)"),
    ] {
        assert!(text.contains(target), "{name} links the page as `{target}`, not only by name");
    }
}

/// The wallet's own words point to the page, and the pinned wording of Story 21.23 is intact before the new sentence.
#[test]
fn story_21_32_the_wallet_words_point_to_the_page() {
    let said = wallet::words::TWO_NODES_CANNOT_SHOW;
    assert!(said.contains("docs/operations/second-node.md"), "{said}");
    assert!(said.contains("one operator running two nodes") && said.contains("21.24b") && said.contains("21.32"), "{said}");
}
