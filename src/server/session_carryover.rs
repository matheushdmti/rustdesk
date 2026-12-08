// Keeps reconnecting peers signed in when the Windows service restarts `--server` because the
// console session changed (user switch, sign-out). The recent-session cache that lets a peer
// reconnect without the password lives in the `--server` process, so it is written to the
// service's own config directory, encrypted, just before that process exits on `Data::Close`,
// and read back once when the next `--server` starts. The data outlives the exit by at most
// `MAX_AGE_SECS`, the same window a reconnect gets inside one process.

use base::config::keys;
use hbb_common::{config::Config, log, password_security};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "session_carryover";
const ENC_VERSION: &str = "00";
const MAX_AGE_SECS: u64 = 30;
const MAX_LEN: usize = 64 * 1024;

pub(super) struct CarriedSession {
    pub(super) peer_id: String,
    pub(super) name: String,
    pub(super) session_id: u64,
    pub(super) password: String,
    pub(super) tfa: bool,
}

fn enabled() -> bool {
    Config::get_bool_option(keys::OPTION_ENABLE_KEEP_SESSION_ON_USER_SWITCH)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn encode(sessions: &[CarriedSession], time: u64) -> String {
    let list: Vec<Value> = sessions
        .iter()
        .map(|s| {
            json!({
                "peer_id": s.peer_id,
                "name": s.name,
                "session_id": s.session_id,
                "password": s.password,
                "tfa": s.tfa,
            })
        })
        .collect();
    json!({ "time": time, "sessions": list }).to_string()
}

fn decode(data: &str, now: u64) -> Option<Vec<CarriedSession>> {
    let v: Value = serde_json::from_str(data).ok()?;
    let time = v["time"].as_u64()?;
    if time > now || now - time > MAX_AGE_SECS {
        return None;
    }
    let sessions = v["sessions"]
        .as_array()?
        .iter()
        .filter_map(|s| {
            Some(CarriedSession {
                peer_id: s["peer_id"].as_str()?.to_owned(),
                name: s["name"].as_str()?.to_owned(),
                session_id: s["session_id"].as_u64()?,
                password: s["password"].as_str()?.to_owned(),
                tfa: s["tfa"].as_bool()?,
            })
        })
        .collect();
    Some(sessions)
}

pub(crate) fn save() {
    if !enabled() {
        return;
    }
    let sessions = super::connection::recent_sessions_for_carryover();
    if sessions.is_empty() {
        return;
    }
    let data = encode(&sessions, now_secs());
    let enc = password_security::encrypt_str_or_original(&data, ENC_VERSION, MAX_LEN);
    // `encrypt_str_or_original` hands back the plain text when it cannot encrypt.
    if enc == data || !enc.starts_with(ENC_VERSION) {
        log::error!("Failed to encrypt sessions for carryover, skip saving");
        return;
    }
    match std::fs::write(Config::path(FILE_NAME), enc) {
        Ok(_) => log::info!("Saved {} recent session(s) for carryover", sessions.len()),
        Err(e) => log::error!("Failed to save sessions for carryover: {}", e),
    }
}

pub(crate) fn restore() {
    let path = Config::path(FILE_NAME);
    let Ok(enc) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Err(e) = std::fs::remove_file(&path) {
        log::error!("Failed to remove session carryover file: {}", e);
    }
    if !enabled() {
        return;
    }
    let (data, decrypted, _) = password_security::decrypt_str_or_original(&enc, ENC_VERSION);
    if !decrypted {
        log::error!("Failed to decrypt session carryover file");
        return;
    }
    let Some(sessions) = decode(&data, now_secs()) else {
        log::info!("Session carryover file is expired or invalid, ignored");
        return;
    };
    log::info!("Restored {} recent session(s) from carryover", sessions.len());
    super::connection::restore_carried_sessions(sessions);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CarriedSession {
        CarriedSession {
            peer_id: "123456789".to_owned(),
            name: "tech".to_owned(),
            session_id: 42,
            password: "abc123".to_owned(),
            tfa: true,
        }
    }

    #[test]
    fn round_trip_within_window() {
        let data = encode(&[sample()], 1_000);
        let sessions = decode(&data, 1_000 + MAX_AGE_SECS).unwrap();
        assert_eq!(sessions.len(), 1);
        let s = &sessions[0];
        assert_eq!(s.peer_id, "123456789");
        assert_eq!(s.name, "tech");
        assert_eq!(s.session_id, 42);
        assert_eq!(s.password, "abc123");
        assert!(s.tfa);
    }

    #[test]
    fn expired_or_future_data_is_rejected() {
        let data = encode(&[sample()], 1_000);
        assert!(decode(&data, 1_000 + MAX_AGE_SECS + 1).is_none());
        assert!(decode(&data, 999).is_none());
    }
}
