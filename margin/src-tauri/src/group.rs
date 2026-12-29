//! The device group: the daemons and devices that trust each other. Pairing with any
//! member joins the whole group, because members send each other their copy of the member
//! list and merge what they receive: for each device the newer entry wins, and a removed
//! device stays in the list as revoked, so its removal spreads instead of being undone by
//! a member that had not heard. Only members with full scope may send a list.
//!
//! A device is known by its key, the fingerprint of the certificate it proves it holds
//! when it connects (see `ht2_client::tailnet`).
use base64::Engine;
use ht2_client::{
    protocol::{DeviceKind, Group, Member, PairingCode, Scope},
    tailnet::Identity,
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How long a pairing code works.
const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
const CODE_PREFIX: &str = "ht2-";
/// A pairing code as a link, which an iPhone's camera opens in the app.
pub const PAIR_LINK: &str = "heffatron2000://pair?code=";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// What a pairing code carries: how to reach the daemon that made it, its key, and the
/// one-time secret that lets a new device in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invitation {
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "a")]
    pub address: String,
    #[serde(rename = "k")]
    pub key: String,
    #[serde(rename = "s")]
    pub secret: String,
}

impl Invitation {
    pub fn encode(&self) -> String {
        let body = serde_json::to_vec(self).unwrap_or_default();
        format!(
            "{CODE_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body)
        )
    }

    /// Reads a code, or the link a phone scans for it.
    pub fn decode(code: &str) -> Result<Self, String> {
        let invalid = || "That is not a heffatron2000 pairing code.".to_string();
        let code = code.trim();
        let code = code.strip_prefix(PAIR_LINK).unwrap_or(code);
        let body = code.strip_prefix(CODE_PREFIX).ok_or_else(invalid)?;
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| invalid())?;
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }
}

pub struct Membership {
    path: PathBuf,
    pub identity: Arc<Identity>,
    name: String,
    group: Mutex<Group>,
    /// Secrets of codes not used yet, with the scope each grants and when it was made.
    pending: Mutex<Vec<(String, Scope, Instant)>>,
}

impl Membership {
    /// The group kept in `data_dir`, with this daemon in it as `name`.
    pub fn open(data_dir: &Path, name: &str) -> Result<Self, String> {
        let identity = Identity::load_or_create(data_dir).map_err(|e| e.to_string())?;
        let path = data_dir.join("group.json");
        let group = std::fs::read(&path)
            .ok()
            .and_then(|body| serde_json::from_slice(&body).ok())
            .unwrap_or_default();
        let membership = Self {
            path,
            identity: Arc::new(identity),
            name: name.into(),
            group: Mutex::new(group),
            pending: Mutex::default(),
        };
        membership.update_self(None);
        Ok(membership)
    }

    pub fn key(&self) -> &str {
        &self.identity.fingerprint
    }

    /// Records this daemon in its own list, with where it listens when it does.
    fn update_self(&self, address: Option<String>) {
        let mut group = self.group.lock().unwrap();
        let key = self.key().to_string();
        let current = group
            .members
            .iter()
            .find(|member| member.key == key)
            .cloned();
        let address =
            address.or_else(|| current.as_ref().and_then(|member| member.address.clone()));
        let wanted = Member {
            key: key.clone(),
            name: self.name.clone(),
            kind: DeviceKind::Daemon,
            address,
            scope: Scope::Full,
            revoked: false,
            updated: 0,
        };
        let same = current.as_ref().is_some_and(|member| {
            Member {
                updated: 0,
                ..member.clone()
            } == wanted
        });
        if !same {
            group.members.retain(|member| member.key != key);
            group.members.push(Member {
                updated: now_ms(),
                ..wanted
            });
            self.save(&group);
        }
    }

    /// Where this daemon listens on the tailnet, `HOST:PORT`.
    pub fn set_address(&self, address: String) {
        self.update_self(Some(address));
    }

    pub fn address(&self) -> Option<String> {
        self.member(self.key()).and_then(|member| member.address)
    }

    fn save(&self, group: &Group) {
        let body = serde_json::to_vec_pretty(group).unwrap_or_default();
        if let Err(error) = crate::cli::ipc::write_private(&self.path, &body) {
            eprintln!("ht2 daemon: could not save the device group: {error}");
        }
    }

    pub fn group(&self) -> Group {
        self.group.lock().unwrap().clone()
    }

    pub fn member(&self, key: &str) -> Option<Member> {
        let group = self.group.lock().unwrap();
        group
            .members
            .iter()
            .find(|member| member.key == key)
            .cloned()
    }

    /// What the device with `key` may do here; None when it is not a member.
    pub fn scope_of(&self, key: &str) -> Option<Scope> {
        self.member(key)
            .filter(|member| !member.revoked)
            .map(|member| member.scope)
    }

