//! Mailbox commit. The confirm PUT stores the entries and the sync tokens together.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::bucket::{Bucket, Meta};
use crate::error::Error;
use crate::key::{self, may_prune};
use crate::manifest::{is_complete, JmapState, Kind, Manifest};
use crate::merge::{merge, Incoming};
use crate::policy::Policy;
use crate::prune::{select_prune, PruneRecord};
use crate::view::{visible_view, RawManifest};

/// One message in a commit. The blob is the raw RFC 5322 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailIn {
    /// Stable message id.
    pub jmap_id: String,
    /// Flags.
    pub flags: Vec<String>,
    /// UTC internal date.
    pub internaldate: String,
    /// Raw message bytes.
    pub body: Vec<u8>,
}

/// Ack returned only after the confirm bytes compare equal.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct CommitAck {
    /// Data manifest sequence.
    pub data_seq: u64,
    /// Confirm manifest sequence.
    pub confirm_seq: u64,
    /// Data manifest key.
    pub data_key: String,
    /// Confirm manifest key.
    pub confirm_key: String,
    /// True when the previous view had a fork.
    pub fork: bool,
    /// Kind of the data manifest.
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub(crate) struct Gen {
    pub key: String,
    pub seq: u64,
    pub kind: Kind,
    pub written_unix: u64,
    pub confirmed: bool,
}

/// Commit one mailbox under the caller's account lock.
///
/// # Errors
///
/// Returns an error when blob bytes disagree or the confirm object does not read back.
pub fn mailbox(
    bucket: &impl Bucket,
    account: &str,
    mailbox_name: &str,
    incoming: &[MailIn],
    state: &JmapState,
) -> Result<CommitAck, Error> {
    state.check()?;
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::manifest_prefix(&prefix, account, mailbox_name))?;
    let Classified { raws, sizes, gens } = classify(bucket, &prefix, &listed)?;
    let view = visible_view(account, mailbox_name, &raws, &sizes)?;

    let changes = stage_blobs(bucket, &prefix, incoming)?;
    let mut prev = empty_prev(account, mailbox_name, &view);
    prev.entries.clone_from(&view.entries);
    prev.uidnext = view.uidnext.max(1);
    let mut data = merge(&prev, &changes)?;
    data.v = 1;
    data.account = account.to_string();
    data.mailbox = mailbox_name.to_string();
    data.uidvalidity = 1;
    data.parent = view.seq;
    data.seq = next_seq(highest_seq(&listed))?;
    if compact_due(&gens, bucket.now(), &bucket.policy()) {
        data.kind = Kind::Snapshot;
        data.jmap_state = Some(state.clone());
    } else {
        data.kind = Kind::Delta;
        data.jmap_state = None;
    }
    data.check_shape(Some((account, mailbox_name)))?;
    head_again(bucket, &prefix, &data)?;

    let data_key = put_manifest(bucket, &data)?;
    let confirm = stamp(&data, state)?;
    confirm.check_shape(Some((account, mailbox_name)))?;
    let confirm_key = put_manifest(bucket, &confirm)?;
    let _ = put_pointer(
        bucket,
        &prefix,
        account,
        mailbox_name,
        &confirm_key,
        confirm.seq,
    );

    if data.kind == Kind::Snapshot || prune_interval_due(bucket, &prefix, account, mailbox_name)? {
        prune(bucket, account, mailbox_name)?;
    }

    Ok(CommitAck {
        data_seq: data.seq,
        confirm_seq: confirm.seq,
        data_key,
        confirm_key,
        fork: view.fork,
        kind: data.kind,
    })
}

/// Delete old mail manifests and write the admin object.
///
/// # Errors
///
/// Returns invalid when a delete key is not a mail manifest.
pub fn prune(bucket: &impl Bucket, account: &str, mailbox_name: &str) -> Result<u64, Error> {
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::manifest_prefix(&prefix, account, mailbox_name))?;
    let Classified { raws, gens, .. } = classify(bucket, &prefix, &listed)?;
    let Some(snapshot) = newest_snapshot(&gens) else {
        write_admin(bucket, &prefix, account, mailbox_name, 0)?;
        return Ok(0);
    };
    let mut ids_by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for raw in &raws {
        if let Ok(manifest) = Manifest::parse(&raw.body) {
            ids_by_key.insert(
                raw.key.clone(),
                manifest
                    .entries
                    .iter()
                    .map(|entry| entry.jmap_id.clone())
                    .collect(),
            );
        }
    }
    let retained_ids = ids_by_key
        .get(&snapshot.key)
        .map(|ids| ids.iter().cloned().collect::<BTreeSet<_>>())
        .unwrap_or_default();
    let records = listed
        .iter()
        .filter_map(|meta| {
            let parsed = key::parse_manifest_key(&meta.key)?;
            let jmap_ids = ids_by_key.get(&meta.key)?.clone();
            Some(PruneRecord {
                key: meta.key.clone(),
                seq: parsed.seq,
                written_unix: meta.written_unix,
                jmap_ids,
            })
        })
        .collect::<Vec<_>>();
    let selected = select_prune(
        &records,
        snapshot.seq,
        &retained_ids,
        bucket.now(),
        bucket.policy().retention_secs,
    )?;
    let mut deleted = 0_u64;
    for key in selected {
        if !may_prune(&key) {
            return Err(Error::invalid("refuse delete"));
        }
        bucket.delete_manifest(&key)?;
        deleted += 1;
    }
    write_admin(bucket, &prefix, account, mailbox_name, deleted)?;
    Ok(deleted)
}

