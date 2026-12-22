//! Story 21.24a (D-835, T18): the wallet through an SSH tunnel. The local end of `ssh -N -L 18142:127.0.0.1:18142 USER@NODE` is `127.0.0.1:PORT`, so to the
//! wallet the node IS loopback and needs no `--allow-plaintext`. A node address that is not loopback is refused without the flag, in the words the page quotes.
//! The check is the one the binary calls (`GrpcTransport::new_with(node, allow_plaintext)`); no wallet code is moved. `[CANDIDATE]`.
//! Run: `cargo test --release story_21_24a_`.
use wallet::grpc::GrpcTransport;
use wallet::submit::TransportError;

/// The sentence the page quotes (`wallet/README.md`, `docs/wallet/wallet-ux.md`).
const QUOTED: &str = "this connection would be unencrypted beyond this machine; pass --allow-plaintext to accept that";

fn refusal(node: &str) -> String {
    let e = GrpcTransport::new_with(node, false).err().unwrap_or_else(|| panic!("{node} must be refused without --allow-plaintext"));
    let TransportError::Unreachable(why) = e else { panic!("{e:?}") };
    why
}

#[test]
fn story_21_24a_the_tunnel_end_is_loopback_and_needs_no_flag() {
    // The end of a tunnel: a listener on the loopback, as `ssh -L` makes. The wallet is given exactly what the page tells the user to type.
    let end = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = end.local_addr().unwrap().port();
    for node in [format!("127.0.0.1:{port}"), "127.0.0.1:18142".to_string()] {
        let t = GrpcTransport::new_with(&node, false).unwrap_or_else(|e| panic!("{node}: {e:?}"));
        assert!(!t.plaintext_allowed(), "{node}: no --allow-plaintext was given");
    }
}

#[test]
fn story_21_24a_a_node_beyond_this_machine_is_refused_without_the_flag_and_accepted_with_it() {
    // A private and a public address, the two a hobbyist will try before reading the page.
    for node in ["192.168.1.20:18142", "10.0.0.5:18142", "203.0.113.7:18142", "node.example.org:18142"] {
        let why = refusal(node);
        assert!(why.ends_with(QUOTED), "{node}: {why}");
        let t = GrpcTransport::new_with(node, true).unwrap_or_else(|e| panic!("{node} with the flag: {e:?}"));
        assert!(t.plaintext_allowed(), "{node}");
    }
    // The page quotes the library's own constant, word for word.
    assert_eq!(wallet::words::PLAINTEXT_REFUSAL, QUOTED);
}

#[test]
fn story_21_24a_a_tunnel_bound_to_all_interfaces_is_not_what_the_wallet_sees_as_loopback() {
    // The page says never `-g` or a `0.0.0.0` bind: the wallet refuses `0.0.0.0` itself.
    assert!(refusal("0.0.0.0:18142").ends_with(QUOTED));
}