    /// A one-time code a new device pairs with, granting it `scope`.
    pub fn code(&self, scope: Scope) -> Result<PairingCode, String> {
        let address = self.address().ok_or(
            "This daemon is not on a tailnet, so no other device can reach it. Install Tailscale and run tailscale up; the daemon starts listening within 30 seconds.",
        )?;
        let secret = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|(_, _, made)| made.elapsed() < CODE_LIFETIME);
        pending.push((secret.clone(), scope, Instant::now()));
        Ok(PairingCode {
            code: Invitation {
                name: self.name.clone(),
                address,
                key: self.key().into(),
                secret,
            }
            .encode(),
            expires_in_secs: CODE_LIFETIME.as_secs(),
        })
    }

    /// Uses up a code's secret; answers the scope it grants, or None when it is wrong,
    /// used or expired.
    pub fn redeem(&self, secret: &str) -> Option<Scope> {
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|(_, _, made)| made.elapsed() < CODE_LIFETIME);
        let index = pending.iter().position(|(kept, _, _)| kept == secret)?;
        Some(pending.remove(index).1)
    }

    /// Adds or replaces a member.
    pub fn add(&self, member: Member) {
        let mut group = self.group.lock().unwrap();
        group.members.retain(|kept| kept.key != member.key);
        group.members.push(member);
        self.save(&group);
    }

    /// Merges another member's copy of the group; answers whether anything changed. This
    /// daemon's own entry is its own to change.
    pub fn merge(&self, incoming: Group) -> bool {
        let mut group = self.group.lock().unwrap();
        let mut changed = false;
        for member in incoming.members {
            if member.key == self.identity.fingerprint {
                continue;
            }
            match group.members.iter_mut().find(|kept| kept.key == member.key) {
                Some(kept) if kept.updated >= member.updated => {}
                Some(kept) => {
                    *kept = member;
                    changed = true;
                }
                None => {
                    group.members.push(member);
                    changed = true;
                }
            }
        }
        if incoming.home_updated > group.home_updated {
            group.home = incoming.home;
            group.home_updated = incoming.home_updated;
            changed = true;
        }
        if changed {
            self.save(&group);
        }
        changed
    }

    /// Removes a device from the group, keeping it as revoked.
    pub fn revoke(&self, key: &str) -> Result<Member, String> {
        if key == self.key() {
            return Err("A daemon cannot remove itself; unpair it from another device.".into());
        }
        let mut group = self.group.lock().unwrap();
        let member = group
            .members
            .iter_mut()
            .find(|member| member.key == key && !member.revoked)
            .ok_or("No device in the group has that key.")?;
        member.revoked = true;
        member.updated = now_ms();
        let removed = member.clone();
        if group.home.as_deref() == Some(key) {
            group.home = None;
            group.home_updated = now_ms();
        }
        self.save(&group);
        Ok(removed)
    }

    pub fn set_home(&self, key: &str) -> Result<(), String> {
        let mut group = self.group.lock().unwrap();
        let daemon = group.members.iter().any(|member| {
            member.key == key && !member.revoked && member.kind == DeviceKind::Daemon
        });
        if !daemon {
            return Err("Only a daemon in the group can be its home.".into());
        }
        group.home = Some(key.into());
        group.home_updated = now_ms();
        self.save(&group);
        Ok(())
    }

    /// The other daemons to send the group to.
    pub fn peers(&self) -> Vec<Member> {
        let group = self.group.lock().unwrap();
        group
            .members
            .iter()
            .filter(|member| {
                member.key != self.identity.fingerprint
                    && !member.revoked
                    && member.kind == DeviceKind::Daemon
                    && member.address.is_some()
            })
            .cloned()
            .collect()
    }
}

/// This computer's tailnet IP and MagicDNS name, from the Tailscale it runs; None when
/// Tailscale is not installed, not running or signed out.
pub fn tailnet_self() -> Option<(String, Option<String>)> {
    // A daemon started at login has a bare PATH, without /usr/local/bin or Homebrew's.
    let candidates = [
        "tailscale",
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        r"C:\Program Files\Tailscale\tailscale.exe",
    ];
    let status = candidates.iter().find_map(|program| {
        let output = Command::new(program)
            .args(["status", "--json"])
            // Run from outside a terminal, the Mac app's binary tries to open the app
            // instead of answering, and still succeeds.
            .env("TAILSCALE_BE_CLI", "1")
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        serde_json::from_slice::<serde_json::Value>(&output.stdout).ok()
    })?;
    if status["BackendState"] != "Running" {
        return None;
    }
    let me = &status["Self"];
    let ip = me["TailscaleIPs"]
        .as_array()?
        .iter()
        .filter_map(|ip| ip.as_str())
        .find(|ip| !ip.contains(':'))?
        .to_string();
    let name = me["DNSName"]
        .as_str()
        .map(|name| name.trim_end_matches('.').to_string())
        .filter(|name| !name.is_empty());
    Some((ip, name))
}