pub(crate) fn next_seq(highest: u64) -> Result<u64, Error> {
    if highest == 0 {
        return Ok(1);
    }
    highest
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq overflow"))
}

pub(crate) fn highest_seq(listed: &[Meta]) -> u64 {
    listed
        .iter()
        .filter_map(|meta| key::parse_manifest_key(&meta.key).map(|parsed| parsed.seq))
        .max()
        .unwrap_or(0)
}

pub(crate) fn compact_due(gens: &[Gen], now: u64, policy: &Policy) -> bool {
    let Some(snapshot) = newest_snapshot(gens) else {
        return true;
    };
    let commits_after = gens
        .iter()
        .filter(|gen| gen.confirmed && gen.kind != Kind::Confirm && gen.seq > snapshot.seq)
        .count() as u64;
    if commits_after >= policy.compact_every_commits {
        return true;
    }
    now.saturating_sub(snapshot.written_unix) >= policy.compact_every_secs
}

pub(crate) fn newest_snapshot(gens: &[Gen]) -> Option<&Gen> {
    gens.iter()
        .filter(|gen| gen.confirmed && gen.kind == Kind::Snapshot)
        .min_by(|left, right| {
            right
                .seq
                .cmp(&left.seq)
                .then_with(|| left.key.cmp(&right.key))
        })
}

pub(crate) fn put_manifest(bucket: &impl Bucket, manifest: &Manifest) -> Result<String, Error> {
    let body = manifest.canonical()?;
    let hash = key::hash16(&body);
    let object_key = key::manifest_key(
        bucket.prefix(),
        &manifest.account,
        &manifest.mailbox,
        manifest.seq,
        &hash,
    );
    put_new(bucket, &object_key, &body)?;
    read_back(bucket, &object_key, &body)?;
    Ok(object_key)
}

pub(crate) fn put_new(bucket: &impl Bucket, key: &str, body: &[u8]) -> Result<(), Error> {
    match bucket.get(key)? {
        Some(old) if old.as_ref() == body => return Ok(()),
        Some(_) => return Err(Error::conflict("manifest body differs")),
        None => {}
    }
    match bucket.put(key, body, false) {
        Ok(()) => Ok(()),
        Err(err) => match bucket.get(key)? {
            Some(got) if got.as_ref() == body => Ok(()),
            Some(_) => Err(Error::conflict("manifest body differs")),
            None => Err(err),
        },
    }
}

pub(crate) fn read_back(bucket: &impl Bucket, key: &str, body: &[u8]) -> Result<(), Error> {
    let got = bucket.get(key)?.ok_or_else(|| Error::missing("manifest"))?;
    if got.as_ref() != body {
        return Err(Error::conflict("manifest get mismatch"));
    }
    Ok(())
}

pub(crate) fn pointer_body(confirm_key: &str, seq: u64) -> Result<Vec<u8>, Error> {
    let mut map = Map::new();
    map.insert("key".to_string(), Value::String(confirm_key.to_string()));
    map.insert("seq".to_string(), Value::from(seq));
    map.insert("uidvalidity".to_string(), Value::from(1));
    map.insert("v".to_string(), Value::from(1));
    serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("pointer"))
}

fn put_pointer(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    confirm_key: &str,
    seq: u64,
) -> Result<(), Error> {
    let key = key::pointer_key(prefix, account, mailbox_name);
    let body = pointer_body(confirm_key, seq)?;
    bucket.put(&key, &body, true)
}

