// Copyright 2020. The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use log::*;
use serde::{Serialize, de::DeserializeOwned};
use tari_common::{
    configuration::bootstrap::prompt,
    exit_codes::{ExitCode, ExitError},
};
use tari_comms::{
    NodeIdentity,
    multiaddr::{Multiaddr, Protocol},
    peer_manager::PeerFeatures,
    tor::TorIdentity,
};
use tari_p2p::TransportType;
use tari_utilities::{Hidden, hex::Hex};

pub const LOG_TARGET: &str = "minotari_application";

const REQUIRED_IDENTITY_PERMS: u32 = 0o100600;

/// Loads the node identity, or creates a new one if create_id is true
///
/// ## Parameters
/// - `identity_file` - Reference to file path
/// - `public_address` - Network address of the base node
/// - `create_id` - Only applies if the identity_file does not exist or is malformed. If true, a new identity will be
///   created, otherwise the user will be prompted to create a new ID
/// - `peer_features` - Enables features of the base node
///
/// # Return
/// A NodeIdentity wrapped in an atomic reference counter on success, the exit code indicating the reason on failure
pub fn setup_node_identity<P: AsRef<Path>>(
    identity_file: P,
    public_addresses: Vec<Multiaddr>,
    create_id: bool,
    peer_features: PeerFeatures,
    transport_type: TransportType,
) -> Result<Arc<NodeIdentity>, ExitError> {
    match load_node_identity(&identity_file, transport_type) {
        Ok(mut id) => {
            id.set_peer_features(peer_features);
            // Filter addresses based on transport type
            let filtered_addresses = filter_addresses_for_transport(public_addresses, transport_type);
            // What the operator configured replaces what the file holds: an address that was once configured would
            // otherwise be advertised for ever (upstream Tari #8414). With none configured, the file's stand.
            if !filtered_addresses.is_empty() {
                debug!(target: LOG_TARGET, "Public addresses as configured: {filtered_addresses:?}");
                id.set_public_addresses(filtered_addresses);
            }
            Ok(Arc::new(id))
        },
        Err(IdentityError::InvalidPermissions) => Err(invalid_permissions_error(identity_file.as_ref())),
        // Story 12.25 (D-217 section 3): the ONLY case in which a new identity is created is "there is no file". A
        // file that exists and will not load (corrupt, unreadable, a symlink, not a file) is a start-up error that
        // leaves the file exactly as it is. Tari #8164 backs the file up and regenerates; the fork REFUSES instead.
        Err(IdentityError::NotFound) => {
            if !create_id {
                let prompt = prompt("Node identity does not exist.\nWould you like to create one (Y/n)?");
                if !prompt {
                    error!(
                        target: LOG_TARGET,
                        "Node identity not found. You can update the configuration file to point to a valid node \
                         identity file, or re-run the node and create a new one."
                    );
                    return Err(ExitError::new(
                        ExitCode::ConfigError,
                        "Node identity information not found. You can update the configuration file to point to a \
                         valid node identity file, or re-run the node to create a new one"
                            .to_string(),
                    ));
                };
            }
            debug!(target: LOG_TARGET, "Existing node id not found. Creating new ID");

            let filtered_addresses = filter_addresses_for_transport(public_addresses, transport_type);
            match create_new_node_identity(&identity_file, filtered_addresses, peer_features) {
                Ok(id) => {
                    info!(
                        target: LOG_TARGET,
                        "New node identity [{}] with public key {} has been created at {}.",
                        id.node_id(),
                        id.public_key(),
                        identity_file.as_ref().to_str().unwrap_or("?"),
                    );
                    Ok(Arc::new(id))
                },
                Err(e) => {
                    error!(target: LOG_TARGET, "Could not create new node id. {e}.");
                    Err(ExitError::new(
                        ExitCode::ConfigError,
                        format!("Could not create new node id. {e}."),
                    ))
                },
            }
        },
        Err(e) => {
            let path = identity_file.as_ref().to_string_lossy();
            error!(
                target: LOG_TARGET,
                "Node identity file {path} exists but could not be loaded: {e}. The file has been left untouched."
            );
            Err(ExitError::new(
                ExitCode::ConfigError,
                format!(
                    "Node identity file {path} exists but could not be loaded: {e}. The file has been left \
                     untouched and no new identity was created. Restore the file from a backup, or move it aside \
                     yourself if you really want a new node identity (a new identity loses this node's id)."
                ),
            ))
        },
    }
}

