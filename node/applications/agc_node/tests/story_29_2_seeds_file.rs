//! Story 29.2: the REAL `agc_node` binary reads `seeds.toml` beside its settings, dials what it names, follows a
//! changed file after a restart, refuses a wrong file by name, and the program and the shipped file name no seed.

use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use tari_common_sqlite::{
    DbProfile,
    connection::{DbConnection, DbConnectionUrl},
};
use tari_comms::{
    multiaddr::Multiaddr,
    peer_manager::{
        NodeIdentity,
        Peer,
        PeerFeatures,
        database::{MIGRATIONS, PeerDatabaseSql},
    },
};
use tari_p2p::{PeerSeedsConfig, peer_seeds::SeedPeer};
use tari_utilities::hex::Hex;

const BIN: &str = env!("CARGO_BIN_EXE_agc_node");

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A base path with the preset settings and an identity, as an installed node has them.
fn installed_node(dir: &Path) -> PathBuf {
    let base = dir.join("node");
    let cfg = base.join("localnet/config/config.toml");
    std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    let presets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../common/config/presets");
    let mut text = String::new();
    for f in [
        "a_common",
        "b_peer_seeds",
        "c_base_node_a",
        "c_base_node_b_non_mining_allow_methods",
        "c_base_node_c",
        "d_console_wallet",
        "f_merge_mining_proxy",
        "e_validator_node",
        "h_collectibles",
        "i_indexer",
        "j_dan_wallet_daemon",
    ] {
        text.push_str(&std::fs::read_to_string(presets.join(format!("{f}.toml"))).unwrap());
        text.push('\n');
    }
    std::fs::write(&cfg, text).unwrap();
    // `--init` may exit non-zero after writing the identity; `up.sh` ignores it too.
    let _init = Command::new(BIN)
        .arg("-b")
        .arg(&base)
        .args(["--network", "localnet", "--init", "--disable-splash-screen"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("spawn agc_node --init");
    assert!(
        base.join("localnet/config/base_node_id.json").exists(),
        "agc_node --init wrote no identity"
    );
    base
}

fn random_identity() -> NodeIdentity {
    NodeIdentity::random(
        &mut rand::rng(),
        "/ip4/127.0.0.1/tcp/1".parse().unwrap(),
        PeerFeatures::COMMUNICATION_NODE,
    )
}

/// A first contact that only listens: a public key and a loopback port that shows whether the node calls it.
struct FirstContact {
    entry: String,
    listener: TcpListener,
}

impl FirstContact {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        Self {
            entry: format!("{}::/ip4/127.0.0.1/tcp/{port}", random_identity().public_key().to_hex()),
            listener,
        }
    }

    fn was_called(&self) -> bool {
        match self.listener.accept() {
            Ok(_) => true,
            Err(e) if e.kind() == ErrorKind::WouldBlock => false,
            Err(e) => panic!("accept: {e}"),
        }
    }

    fn peer(&self) -> Peer {
        Peer::from(self.entry.parse::<SeedPeer>().unwrap())
    }
}

/// The node, killed when dropped so a failed assertion leaves none behind.
struct Node(Child);

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(base: &Path, output: &Path) -> (Node, u16) {
    let (p2p, http) = (free_port(), free_port());
    let out = std::fs::File::create(output).unwrap();
    let err = out.try_clone().unwrap();
    let child = Command::new(BIN)
        .arg("-b")
        .arg(base)
        .args([
            "--network",
            "localnet",
            "--disable-splash-screen",
            "--non-interactive-mode",
        ])
        .args(["-p", "base_node.p2p.transport.type=tcp"])
        .args([
            "-p",
            &format!("base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/{p2p}"),
        ])
        .args([
            "-p",
            &format!("base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/{p2p}"),
        ])
        .args([
            "-p",
            "base_node.p2p.allow_test_addresses=true",
            "-p",
            "base_node.use_libtor=false",
        ])
        // The peer pool is refreshed every two minutes by default, and the first contact is called on a refresh.
        .args(["-p", "base_node.p2p.dht.connectivity.update_interval=2"])
        .args(["-p", &format!("base_node.http_wallet_query_service.port={http}")])
        .args(["-p", "base_node.http_wallet_query_service.listen_ip=127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .expect("spawn agc_node");
    (Node(child), http)
}

fn serves(port: u16) -> bool {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut r = String::new();
    s.write_all(b"GET /get_agc_tip HTTP/1.0\r\n\r\n").is_ok() &&
        s.read_to_string(&mut r).is_ok() &&
        r.contains("health")
}

/// Runs the node until it serves and has called `contact`, then stops it.
fn run_until_called(base: &Path, contact: &FirstContact, output: &Path) {
    let (mut node, http) = start(base, output);
    let deadline = Instant::now() + Duration::from_secs(240);
    let (mut served, mut called) = (false, false);
    while !(served && called) {
        served = served || serves(http);
        called = called || contact.was_called();
        let exited = node.0.try_wait().unwrap();
        assert!(
            exited.is_none() && Instant::now() < deadline,
            "served: {served}, called the first contact: {called}, exit: {exited:?}\n{}",
            std::fs::read_to_string(output).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The addresses of the peers the stored peer database marks as seeds. The node must be stopped.
fn stored_seeds(base: &Path) -> Vec<Multiaddr> {
    fn find(dir: &Path) -> Option<PathBuf> {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find_map(|p| {
            if p.is_dir() {
                find(&p)
            } else {
                (p.file_name()? == "peers.db").then_some(p)
            }
        })
    }
    let db = find(base).expect("the node's peers.db");
    let url = DbConnectionUrl::File(db);
    let connection = DbConnection::connect_and_migrate(&url, MIGRATIONS, Some(1), DbProfile::Cache).unwrap();
    let database = PeerDatabaseSql::new(connection, &random_identity().to_peer()).unwrap();
    let mut out: Vec<Multiaddr> = database
        .get_seed_peers()
        .unwrap()
        .iter()
        .flat_map(|p| p.addresses.iter().map(|a| a.address().clone()).collect::<Vec<_>>())
        .collect();
    out.sort();
    out
}

fn addresses(contacts: &[&FirstContact]) -> Vec<Multiaddr> {
    let mut out: Vec<Multiaddr> = contacts
        .iter()
        .flat_map(|c| {
            c.peer()
                .addresses
                .iter()
                .map(|a| a.address().clone())
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort();
    out
}

#[test]
fn story_29_2_the_node_calls_what_seeds_toml_names_and_follows_a_changed_file() {
    let dir = tempfile::tempdir().unwrap();
    let base = installed_node(dir.path());
    let seeds = base.join("localnet/config/seeds.toml");
    let (old, new) = (FirstContact::new(), FirstContact::new());

    std::fs::write(&seeds, format!("peer_seeds = [\"{}\"]\n", old.entry)).unwrap();
    run_until_called(&base, &old, &dir.path().join("first.txt"));
    assert_eq!(stored_seeds(&base), addresses(&[&old]));

    let changed = format!("peer_seeds = [\"{}\"]\n", new.entry);
    std::fs::write(&seeds, &changed).unwrap();
    run_until_called(&base, &new, &dir.path().join("second.txt"));
    assert_eq!(
        stored_seeds(&base),
        addresses(&[&new]),
        "the seed that left the file is still a seed"
    );
    assert_eq!(
        std::fs::read_to_string(&seeds).unwrap(),
        changed,
        "the node wrote the file"
    );
}

#[test]
fn story_29_2_a_malformed_seeds_file_is_refused_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let base = installed_node(dir.path());
    let seeds = base.join("localnet/config/seeds.toml");

    for (text, named) in [
        ("peer_seeds = [", "seeds.toml"),
        ("peer_seed = []\n", "peer_seed"),
        ("peer_seeds = [\"not-a-peer\"]\n", "not-a-peer"),
    ] {
        std::fs::write(&seeds, text).unwrap();
        let output = dir.path().join("refused.txt");
        let (mut node, _) = start(&base, &output);
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = node.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "the node started with {text:?} in seeds.toml"
            );
            std::thread::sleep(Duration::from_millis(200));
        };
        let said = std::fs::read_to_string(&output).unwrap();
        assert_eq!(status.code(), Some(101), "{text:?}: {said}");
        assert!(
            said.contains(seeds.to_str().unwrap()) && said.contains(named),
            "{text:?}: {said}"
        );
    }
}

#[test]
fn story_29_2_the_program_and_the_shipped_file_name_no_seed() {
    let built_in = PeerSeedsConfig::default();
    assert!(built_in.peer_seeds.is_empty() && built_in.dns_seeds.is_empty());
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("deploy/seeds.toml");
    let mut seeds = PeerSeedsConfig::default();
    // `add_from_file` looks beside the settings file it is given.
    agc_node::seeds_file::add_from_file(&mut seeds, &shipped.with_file_name("config.toml")).unwrap();
    assert!(shipped.exists() && seeds.peer_seeds.is_empty());
    assert!(std::fs::read_to_string(shipped).unwrap().contains("peer_seeds = []"));
}