fn stage_blobs(
    bucket: &impl Bucket,
    prefix: &str,
    incoming: &[MailIn],
) -> Result<Vec<Incoming>, Error> {
    let mut changes = Vec::with_capacity(incoming.len());
    for mail in incoming {
        let hash = key::sha256_hex(&mail.body);
        let size = u64::try_from(mail.body.len()).map_err(|_| Error::invalid("blob size"))?;
        let object_key = key::blob_key(prefix, &hash);
        match bucket.head(&object_key)? {
            Some(found) if found != size => return Err(Error::conflict("blob size differs")),
            Some(_) => {}
            None => bucket.put(&object_key, &mail.body, false)?,
        }
        changes.push(Incoming {
            jmap_id: mail.jmap_id.clone(),
            blob: hash,
            flags: mail.flags.clone(),
            internaldate: mail.internaldate.clone(),
            size,
        });
    }
    Ok(changes)
}

fn head_again(bucket: &impl Bucket, prefix: &str, manifest: &Manifest) -> Result<(), Error> {
    for entry in &manifest.entries {
        let found = bucket.head(&key::blob_key(prefix, &entry.blob))?;
        if found != Some(entry.size) {
            return Err(Error::conflict("blob head mismatch"));
        }
    }
    Ok(())
}

fn empty_prev(account: &str, mailbox_name: &str, view: &crate::view::VisibleView) -> Manifest {
    Manifest {
        v: 1,
        seq: view.seq,
        parent: 0,
        kind: Kind::Delta,
        account: account.to_string(),
        mailbox: mailbox_name.to_string(),
        uidvalidity: 1,
        uidnext: 1,
        jmap_state: None,
        entries: Vec::new(),
    }
}

fn stamp(data: &Manifest, state: &JmapState) -> Result<Manifest, Error> {
    Ok(Manifest {
        seq: data
            .seq
            .checked_add(1)
            .ok_or_else(|| Error::invalid("seq overflow"))?,
        parent: data.seq,
        kind: Kind::Confirm,
        jmap_state: Some(state.clone()),
        ..data.clone()
    })
}

struct Classified {
    raws: Vec<RawManifest>,
    sizes: BTreeMap<String, u64>,
    gens: Vec<Gen>,
}

fn classify(bucket: &impl Bucket, prefix: &str, listed: &[Meta]) -> Result<Classified, Error> {
    let mut raws = Vec::new();
    let mut parsed = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        raws.push(RawManifest {
            key: meta.key.clone(),
            body: body.to_vec(),
        });
        if let Ok(manifest) = Manifest::parse(&body) {
            parsed.push((meta.clone(), manifest));
        }
    }
    let mut sizes = BTreeMap::new();
    for (_meta, manifest) in &parsed {
        for entry in &manifest.entries {
            if sizes.contains_key(&entry.blob) {
                continue;
            }
            if let Some(size) = bucket.head(&key::blob_key(prefix, &entry.blob))? {
                sizes.insert(entry.blob.clone(), size);
            }
        }
    }
    let complete: Vec<(Meta, Manifest)> = parsed
        .into_iter()
        .filter(|(_meta, manifest)| is_complete(manifest, &sizes))
        .collect();
    let gens = complete
        .iter()
        .map(|(meta, manifest)| Gen {
            key: meta.key.clone(),
            seq: manifest.seq,
            kind: manifest.kind,
            written_unix: meta.written_unix,
            confirmed: complete.iter().any(|(other_meta, other)| {
                other_meta.key != meta.key && other.parent == manifest.seq
            }),
        })
        .collect();
    Ok(Classified { raws, sizes, gens })
}

#[derive(Deserialize)]
struct AdminBody {
    #[serde(default)]
    last_prune_unix: u64,
    #[serde(default)]
    pruned_total: u64,
}

fn prune_interval_due(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
) -> Result<bool, Error> {
    let key = key::admin_prune_key(prefix, account, mailbox_name);
    let Some(body) = bucket.get(&key)? else {
        return Ok(false);
    };
    let admin = read_admin(&body)?;
    Ok(bucket.now().saturating_sub(admin.last_prune_unix) >= bucket.policy().prune_interval_secs)
}

fn read_admin(body: &[u8]) -> Result<AdminBody, Error> {
    serde_json::from_slice(body).map_err(|_| Error::invalid("admin"))
}

fn write_admin(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    deleted: u64,
) -> Result<(), Error> {
    let key = key::admin_prune_key(prefix, account, mailbox_name);
    let prev = match bucket.get(&key)? {
        Some(body) => read_admin(&body)?,
        None => AdminBody {
            last_prune_unix: 0,
            pruned_total: 0,
        },
    };
    let total = prev.pruned_total.saturating_add(deleted);
    let mut map = Map::new();
    map.insert("last_prune_unix".to_string(), Value::from(bucket.now()));
    map.insert("pruned_total".to_string(), Value::from(total));
    map.insert("v".to_string(), Value::from(1));
    let body = serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("admin"))?;
    bucket.put(&key, &body, true)
}