/// Tries to construct a node identity by loading the secret key and other metadata from disk and calculating the
/// missing fields from that information.
///
/// ## Parameters
/// `path` - Reference to a path
///
/// ## Returns
/// Result containing a NodeIdentity on success, string indicates the reason on failure
fn load_node_identity<P: AsRef<Path>>(path: P, transport_type: TransportType) -> Result<NodeIdentity, IdentityError> {
    check_identity_file(&path)?;

    let id_str = read_identity_file(path.as_ref())?;
    let id = json5::from_str::<NodeIdentity>(id_str.reveal())?;

    // The file holds the public key and the node id next to the secret key, and nothing that reads it checks that
    // they belong together. A file where they do not is refused like any other file that will not load: it is left
    // untouched, so that no key is lost.
    let derived = NodeIdentity::new(id.secret_key().clone(), vec![], id.features());
    if id.public_key() != derived.public_key() {
        return Err(IdentityError::PublicKeyMismatch);
    }
    if id.node_id() != derived.node_id() {
        return Err(IdentityError::NodeIdMismatch);
    }

    let addresses_before = id.public_addresses();
    let signature_is_valid = id.identity_signature_read().as_ref().is_some_and(|signature| {
        signature
            .verify(id.public_key(), id.features(), &id.public_addresses())
            .is_ok()
    });
    if !signature_is_valid {
        if id.is_signed() {
            warn!(
                target: LOG_TARGET,
                "Node identity file '{}' has an invalid signature; it is signed again with the same secret key",
                path.as_ref().display()
            );
        }
        // Peers reject an identity with a bad signature, so the file is signed again (the key does not change)
        id.sign();
    }

    let id = if transport_type == TransportType::Tcp {
        let current_addresses = id.public_addresses();
        debug!(
            target: LOG_TARGET,
            "Filtering addresses for TCP transport. Current addresses: {:?}",
            current_addresses
        );
        // For TCP transport remove all onion addresses
        let filtered_addresses: Vec<Multiaddr> = current_addresses
            .into_iter()
            .filter(|addr| !addr.iter().any(|p| matches!(p, Protocol::Onion3(_))))
            .collect();
        debug!(
            target: LOG_TARGET,
            "After filtering for TCP transport, {} addresses remain: {:?}",
            filtered_addresses.len(),
            filtered_addresses
        );
        id.set_public_addresses(filtered_addresses);
        id
    } else {
        id
    };

    debug!(
        target: LOG_TARGET,
        "Node ID loaded with public key {} and Node id {}",
        id.public_key().to_hex(),
        id.node_id().to_hex()
    );
    // Story 12.25: a load rewrites the file only when the load CHANGED something (a new signature, or the TCP
    // filter dropped an address). Re-saving on every load turned every start into a write, and a write that could be
    // interrupted.
    if !signature_is_valid || id.public_addresses() != addresses_before {
        save_as_json(&path, &id)?;
    }
    Ok(id)
}

/// Filter addresses based on transport type
fn filter_addresses_for_transport(addresses: Vec<Multiaddr>, transport_type: TransportType) -> Vec<Multiaddr> {
    if transport_type == TransportType::Tcp {
        // Filter out onion addresses for TCP transport
        let filtered: Vec<Multiaddr> = addresses
            .into_iter()
            .filter(|addr| !addr.iter().any(|p| matches!(p, Protocol::Onion3(_))))
            .collect();
        debug!(
            target: LOG_TARGET,
            "Filtered addresses for TCP transport: {:?}",
            filtered
        );
        filtered
    } else {
        debug!(
            target: LOG_TARGET,
            "No filtering for {:?} transport, keeping all {} addresses",
            transport_type,
            addresses.len()
        );
        addresses
    }
}

/// Create a new node id and save it to disk
///
/// ## Parameters
/// `path` - Reference to path to save the file
/// `public_addr` - Network address of the base node
/// `peer_features` - The features enabled for the base node
///
/// ## Returns
/// Result containing the node identity, string will indicate reason on error
fn create_new_node_identity<P: AsRef<Path>>(
    path: P,
    public_addresses: Vec<Multiaddr>,
    features: PeerFeatures,
) -> Result<NodeIdentity, IdentityError> {
    let node_identity = NodeIdentity::random_multiple_addresses(&mut rand::rng(), public_addresses, features);
    save_new_as_json(&path, &node_identity)?;
    Ok(node_identity)
}

/// Loads the node identity from json at the given path
///
/// ## Parameters
/// `path` - Path to file from which to load the node identity
///
/// ## Returns
/// Result containing an object on success, string will indicate reason on error
pub fn load_from_json<P: AsRef<Path>, T: DeserializeOwned>(path: P) -> Result<Option<T>, IdentityError> {
    // `symlink_metadata`: a dangling symlink is "there", and is refused by `check_identity_file`.
    if matches!(fs::symlink_metadata(path.as_ref()), Err(e) if e.kind() == io::ErrorKind::NotFound) {
        return Ok(None);
    }

    match check_identity_file(&path) {
        Ok(()) => {},
        // It disappeared between the probe and the check: still "no file".
        Err(IdentityError::NotFound) => return Ok(None),
        Err(e) => return Err(e),
    }

    let contents = match read_identity_file(path.as_ref()) {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let object = json5::from_str(contents.reveal())?;
    Ok(Some(object))
}

/// Attempts to load the TorIdentity from the JSON file at the given path.
///
/// ## Parameters
/// `path` - Path to the `TorIdentity` JSON file
///
/// ## Returns
/// The deserialized `TorIdentity` struct. Returns an Ok(None) if the path does not exist,
pub fn load_tor_identity<P: AsRef<Path>>(path: P) -> Result<Option<TorIdentity>, IdentityError> {
    load_from_json(path)
}

/// Saves the identity as json at a given path with 0600 file permissions (UNIX-only), replacing any file there.
///
/// The write is atomic (Story 12.25): a temp file in the same directory is created `create_new` at 0600, written,
/// fsynced and renamed over the target, and the directory is fsynced. A crash at any step leaves the old file or the
/// new file whole, never a truncated one. A symlink at `path` is refused.
///
/// ## Parameters
/// `path` - Path to save the file
/// `object` - Data to be saved
///
/// ## Returns
/// Result to check if successful or not, string will indicate reason on error
pub fn save_as_json<P: AsRef<Path>, T: Serialize>(path: P, object: &T) -> Result<(), IdentityError> {
    write_json(path.as_ref(), object, true)
}

/// As `save_as_json`, but fails with `AlreadyExists` instead of replacing a file that is already there. Used to
/// create a first identity, so that two starts racing never overwrite each other's key.
fn save_new_as_json<P: AsRef<Path>, T: Serialize>(path: P, object: &T) -> Result<(), IdentityError> {
    write_json(path.as_ref(), object, false)
}

fn write_json<T: Serialize>(path: &Path, object: &T, overwrite: bool) -> Result<(), IdentityError> {
    // A symlink (even a dangling one) or a directory at the path is refused, never followed or replaced.
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(IdentityError::Symlink),
        Ok(m) if !m.is_file() => return Err(IdentityError::NotFile),
        Ok(_) => {},
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.into()),
    }
    // The text holds the secret key: both buffers are wiped when dropped
    let json = Hidden::hide(json5::to_string(object)?);
    if let Some(p) = path.parent() &&
        !p.as_os_str().is_empty() &&
        !p.exists()
    {
        fs::create_dir_all(p)?;
    }
    let json_with_comment = Hidden::hide(format!(
        "// This file is generated by the Minotari base node. Any changes will be overwritten.\n{}",
        json.reveal()
    ));
    write_identity_file(path, json_with_comment.reveal().as_bytes(), overwrite)?;
    Ok(())
}

