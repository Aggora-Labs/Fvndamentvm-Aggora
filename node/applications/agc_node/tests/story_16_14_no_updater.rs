//! Story 16.14 (DW-631): the REAL `agc_node` binary starts no software updater. A config that SETS `update_uris` (an unroutable name) and a
//! check interval of one second changes nothing: the node starts, serves its HTTP route, and no file it writes and nothing it prints
//! names the updater's log targets. The removal is code, not a feature flag, so every profile is covered by the source test in `src/surface.rs`
//! (`story_16_14_no_updater_in_the_nodes_non_test_code`); this test proves the binary the tests were built with.
//!
//! The listening ports are taken from the OS and released just before the node binds them, which is how the repo's scripts choose theirs.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn presets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../common/config/presets")
}

/// Every file under `dir`, contents lossily as text.
fn all_text(dir: &Path, out: &mut String) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "config") {
                continue; // the config names the host on purpose
            }
            all_text(&p, out);
        } else if let Ok(b) = std::fs::read(&p) {
            if p.extension().is_none_or(|x| x != "db" && x != "mdb") && b.len() < 64 * 1024 * 1024 {
                out.push_str(&String::from_utf8_lossy(&b));
            }
        }
    }
}

fn http_get(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    s.write_all(format!("GET {path} HTTP/1.0\r\n\r\n").as_bytes()).ok()?;
    let mut r = String::new();
    s.read_to_string(&mut r).ok()?;
    Some(r)
}

#[test]
fn story_16_14_a_config_naming_an_update_host_starts_no_updater() {
    let bin = env!("CARGO_BIN_EXE_agc_node");
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("node");
    let cfg = base.join("localnet/config/config.toml");
    std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    let mut text = String::new();
    for f in [
        "a_common", "b_peer_seeds", "c_base_node_a", "c_base_node_b_non_mining_allow_methods", "c_base_node_c",
        "d_console_wallet", "f_merge_mining_proxy", "e_validator_node", "h_collectibles", "i_indexer", "j_dan_wallet_daemon",
    ] {
        text.push_str(&std::fs::read_to_string(presets().join(format!("{f}.toml"))).unwrap_or_default());
        text.push('\n');
    }
    assert!(text.contains("check_interval = 300"), "the preset's [auto_update] section moved: this test edits it");
    let text = text.replace(
        "check_interval = 300",
        "check_interval = 1\nupdate_uris = [\"updates.story-16-14.invalid\"]",
    );
    std::fs::write(&cfg, text).unwrap();
    let init = Command::new(bin)
        .args(["-b"]).arg(&base)
        .args(["--network", "localnet", "--init", "--disable-splash-screen"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status()
        .expect("spawn agc_node --init");
    let _ = init; // up.sh also ignores its exit status: `--init` may exit non-zero after writing the identity.
    assert!(base.join("localnet/config/base_node_id.json").exists(), "agc_node --init wrote no identity");

    let (p2p, http) = (free_port(), free_port());
    let out = std::fs::File::create(dir.path().join("stdout.txt")).unwrap();
    let err = out.try_clone().unwrap();
    let mut child = Command::new(bin)
        .args(["-b"]).arg(&base)
        .args(["--network", "localnet", "--disable-splash-screen", "--non-interactive-mode"])
        .args(["-p", "base_node.p2p.transport.type=tcp"])
        .args(["-p", &format!("base_node.p2p.transport.tcp.listener_address=/ip4/127.0.0.1/tcp/{p2p}")])
        .args(["-p", &format!("base_node.p2p.public_addresses=/ip4/127.0.0.1/tcp/{p2p}")])
        .args(["-p", "base_node.p2p.allow_test_addresses=true", "-p", "base_node.use_libtor=false"])
        .args(["-p", &format!("base_node.http_wallet_query_service.port={http}")])
        .args(["-p", "base_node.http_wallet_query_service.listen_ip=127.0.0.1"])
        .stdin(Stdio::null()).stdout(out).stderr(err)
        .spawn()
        .expect("spawn agc_node");

    let deadline = Instant::now() + Duration::from_secs(120);
    let mut served = false;
    while Instant::now() < deadline {
        if let Some(r) = http_get(http, "/get_agc_tip") {
            if (r.starts_with("HTTP/1.0 200") || r.starts_with("HTTP/1.1 200")) && r.contains("health") {
                served = true;
                break;
            }
        }
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    // Long enough for several one-second update checks, had a service been started.
    if served {
        std::thread::sleep(Duration::from_secs(5));
    }
    let _ = child.kill();
    let _ = child.wait();

    let mut logs = String::new();
    all_text(dir.path(), &mut logs);
    assert!(served, "the node did not serve /get_agc_tip with an update host configured; output follows\n{}", { let mut at = logs.len().saturating_sub(4000); while !logs.is_char_boundary(at) { at += 1; } &logs[at..] });
    // The node logs its parsed configuration at start-up, which names the host: that is the setting being READ and ignored, so the host name
    // itself is not a needle. The updater's log targets and its console line are.
    for needle in ["p2p::auto_update", "auto_update::dns", "software_update", "Checking for updates"] {
        assert!(!logs.contains(needle), "the node's output or logs name `{needle}`: an updater is running (Story 16.14, DW-631)");
    }
}
