// The log configuration a node writes to disk at its first start is the one compiled in from `log4rs_sample.yml`. This loads that file as the node
// does and reads what reaches disk (DW-2276).
use std::fs;

use log::{Level, Log, Record};
use tari_comms::protocol::rpc::SESSION_LINE_LEVEL;

const SHIPPED: &str = include_str!("../log4rs_sample.yml");

#[test]
fn the_shipped_log_file_keeps_no_line_for_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().to_str().unwrap().replace('\\', "/");
    let config_file = dir.path().join("log4rs.yml");
    fs::write(&config_file, SHIPPED.replace("{{log_dir}}", &base)).unwrap();
    let logger = log4rs::Logger::new(log4rs::config::load_config_file(&config_file, Default::default()).unwrap());

    let say = |target: &str, level: Level, text: &str| {
        logger.log(&Record::builder().target(target).level(level).args(format_args!("{text}")).build());
    };
    say("comms::rpc::server", SESSION_LINE_LEVEL, "a-session-line");
    // The lines for a session this node opens, as when it passes a payment on.
    say("comms::rpc::client", Level::Debug, "a-session-line");
    say("comms::connection_manager::peer_connection", Level::Debug, "a-session-line");
    say("comms::rpc::server", Level::Info, "an-info-line");
    // The other `comms` targets stay at debug: the eclipse runbook reads lines of theirs.
    say("comms::dht::connectivity", Level::Debug, "a-line-of-another-target");
    logger.flush();

    let logs = dir.path().join("log").join("base_node");
    let written: Vec<(String, String)> = fs::read_dir(&logs)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.file_name().unwrap().to_string_lossy().into_owned(), fs::read_to_string(&path).unwrap()))
        .collect();
    let holding = |text: &str| written.iter().filter(|(_, body)| body.contains(text)).map(|(name, _)| name.as_str()).collect::<Vec<_>>();

    assert_eq!(holding("an-info-line"), ["network.log"]);
    assert_eq!(holding("a-line-of-another-target"), ["network.log"]);
    assert!(holding("a-session-line").is_empty(), "a session line was written to {:?}", holding("a-session-line"));
}