/// The steps of an atomic write, in order. In tests a step can be made to fail (a simulated crash).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteStep {
    TempCreated,
    HalfWritten,
    Written,
    Synced,
    Renamed,
}

#[cfg(not(test))]
#[inline(always)]
fn checkpoint(_step: WriteStep) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
thread_local! {
    static FAIL_AT: std::cell::Cell<Option<WriteStep>> = const { std::cell::Cell::new(None) };
    static CRASHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // A file to plant at a step: simulates another process creating the identity mid-write.
    static PLANT_AT: std::cell::RefCell<Option<(WriteStep, PathBuf)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn checkpoint(step: WriteStep) -> io::Result<()> {
    if let Some((at, file)) = PLANT_AT.with(|p| p.borrow().clone()) &&
        at == step
    {
        fs::write(file, "planted by another process")?;
    }
    if FAIL_AT.with(|f| f.get()) == Some(step) {
        CRASHED.with(|c| c.set(true));
        return Err(io::Error::other(format!("simulated crash after {step:?}")));
    }
    Ok(())
}

/// A name for the temp file: same directory (so the rename is atomic), hidden, unique per process and call.
fn temp_path_for(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "identity".to_string());
    path.with_file_name(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Writes the identity file atomically. On unix the temp file is created with mode 0600 (`create_new`, `O_NOFOLLOW`),
/// so there is never a window during which the identity is readable by other users, and the target is replaced by a
/// rename, so there is never a window in which it is truncated.
#[cfg(target_family = "unix")]
fn write_identity_file(path: &Path, contents: &[u8], overwrite: bool) -> io::Result<()> {
    use std::{
        io::Write,
        os::unix::fs::{OpenOptionsExt, PermissionsExt},
    };
    if !overwrite && fs::symlink_metadata(path).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    // `mode()` and `chmod` only take the permission bits, so mask off the file type bits.
    let mode = REQUIRED_IDENTITY_PERMS & 0o7777;
    let tmp = temp_path_for(path);

    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)?;
        checkpoint(WriteStep::TempCreated)?;
        // `mode()` is masked by the umask; make it exactly 0600, while the file is still empty.
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        let (first, second) = contents.split_at(contents.len() / 2);
        file.write_all(first)?;
        checkpoint(WriteStep::HalfWritten)?;
        file.write_all(second)?;
        checkpoint(WriteStep::Written)?;
        file.sync_all()?;
        checkpoint(WriteStep::Synced)?;
        drop(file);
        // The COMMIT POINT: once the rename (or hard link) succeeded the new identity is in place, so everything after
        // it is best-effort and cannot turn the save into a reported failure.
        if overwrite {
            fs::rename(&tmp, path)?;
        } else {
            // `hard_link` fails with `AlreadyExists` rather than replacing a file that appeared meanwhile.
            fs::hard_link(&tmp, path)?;
            if let Err(e) = fs::remove_file(&tmp).and_then(|()| checkpoint(WriteStep::Renamed)) {
                debug!(target: LOG_TARGET, "Could not remove the identity temp file after creating it: {e}");
            }
        }
        if overwrite && let Err(e) = checkpoint(WriteStep::Renamed) {
            debug!(target: LOG_TARGET, "Post-commit step failed (ignored): {e}");
        }
        let synced = match path.parent() {
            Some(dir) => {
                let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
                fs::File::open(dir).and_then(|d| d.sync_all())
            },
            None => Ok(()),
        };
        if let Err(e) = synced {
            debug!(target: LOG_TARGET, "Could not fsync the identity directory after the commit (ignored): {e}");
        }
        Ok(())
    })();

    if result.is_err() {
        // A real crash would leave the temp file; a failure that we survive does not.
        #[cfg(test)]
        let crashed = CRASHED.with(|c| c.replace(false));
        #[cfg(not(test))]
        let crashed = false;
        if !crashed {
            let _unused = fs::remove_file(&tmp);
        }
    }
    result
}

#[cfg(target_family = "windows")]
fn write_identity_file(path: &Path, contents: &[u8], overwrite: bool) -> io::Result<()> {
    use std::io::Write;
    let tmp = temp_path_for(path);
    let result = (|| {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        if overwrite {
            fs::rename(&tmp, path)
        } else {
            fs::hard_link(&tmp, path)?;
            fs::remove_file(&tmp)
        }
    })();
    if result.is_err() {
        let _unused = fs::remove_file(&tmp);
    }
    result
}

/// Reads the identity file without following a symlink at the final component (closes the gap between
/// `check_identity_file` and the open).
fn read_identity_file(path: &Path) -> io::Result<Hidden<String>> {
    #[cfg(target_family = "unix")]
    {
        use std::{io::Read, os::unix::fs::OpenOptionsExt};
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        let mut s = String::new();
        file.read_to_string(&mut s)?;
        Ok(Hidden::hide(s))
    }
    #[cfg(not(target_family = "unix"))]
    {
        fs::read_to_string(path).map(Hidden::hide)
    }
}

/// Check that the given path exists, is a regular file (not a symlink) and has the correct file permissions (mac/linux
/// only)
fn check_identity_file<P: AsRef<Path>>(path: P) -> Result<(), IdentityError> {
    let metadata = match fs::symlink_metadata(path.as_ref()) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(IdentityError::NotFound),
        Err(e) => return Err(e.into()),
    };

    if metadata.file_type().is_symlink() {
        return Err(IdentityError::Symlink);
    }

    if !metadata.is_file() {
        return Err(IdentityError::NotFile);
    }

    if !has_permissions(&path, REQUIRED_IDENTITY_PERMS)? {
        return Err(IdentityError::InvalidPermissions);
    }
    Ok(())
}

/// The error for an identity file whose permissions are not 0600. It never advises deleting the file (that would
/// destroy the node's key and id).
fn invalid_permissions_error(path: &Path) -> ExitError {
    ExitError::new(
        ExitCode::ConfigError,
        format!(
            "{path} has incorrect permissions. You can update the identity file with the correct permissions using \
             'chmod 600 {path}'. The file has been left untouched.",
            path = path.to_string_lossy()
        ),
    )
}

#[cfg(target_family = "unix")]
fn has_permissions<P: AsRef<Path>>(path: P, perms: u32) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::symlink_metadata(path)?;
    Ok(metadata.permissions().mode() == perms)
}

#[cfg(target_family = "windows")]
fn has_permissions<P: AsRef<Path>>(_: P, _: u32) -> io::Result<bool> {
    Ok(true)
}

/// No variant carries file contents: a parse error from `json5` quotes the text it choked on, which for an identity
/// file can be the secret key (Tari #8115), so only a position is kept.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("Identity file has invalid permissions")]
    InvalidPermissions,
    #[error("Identity file was not found")]
    NotFound,
    #[error("Path is not a file")]
    NotFile,
    #[error("Identity path is a symbolic link, which is refused")]
    Symlink,
    #[error("Malformed identity file at line {line}, column {column}")]
    Malformed { line: usize, column: usize },
    #[error("The public key in the identity file does not match its secret key")]
    PublicKeyMismatch,
    #[error("The node id in the identity file does not match its secret key")]
    NodeIdMismatch,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<json5::Error> for IdentityError {
    fn from(err: json5::Error) -> Self {
        match err {
            json5::Error::Message {
                location: Some(loc), ..
            } => IdentityError::Malformed {
                line: loc.line,
                column: loc.column,
            },
            json5::Error::Message { location: None, .. } => IdentityError::Malformed { line: 0, column: 0 },
        }
    }
}

#[cfg(all(test, target_family = "unix"))]
mod test {
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        sync::Mutex,
    };

    use tari_comms::types::CommsSecretKey;
    use tari_utilities::ByteArray;

    use super::*;

    /// An identity file as the UNMODIFIED tree wrote it (Story 12.25 golden; generated by `save_as_json` before this
    /// story changed it): secret key `[7u8; 32]`, signed.
    const GOLDEN: &str = r#"// This file is generated by the Minotari base node. Any changes will be overwritten.
{"node_id":"5993472a233a25f28d4ccab094","public_key":"aaf82404e5f7bfa7352ce093e4aabe82435385d64aa870090a56d1aa36169800","features":"MESSAGE_PROPAGATION | DHT_STORE_FORWARD","secret_key":"0707070707070707070707070707070707070707070707070707070707070707","public_addresses":["\/ip4\/10.1.2.3\/tcp\/18189"],"identity_signature":{"version":0,"signature":{"public_nonce":"ce467dcba2e07385b60f5629b984abbf53f20d44be52ea9dce51d10e7b5dee39","signature":"ac9a6b0b473ef1dbae33a0691c3f950383b719adfda141ec4a1bcd3d7cbe3c05"},"updated_at":"2026-10-29T19:19:48.826057258Z"}}"#;
    const GOLDEN_PK: &str = "aaf82404e5f7bfa7352ce093e4aabe82435385d64aa870090a56d1aa36169800";
    const GOLDEN_NODE_ID: &str = "5993472a233a25f28d4ccab094";
    const GOLDEN_SECRET_HEX: &str = "0707070707070707070707070707070707070707070707070707070707070707";

    /// A fresh, empty directory per test name.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("identity_management_test_{}_{name}", std::process::id()));
        let _unused = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn temp_path(name: &str) -> PathBuf {
        temp_dir(name).join("identity.json")
    }

    fn write_0600(path: &Path, contents: &str) {
        fs::write(path, contents).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn setup(path: &Path, create_id: bool) -> Result<Arc<NodeIdentity>, ExitError> {
        setup_node_identity(path, vec![], create_id, PeerFeatures::COMMUNICATION_NODE, TransportType::Tcp)
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn story_27_2_configured_public_addresses_replace_those_in_the_identity_file() {
        let path = temp_path("story_27_2_addresses");
        write_0600(&path, GOLDEN);
        let in_file = setup(&path, false).unwrap().public_addresses();
        let configured: Multiaddr = "/ip4/10.9.9.9/tcp/18189".parse().unwrap();
        assert!(!in_file.contains(&configured));

        let id = setup_node_identity(
            &path,
            vec![configured.clone()],
            false,
            PeerFeatures::COMMUNICATION_NODE,
            TransportType::Tcp,
        )
        .unwrap();

        assert_eq!(id.public_addresses(), vec![configured]);
        let signature = id.identity_signature_read().clone().unwrap();
        assert!(
            signature
                .verify(id.public_key(), id.features(), &id.public_addresses())
                .is_ok()
        );
        // An empty list changes nothing
        assert_eq!(setup(&path, false).unwrap().public_addresses(), in_file);
    }

    #[test]
    fn story_27_2_an_address_configured_twice_does_not_keep_an_old_one() {
        let path = temp_path("story_27_2_repeated_address");
        write_0600(&path, GOLDEN);
        let (first, second): (Multiaddr, Multiaddr) = (
            "/ip4/10.9.9.9/tcp/18189".parse().unwrap(),
            "/ip4/10.8.8.8/tcp/18189".parse().unwrap(),
        );
        let id = setup(&path, false).unwrap();
        id.set_public_addresses(vec![first.clone(), second]);

        id.set_public_addresses(vec![first.clone(), first.clone()]);

        assert_eq!(id.public_addresses(), vec![first]);
    }

    #[test]
    fn it_creates_the_identity_file_with_the_required_permissions() {
        let path = temp_path("create");

        save_as_json(&path, &"identity").unwrap();

        assert!(has_permissions(&path, REQUIRED_IDENTITY_PERMS).unwrap());
        check_identity_file(&path).unwrap();
    }

    #[test]
    fn it_tightens_the_permissions_of_an_existing_file_before_writing() {
        let path = temp_path("existing");
        fs::write(&path, b"old contents").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        save_as_json(&path, &"identity").unwrap();

        assert!(has_permissions(&path, REQUIRED_IDENTITY_PERMS).unwrap());
        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.ends_with("\"identity\""), "unexpected contents: {contents}");
    }

    // ---- golden (zero bytes by construction) ----

    #[test]
    fn identity_golden_file_from_the_unmodified_tree_loads_unchanged() {
        let path = temp_path("golden");
        write_0600(&path, GOLDEN);

        let inode = std::os::unix::fs::MetadataExt::ino(&fs::metadata(&path).unwrap());

        let id = setup(&path, false).unwrap();

        assert_eq!(id.public_key().to_hex(), GOLDEN_PK);
        assert_eq!(id.node_id().to_hex(), GOLDEN_NODE_ID);
        assert_eq!(id.secret_key().as_bytes(), &[7u8; 32]);
        // Not even rewritten (a rewrite is a rename, which changes the inode).
        assert_eq!(std::os::unix::fs::MetadataExt::ino(&fs::metadata(&path).unwrap()), inode);
        // A signed file that needed no change is not rewritten: byte-identical.
        assert_eq!(fs::read_to_string(&path).unwrap(), GOLDEN);
        assert_eq!(files_in(path.parent().unwrap()), vec!["identity.json"]);
    }

    #[test]
    fn identity_golden_file_without_a_signature_is_migrated_with_the_same_identity() {
        let path = temp_path("golden_unsigned");
        let cut = GOLDEN.find(",\"identity_signature\"").unwrap();
        write_0600(&path, &format!("{}}}", &GOLDEN[..cut]));

        let id = setup(&path, false).unwrap();
        assert_eq!(id.public_key().to_hex(), GOLDEN_PK);
        assert_eq!(id.node_id().to_hex(), GOLDEN_NODE_ID);

        // The signature migration is the one reason a load writes, and it keeps the identity.
        let migrated = fs::read_to_string(&path).unwrap();
        assert!(migrated.contains("identity_signature"), "not migrated: {migrated}");
        assert!(has_permissions(&path, REQUIRED_IDENTITY_PERMS).unwrap());
        let again = setup(&path, false).unwrap();
        assert_eq!(again.node_id().to_hex(), GOLDEN_NODE_ID);
        assert_eq!(fs::read_to_string(&path).unwrap(), migrated);
    }

    // ---- refuse a failed load, create only when absent ----

    #[test]
    fn identity_corrupt_file_refuses_start_and_is_not_overwritten() {
        // `create_id = true` is the non-interactive path, the one that used to regenerate silently.
        for create_id in [true, false] {
            for corrupt in [
                "",
                "{",
                "not json at all",
                &GOLDEN[..GOLDEN.len() / 2],
                &GOLDEN.replace("aaf82404", "zzzzzzzz"),
            ] {
                let path = temp_path("corrupt");
                write_0600(&path, corrupt);

                let err = setup(&path, create_id).unwrap_err();

                assert!(matches!(err.exit_code, ExitCode::ConfigError));
                assert_eq!(fs::read_to_string(&path).unwrap(), corrupt, "file must be untouched");
                assert_eq!(files_in(path.parent().unwrap()), vec!["identity.json"], "no backup, no temp");
            }
        }
    }

    #[test]
    fn story_20_29_a_public_key_or_node_id_that_is_not_the_secret_keys_refuses_start() {
        let other = NodeIdentity::random(&mut rand::rng(), Multiaddr::empty(), PeerFeatures::COMMUNICATION_NODE);
        for (stored, replacement) in [
            (GOLDEN_PK, other.public_key().to_hex()),
            (GOLDEN_NODE_ID, other.node_id().to_hex()),
        ] {
            let path = temp_path("story_20_29_mismatch");
            let tampered = GOLDEN.replace(stored, &replacement);
            write_0600(&path, &tampered);

            let err = setup(&path, true).unwrap_err();

            assert!(matches!(err.exit_code, ExitCode::ConfigError));
            assert_eq!(fs::read_to_string(&path).unwrap(), tampered, "file must be untouched");
        }
    }

    #[test]
    fn story_20_29_a_stored_signature_that_does_not_verify_is_replaced() {
        let path = temp_path("story_20_29_signature");
        // The signature in the file was made for another address
        write_0600(&path, &GOLDEN.replace("10.1.2.3", "10.1.2.4"));

        let id = setup(&path, false).unwrap();

        assert_eq!(id.public_key().to_hex(), GOLDEN_PK);
        let signature = id.identity_signature_read().clone().unwrap();
        signature
            .verify(id.public_key(), id.features(), &id.public_addresses())
            .unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("ac9a6b0b473ef1db"));
    }

    #[test]
    fn identity_wrong_permissions_refuse_start_without_touching_the_file() {
        let path = temp_path("perms");
        write_0600(&path, GOLDEN);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        let err = setup(&path, true).unwrap_err();

        let details = err.details.unwrap();
        assert!(details.contains("chmod 600"), "{details}");
        assert!(!details.to_lowercase().contains("delete"), "{details}");
        assert_eq!(fs::read_to_string(&path).unwrap(), GOLDEN);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o644);
    }

    #[test]
    fn identity_missing_file_is_created_at_0600() {
        let path = temp_path("missing");

        let id = setup(&path, true).unwrap();

        assert!(has_permissions(&path, REQUIRED_IDENTITY_PERMS).unwrap());
        assert_eq!(files_in(path.parent().unwrap()), vec!["identity.json"]);
        let reloaded = setup(&path, false).unwrap();
        assert_eq!(reloaded.node_id(), id.node_id());
        assert_eq!(reloaded.public_key(), id.public_key());
    }

    #[test]
    fn identity_creating_never_replaces_a_file_that_appeared_meanwhile() {
        let path = temp_path("create_race");
        write_0600(&path, GOLDEN);

        let err = create_new_node_identity(&path, vec![], PeerFeatures::COMMUNICATION_NODE).unwrap_err();

        assert!(matches!(err, IdentityError::Io(e) if e.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read_to_string(&path).unwrap(), GOLDEN);
        assert_eq!(files_in(path.parent().unwrap()), vec!["identity.json"]);
    }

    // ---- atomic writes ----

    const STEPS: [WriteStep; 5] = [
        WriteStep::TempCreated,
        WriteStep::HalfWritten,
        WriteStep::Written,
        WriteStep::Synced,
        WriteStep::Renamed,
    ];

    fn fail_at(step: WriteStep, f: impl FnOnce()) {
        FAIL_AT.with(|c| c.set(Some(step)));
        f();
        FAIL_AT.with(|c| c.set(None));
        CRASHED.with(|c| c.set(false));
    }

    #[test]
    fn identity_interrupted_save_leaves_the_old_or_the_new_file_whole() {
        for step in STEPS {
            // Overwriting an existing file.
            let path = temp_path("crash_overwrite");
            write_0600(&path, GOLDEN);
            let new = "// new\n\"a considerably longer replacement identity document, longer than the old one\"";
            fail_at(step, || {
                // Before the commit point a failure is reported; after it the save succeeded.
                assert_eq!(save_as_json(&path, &new).is_err(), step != WriteStep::Renamed, "{step:?}");
            });
            let now = fs::read_to_string(&path).unwrap();
            if step == WriteStep::Renamed {
                assert!(now.ends_with(new_json(&new).as_str()), "{step:?}: {now}");
            } else {
                assert_eq!(now, GOLDEN, "{step:?}: old file must be intact");
            }

            // Creating a file that did not exist: absent, or whole.
            let path = temp_path("crash_create");
            fail_at(step, || {
                assert_eq!(save_as_json(&path, &new).is_err(), step != WriteStep::Renamed, "{step:?}");
            });
            match fs::read_to_string(&path) {
                Ok(now) => {
                    assert_eq!(step, WriteStep::Renamed);
                    assert!(now.ends_with(new_json(&new).as_str()), "{now}");
                },
                Err(e) => assert_eq!(e.kind(), io::ErrorKind::NotFound, "{step:?}"),
            }
        }
    }

    fn new_json(v: &&str) -> String {
        json5::to_string(v).unwrap()
    }

    #[test]
    fn identity_temp_file_is_0600_from_its_first_byte() {
        let path = temp_path("temp_mode");
        // The crash right after creation leaves the (empty) temp file behind, as a real crash would.
        struct RestoreUmask(libc::mode_t);
        impl Drop for RestoreUmask {
            fn drop(&mut self) {
                unsafe { libc::umask(self.0) };
            }
        }
        let guard = RestoreUmask(unsafe { libc::umask(0o000) });
        fail_at(WriteStep::TempCreated, || {
            assert!(save_as_json(&path, &"identity").is_err());
        });
        drop(guard);
        let leftovers: Vec<_> = files_in(path.parent().unwrap());
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
        let tmp = path.parent().unwrap().join(&leftovers[0]);
        assert_eq!(fs::metadata(&tmp).unwrap().len(), 0);
        // With a umask of 0 only the explicit mode can have kept the group and world bits off.
        assert_eq!(fs::metadata(&tmp).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn identity_a_failed_save_that_survives_removes_its_temp_file() {
        let dir = temp_dir("no_stale_temp");
        // A non-empty directory in place of the target makes the rename fail AFTER the temp file was written and
        // synced, with no simulated crash, so only the cleanup can remove the temp file.
        let target = dir.join("identity.json");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("inner"), "x").unwrap();
        assert!(write_identity_file(&target, b"contents", true).is_err());
        assert_eq!(files_in(&dir), vec!["identity.json"]);
    }

    #[test]
    fn identity_create_commit_never_replaces_a_file_planted_after_the_precheck() {
        let path = temp_path("plant_after_precheck");
        PLANT_AT.with(|p| *p.borrow_mut() = Some((WriteStep::Synced, path.clone())));
        let res = write_identity_file(&path, b"mine", false);
        PLANT_AT.with(|p| *p.borrow_mut() = None);
        assert!(matches!(res, Err(e) if e.kind() == io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read_to_string(&path).unwrap(), "planted by another process");
        assert_eq!(files_in(path.parent().unwrap()), vec!["identity.json"]);
    }

    #[test]
    fn identity_read_does_not_follow_a_symlink_swapped_in_after_the_check() {
        let dir = temp_dir("read_nofollow");
        let real = dir.join("real.json");
        write_0600(&real, GOLDEN);
        let link = dir.join("identity.json");
        symlink(&real, &link).unwrap();
        assert!(read_identity_file(&link).is_err());
        assert_eq!(read_identity_file(&real).unwrap().reveal(), GOLDEN);
    }

    // ---- symlinks ----

    #[test]
    fn identity_symlink_is_refused_everywhere() {
        let dir = temp_dir("symlink");
        let real = dir.join("real.json");
        write_0600(&real, GOLDEN);
        let link = dir.join("identity.json");
        symlink(&real, &link).unwrap();

        // load
        assert!(matches!(check_identity_file(&link), Err(IdentityError::Symlink)));
        assert!(matches!(load_node_identity(&link, TransportType::Tcp), Err(IdentityError::Symlink)));
        assert!(matches!(
            load_from_json::<_, TorIdentity>(&link),
            Err(IdentityError::Symlink)
        ));
        // start-up: refused, even when it may create
        let err = setup(&link, true).unwrap_err();
        assert!(matches!(err.exit_code, ExitCode::ConfigError));
        // save: refused, and the target of the link is untouched
        assert!(matches!(save_as_json(&link, &"x"), Err(IdentityError::Symlink)));
        assert!(matches!(
            create_new_node_identity(&link, vec![], PeerFeatures::COMMUNICATION_NODE),
            Err(IdentityError::Symlink)
        ));
        assert_eq!(fs::read_to_string(&real).unwrap(), GOLDEN);
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    }

    #[test]
    fn identity_dangling_symlink_is_refused_not_treated_as_absent() {
        let dir = temp_dir("dangling");
        let link = dir.join("identity.json");
        symlink(dir.join("nowhere.json"), &link).unwrap();

        assert!(matches!(check_identity_file(&link), Err(IdentityError::Symlink)));
        assert!(setup(&link, true).is_err());
        assert!(matches!(load_from_json::<_, TorIdentity>(&link), Err(IdentityError::Symlink)));
        assert!(!dir.join("nowhere.json").exists(), "the link must not have been followed to create a file");
    }

    // ---- the key is never in a log, error or Debug ----

    struct CaptureLogger;
    static CAPTURED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    impl log::Log for CaptureLogger {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            CAPTURED.lock().unwrap().push(format!("{}", record.args()));
        }

        fn flush(&self) {}
    }

    #[test]
    fn identity_secret_key_is_in_no_log_error_or_debug_output() {
        let _unused = log::set_logger(&CaptureLogger);
        log::set_max_level(log::LevelFilter::Trace);
        let mut seen: Vec<String> = Vec::new();

        // Every error a bad file can produce, built from files that CONTAIN the key.
        let bad = [
            format!("{{\"secret_key\":\"{GOLDEN_SECRET_HEX}\",\"broken_json\":"),
            format!("{{\"secret_key\":\"{GOLDEN_SECRET_HEX}\"}}"),
            format!("{{\"node_id\":\"{GOLDEN_SECRET_HEX}\",\"secret_key\":7}}"),
            GOLDEN.replace("MESSAGE_PROPAGATION", GOLDEN_SECRET_HEX),
            GOLDEN.replace("10.1.2.3", &format!("{GOLDEN_SECRET_HEX}")),
        ];
        for (n, content) in bad.iter().enumerate() {
            let path = temp_path(&format!("leak{n}"));
            write_0600(&path, content);
            let e = load_node_identity(&path, TransportType::Tcp).unwrap_err();
            seen.push(format!("{e}"));
            seen.push(format!("{e:?}"));
            let e = load_from_json::<_, TorIdentity>(&path).unwrap_err();
            seen.push(format!("{e}"));
            seen.push(format!("{e:?}"));
            let e = setup(&path, true).unwrap_err();
            seen.push(format!("{e:?}"));
            seen.push(e.details.unwrap_or_default());
        }
        // The good paths: load, Debug, Display of the identity itself.
        let path = temp_path("leak_good");
        write_0600(&path, GOLDEN);
        let id = setup(&path, false).unwrap();
        seen.push(format!("{id:?}"));
        seen.push(format!("{id}"));
        let sk = CommsSecretKey::from_canonical_bytes(&[7u8; 32]).unwrap();
        let _ = sk;
        // Every other IdentityError.
        for e in [
            IdentityError::InvalidPermissions,
            IdentityError::NotFound,
            IdentityError::NotFile,
            IdentityError::Symlink,
            IdentityError::Malformed { line: 1, column: 2 },
        ] {
            seen.push(format!("{e} {e:?}"));
        }
        seen.extend(CAPTURED.lock().unwrap().iter().cloned());

        for line in &seen {
            assert!(!line.contains(GOLDEN_SECRET_HEX), "secret key leaked: {line}");
        }
        assert!(seen.iter().any(|l| l.contains("Malformed identity file at line")));
        assert!(format!("{id:?}").contains("<secret>"));
    }

    #[test]
    fn malformed_identity_does_not_leak_secret_key() {
        let path = temp_path("malformed_leak");
        let secret_key_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let malformed_content = format!("// Comment line 1\n{{\"secret_key\":\"{secret_key_hex}\",\"broken_json\":");
        write_0600(&path, &malformed_content);

        let err = load_node_identity(&path, TransportType::Tcp).unwrap_err();
        let err_display = err.to_string();
        assert!(!err_display.contains(secret_key_hex), "{err_display}");
        assert!(err_display.contains("Malformed identity file at line"), "{err_display}");

        let tor_err = load_from_json::<_, TorIdentity>(&path).unwrap_err().to_string();
        assert!(!tor_err.contains(secret_key_hex), "{tor_err}");
        assert!(tor_err.contains("Malformed identity file at line"), "{tor_err}");
    }

    #[test]
    fn load_from_json_checks_permissions_and_handles_missing_file() {
        let path = temp_path("perm_check");

        assert!(load_from_json::<_, TorIdentity>(&path).unwrap().is_none());
        assert!(load_tor_identity(&path).unwrap().is_none());

        fs::write(&path, b"{}").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            load_from_json::<_, TorIdentity>(&path),
            Err(IdentityError::InvalidPermissions)
        ));
        assert!(matches!(load_tor_identity(&path), Err(IdentityError::InvalidPermissions)));

        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(
            load_from_json::<_, TorIdentity>(&path),
            Err(IdentityError::Malformed { .. })
        ));
    }

    #[test]
    fn identity_tcp_load_drops_onion_addresses_and_rewrites_the_file() {
        let sk = CommsSecretKey::from_canonical_bytes(&[9u8; 32]).unwrap();
        let onion: Multiaddr = format!("/onion3/{}:18141", "a".repeat(56)).parse().unwrap();
        let ip: Multiaddr = "/ip4/10.1.2.3/tcp/18189".parse().unwrap();
        let original = NodeIdentity::new(sk, vec![ip.clone(), onion.clone()], PeerFeatures::COMMUNICATION_NODE);
        assert!(original.is_signed());
        let path = temp_path("tcp_onion");
        save_as_json(&path, &original).unwrap();
        let before = fs::read_to_string(&path).unwrap();
        assert!(before.contains("onion3"));

        let id = load_node_identity(&path, TransportType::Tcp).unwrap();

        assert_eq!(id.public_addresses(), vec![ip]);
        assert_eq!(id.node_id(), original.node_id());
        assert_eq!(id.public_key(), original.public_key());
        let after = fs::read_to_string(&path).unwrap();
        assert!(!after.contains("onion3"), "file must be rewritten without the onion address: {after}");
        assert!(has_permissions(&path, REQUIRED_IDENTITY_PERMS).unwrap());
        let reloaded = load_node_identity(&path, TransportType::Tcp).unwrap();
        assert_eq!(reloaded.node_id(), original.node_id());
    }

    #[test]
    fn identity_load_from_json_of_a_vanished_file_is_none() {
        let path = temp_path("vanished");
        assert!(load_from_json::<_, TorIdentity>(&path).unwrap().is_none());
        // The race itself: the check and the read both map "gone" to None.
        assert!(matches!(check_identity_file(&path), Err(IdentityError::NotFound)));
        assert_eq!(read_identity_file(&path).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
