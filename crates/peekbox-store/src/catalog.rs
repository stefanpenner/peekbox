//! Mailbox list and contact snapshots. They use the same confirm rules as mail.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::bucket::{Bucket, Meta};
use crate::commit::{self, CommitAck, Gen};
use crate::error::Error;
use crate::key::{self, SeqFile};
use crate::manifest::{JmapState, Kind};

/// Mailbox role. Only inbox has a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailboxRole {
    /// The inbox.
    Inbox,
}

/// One mailbox-list row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailboxRow {
    /// Stable id.
    pub id: String,
    /// Display name. It has no slash, star, percent, or ASCII control.
    pub name: String,
    /// Inbox or none.
    pub role: Option<MailboxRole>,
}

/// Visible mailbox list.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct MailboxList {
    /// Tip sequence. Zero when nothing is confirmed.
    pub seq: u64,
    /// True when confirmed snapshots disagree.
    pub fork: bool,
    /// Rows sorted by id.
    pub rows: Vec<MailboxRow>,
}

/// One contact write. `vcf` and `json` are raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactIn {
    /// Stable id.
    pub id: String,
    /// vCard bytes.
    pub vcf: Vec<u8>,
    /// JSON card bytes.
    pub json: Vec<u8>,
}

#[derive(Clone, Debug)]
struct ListDoc {
    seq: u64,
    parent: u64,
    kind: Kind,
    account: String,
    uidvalidity: u32,
    jmap_state: Option<JmapState>,
    rows: Vec<MailboxRow>,
}

#[derive(Clone, Debug)]
struct ContactDoc {
    seq: u64,
    parent: u64,
    kind: Kind,
    account: String,
    jmap_state: Option<JmapState>,
    rows: Vec<ContactRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ContactRow {
    id: String,
    vcf: String,
    json: String,
}

/// Head fields resume needs from any snapshot tree.
#[derive(Clone, Debug)]
pub struct DocHead {
    /// Object key.
    pub key: String,
    /// Sequence.
    pub seq: u64,
    /// Parent sequence.
    pub parent: u64,
    /// Kind.
    pub kind: Kind,
    /// Tokens when the kind carries them.
    pub jmap_state: Option<JmapState>,
    /// False when a named blob is missing.
    pub complete: bool,
}

/// Commit the mailbox list.
///
/// # Errors
///
/// Returns invalid for a bad name, two inboxes, or a failed confirm readback.
pub fn commit_mailbox_list(
    bucket: &impl Bucket,
    account: &str,
    incoming: &[MailboxRow],
    state: &JmapState,
) -> Result<CommitAck, Error> {
    state.check()?;
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::mailbox_list_prefix(&prefix, account))?;
    let docs = load_lists(bucket, &listed)?;
    let current = project_lists(&docs);
    let rows = merge_rows(&current.rows, incoming)?;
    let due = compact_due_docs(&docs, bucket.now(), &bucket.policy());
    let mut data = ListDoc {
        seq: commit::next_seq(highest_file(&listed))?,
        parent: current.seq,
        kind: if due { Kind::Snapshot } else { Kind::Delta },
        account: account.to_string(),
        uidvalidity: 1,
        jmap_state: None,
        rows,
    };
    if due {
        data.jmap_state = Some(state.clone());
    }
    let data_key = put_list(bucket, &prefix, &data)?;
    let mut confirm = data.clone();
    confirm.parent = data.seq;
    confirm.seq = data
        .seq
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq overflow"))?;
    confirm.kind = Kind::Confirm;
    confirm.jmap_state = Some(state.clone());
    let confirm_key = put_list(bucket, &prefix, &confirm)?;
    let pointer = key::mailbox_pointer_key(&prefix, account);
    let _ = bucket.put(
        &pointer,
        &commit::pointer_body(&confirm_key, confirm.seq)?,
        true,
    );
    Ok(CommitAck {
        data_seq: data.seq,
        confirm_seq: confirm.seq,
        data_key,
        confirm_key,
        fork: current.fork,
        kind: data.kind,
    })
}

/// Load the visible mailbox list.
///
/// # Errors
///
/// Returns an io error when a listed object cannot be read.
pub fn load_mailbox_list(bucket: &impl Bucket, account: &str) -> Result<MailboxList, Error> {
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::mailbox_list_prefix(&prefix, account))?;
    let docs = load_lists(bucket, &listed)?;
    Ok(project_lists(&docs))
}

/// Commit contacts.
///
/// # Errors
///
/// Returns invalid for a bad id or hash, or when the confirm readback fails.
pub fn commit_contacts(
    bucket: &impl Bucket,
    account: &str,
    incoming: &[ContactIn],
    state: &JmapState,
) -> Result<CommitAck, Error> {
    state.check()?;
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::contact_snapshot_prefix(&prefix, account))?;
    let docs = load_contacts(bucket, &prefix, account, &listed)?;
    let current = project_contacts(&docs);
    let mut staged = Vec::with_capacity(incoming.len());
    for row in incoming {
        let vcf = store_contact_blob(bucket, &prefix, account, &row.vcf)?;
        let json = store_contact_blob(bucket, &prefix, account, &row.json)?;
        staged.push(ContactRow {
            id: row.id.clone(),
            vcf,
            json,
        });
    }
    let rows = merge_contacts(&current.rows, &staged)?;
    let due = compact_due_contacts(&docs, bucket.now(), &bucket.policy());
    let mut data = ContactDoc {
        seq: commit::next_seq(highest_file(&listed))?,
        parent: current.seq,
        kind: if due { Kind::Snapshot } else { Kind::Delta },
        account: account.to_string(),
        jmap_state: if due { Some(state.clone()) } else { None },
        rows,
    };
    let data_key = put_contact(bucket, &prefix, &data)?;
    let data_seq = data.seq;
    let data_kind = data.kind;
    data.parent = data_seq;
    data.seq = data_seq
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq overflow"))?;
    data.kind = Kind::Confirm;
    data.jmap_state = Some(state.clone());
    let confirm_key = put_contact(bucket, &prefix, &data)?;
    let pointer = key::contact_pointer_key(&prefix, account);
    let _ = bucket.put(
        &pointer,
        &commit::pointer_body(&confirm_key, data.seq)?,
        true,
    );
    Ok(CommitAck {
        data_seq,
        confirm_seq: data.seq,
        data_key,
        confirm_key,
        fork: current.fork,
        kind: data_kind,
    })
}

/// Parse list and contact objects under `prefix` into resume heads.
///
/// # Errors
///
/// Returns an io error when a get fails.
pub fn resume_heads(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
) -> Result<Vec<DocHead>, Error> {
    let mut heads = Vec::new();
    let lists = bucket.list_meta(&key::mailbox_list_prefix(prefix, account))?;
    for meta in &lists {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        if let Ok(doc) = parse_list(&body) {
            heads.push(DocHead {
                key: meta.key.clone(),
                seq: doc.seq,
                parent: doc.parent,
                kind: doc.kind,
                jmap_state: doc.jmap_state,
                complete: true,
            });
        }
    }
    let contacts = bucket.list_meta(&key::contact_snapshot_prefix(prefix, account))?;
    for meta in &contacts {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        if let Ok(doc) = parse_contact(&body) {
            let complete = contact_complete(bucket, prefix, account, &doc)?;
            heads.push(DocHead {
                key: meta.key.clone(),
                seq: doc.seq,
                parent: doc.parent,
                kind: doc.kind,
                jmap_state: doc.jmap_state,
                complete,
            });
        }
    }
    Ok(heads)
}

fn store_contact_blob(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    bytes: &[u8],
) -> Result<String, Error> {
    let hash = key::sha256_hex(bytes);
    let object_key = key::contact_blob_key(prefix, account, &hash);
    match bucket.head(&object_key)? {
        Some(size) if size != bytes.len() as u64 => {
            return Err(Error::conflict("contact blob size"))
        }
        Some(_) => {}
        None => bucket.put(&object_key, bytes, false)?,
    }
    Ok(hash)
}

fn contact_complete(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    doc: &ContactDoc,
) -> Result<bool, Error> {
    for row in &doc.rows {
        if bucket
            .head(&key::contact_blob_key(prefix, account, &row.vcf))?
            .is_none()
            || bucket
                .head(&key::contact_blob_key(prefix, account, &row.json))?
                .is_none()
        {
            return Ok(false);
        }
    }
    Ok(true)
}

struct StoredList {
    key: String,
    doc: ListDoc,
    confirmed: bool,
    written_unix: u64,
}

fn load_lists(bucket: &impl Bucket, listed: &[Meta]) -> Result<Vec<StoredList>, Error> {
    let mut docs = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        let Ok(doc) = parse_list(&body) else {
            continue;
        };
        let Some(file) = file_of(&meta.key) else {
            continue;
        };
        if file.seq != doc.seq || !key::sha256_hex(&body).starts_with(file.hash16) {
            continue;
        }
        docs.push(StoredList {
            key: meta.key.clone(),
            doc,
            confirmed: false,
            written_unix: meta.written_unix,
        });
    }
    let parents: Vec<(String, u64)> = docs
        .iter()
        .map(|doc| (doc.key.clone(), doc.doc.parent))
        .collect();
    for doc in &mut docs {
        doc.confirmed = parents
            .iter()
            .any(|(key, parent)| key != &doc.key && *parent == doc.doc.seq);
    }
    Ok(docs)
}

fn project_lists(docs: &[StoredList]) -> MailboxList {
    let start = docs
        .iter()
        .filter(|doc| doc.confirmed && doc.doc.kind == Kind::Snapshot)
        .min_by(|left, right| {
            right
                .doc
                .seq
                .cmp(&left.doc.seq)
                .then_with(|| left.key.cmp(&right.key))
        });
    let start_seq = start.map_or(0, |doc| doc.doc.seq);
    let confirmed: Vec<&StoredList> = docs
        .iter()
        .filter(|doc| doc.confirmed && doc.doc.seq >= start_seq)
        .collect();
    let mut chain = Vec::new();
    let mut tip_seq = start_seq;
    let mut tip_rows: Vec<MailboxRow> = start.map(|doc| doc.doc.rows.clone()).unwrap_or_default();
    if let Some(start) = start {
        chain.push(start.key.clone());
    }
    let mut fork = false;
    loop {
        let mut kids: Vec<&&StoredList> = confirmed
            .iter()
            .filter(|doc| doc.doc.parent == tip_seq && !chain.iter().any(|key| key == &doc.key))
            .filter(|doc| rows_extend(&tip_rows, &doc.doc.rows))
            .collect();
        kids.sort_by(|left, right| left.key.cmp(&right.key));
        if kids.len() > 1 {
            fork = true;
        }
        let Some(next) = kids.first().copied() else {
            break;
        };
        chain.push(next.key.clone());
        tip_seq = next.doc.seq;
        tip_rows.clone_from(&next.doc.rows);
    }
    if confirmed
        .iter()
        .any(|doc| !chain.iter().any(|key| key == &doc.key))
    {
        fork = true;
    }
    let mut seen_parent = BTreeSet::new();
    for doc in &confirmed {
        if !seen_parent.insert(doc.doc.parent) {
            fork = true;
        }
    }
    let mut ordered = confirmed.clone();
    ordered.sort_by(|left, right| left.key.cmp(&right.key));
    let mut rows = BTreeMap::new();
    for doc in ordered {
        for row in &doc.doc.rows {
            rows.entry(row.id.clone()).or_insert_with(|| row.clone());
        }
    }
    let mut rows: Vec<MailboxRow> = rows.into_values().collect();
    rows.sort_by(|left, right| left.id.cmp(&right.id));
    MailboxList {
        seq: if chain.is_empty() { 0 } else { tip_seq },
        fork,
        rows,
    }
}

fn rows_extend(parent: &[MailboxRow], child: &[MailboxRow]) -> bool {
    parent
        .iter()
        .all(|row| child.iter().any(|other| other.id == row.id))
}

fn merge_rows(prev: &[MailboxRow], incoming: &[MailboxRow]) -> Result<Vec<MailboxRow>, Error> {
    let mut seen = BTreeSet::new();
    let mut inbox = None;
    for row in incoming {
        check_row(row)?;
        if !seen.insert(row.id.clone()) {
            return Err(Error::invalid("duplicate mailbox id"));
        }
        if row.role == Some(MailboxRole::Inbox) {
            if inbox.is_some() {
                return Err(Error::invalid("two inboxes"));
            }
            inbox = Some(row.id.clone());
        }
    }
    let mut map = BTreeMap::new();
    for row in prev {
        map.insert(row.id.clone(), row.clone());
    }
    for row in incoming {
        map.insert(row.id.clone(), row.clone());
    }
    if let Some(inbox_id) = inbox {
        for (id, row) in &mut map {
            if *id != inbox_id {
                row.role = None;
            }
        }
    }
    let rows: Vec<MailboxRow> = map.into_values().collect();
    let inboxes = rows
        .iter()
        .filter(|row| row.role == Some(MailboxRole::Inbox))
        .count();
    if inboxes > 1 {
        return Err(Error::invalid("two inboxes"));
    }
    Ok(rows)
}

fn check_row(row: &MailboxRow) -> Result<(), Error> {
    if !valid_id(&row.id) || !valid_name(&row.name) {
        return Err(Error::invalid("mailbox row"));
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=200).contains(&bytes.len()) && !bytes.contains(&0)
}

fn valid_name(name: &str) -> bool {
    !name
        .bytes()
        .any(|byte| byte < 0x20 || byte == 0x7f || byte == b'/' || byte == b'*' || byte == b'%')
}

struct StoredContact {
    key: String,
    doc: ContactDoc,
    confirmed: bool,
    written_unix: u64,
}

fn load_contacts(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    listed: &[Meta],
) -> Result<Vec<StoredContact>, Error> {
    let mut docs = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        let Ok(doc) = parse_contact(&body) else {
            continue;
        };
        if !contact_complete(bucket, prefix, account, &doc)? {
            continue;
        }
        let Some(file) = file_of(&meta.key) else {
            continue;
        };
        if file.seq != doc.seq || !key::sha256_hex(&body).starts_with(file.hash16) {
            continue;
        }
        docs.push(StoredContact {
            key: meta.key.clone(),
            doc,
            confirmed: false,
            written_unix: meta.written_unix,
        });
    }
    for index in 0..docs.len() {
        let seq = docs[index].doc.seq;
        let key = docs[index].key.clone();
        docs[index].confirmed = docs
            .iter()
            .any(|other| other.key != key && other.doc.parent == seq);
    }
    Ok(docs)
}

struct ContactView {
    seq: u64,
    fork: bool,
    rows: Vec<ContactRow>,
}

fn project_contacts(docs: &[StoredContact]) -> ContactView {
    let start = docs
        .iter()
        .filter(|doc| doc.confirmed && doc.doc.kind == Kind::Snapshot)
        .min_by(|left, right| {
            right
                .doc
                .seq
                .cmp(&left.doc.seq)
                .then_with(|| left.key.cmp(&right.key))
        });
    let start_seq = start.map_or(0, |doc| doc.doc.seq);
    let confirmed: Vec<&StoredContact> = docs
        .iter()
        .filter(|doc| doc.confirmed && doc.doc.seq >= start_seq)
        .collect();
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    let mut tip_seq = start_seq;
    let mut tip_rows = start.map(|doc| doc.doc.rows.clone()).unwrap_or_default();
    if let Some(start) = start {
        seen.insert(start.key.clone());
        chain.push(start.key.clone());
    }
    let mut fork = false;
    loop {
        let mut kids: Vec<&&StoredContact> = confirmed
            .iter()
            .filter(|doc| {
                doc.doc.parent == tip_seq
                    && !chain.iter().any(|key| key == &doc.key)
                    && contacts_extend(&tip_rows, &doc.doc.rows)
            })
            .collect();
        kids.sort_by(|left, right| left.key.cmp(&right.key));
        if kids.len() > 1 {
            fork = true;
        }
        let Some(next) = kids.first().copied() else {
            break;
        };
        if !seen.insert(next.key.clone()) {
            fork = true;
            break;
        }
        chain.push(next.key.clone());
        tip_seq = next.doc.seq;
        tip_rows.clone_from(&next.doc.rows);
    }
    if confirmed
        .iter()
        .any(|doc| !chain.iter().any(|key| key == &doc.key))
    {
        fork = true;
    }
    let mut seen_parent = BTreeSet::new();
    for doc in &confirmed {
        if !seen_parent.insert(doc.doc.parent) {
            fork = true;
        }
    }
    let mut ordered = confirmed.clone();
    ordered.sort_by(|left, right| left.key.cmp(&right.key));
    let mut rows = BTreeMap::new();
    for doc in ordered {
        for row in &doc.doc.rows {
            rows.entry(row.id.clone()).or_insert_with(|| row.clone());
        }
    }
    ContactView {
        seq: if chain.is_empty() { 0 } else { tip_seq },
        fork,
        rows: rows.into_values().collect(),
    }
}

fn contacts_extend(parent: &[ContactRow], child: &[ContactRow]) -> bool {
    parent
        .iter()
        .all(|row| child.iter().any(|other| other.id == row.id))
}

fn merge_contacts(prev: &[ContactRow], incoming: &[ContactRow]) -> Result<Vec<ContactRow>, Error> {
    let mut map = BTreeMap::new();
    for row in prev {
        map.insert(row.id.clone(), row.clone());
    }
    let mut seen = BTreeSet::new();
    for row in incoming {
        if !valid_id(&row.id)
            || !crate::manifest::is_hex64(&row.vcf)
            || !crate::manifest::is_hex64(&row.json)
        {
            return Err(Error::invalid("contact row"));
        }
        if !seen.insert(row.id.clone()) {
            return Err(Error::invalid("duplicate contact id"));
        }
        map.insert(row.id.clone(), row.clone());
    }
    Ok(map.into_values().collect())
}

fn compact_due_docs(docs: &[StoredList], now: u64, policy: &crate::policy::Policy) -> bool {
    let gens = list_gens(docs);
    commit::compact_due(&gens, now, policy)
}

fn list_gens(docs: &[StoredList]) -> Vec<Gen> {
    docs.iter()
        .map(|doc| Gen {
            key: doc.key.clone(),
            seq: doc.doc.seq,
            kind: doc.doc.kind,
            written_unix: doc.written_unix,
            confirmed: doc.confirmed,
        })
        .collect()
}

fn compact_due_contacts(docs: &[StoredContact], now: u64, policy: &crate::policy::Policy) -> bool {
    let gens = docs
        .iter()
        .map(|doc| Gen {
            key: doc.key.clone(),
            seq: doc.doc.seq,
            kind: doc.doc.kind,
            written_unix: doc.written_unix,
            confirmed: doc.confirmed,
        })
        .collect::<Vec<_>>();
    commit::compact_due(&gens, now, policy)
}

fn put_list(bucket: &impl Bucket, prefix: &str, doc: &ListDoc) -> Result<String, Error> {
    check_list(doc)?;
    let body = canon_list(doc)?;
    let hash = key::hash16(&body);
    let key = key::mailbox_snapshot_key(prefix, &doc.account, doc.seq, &hash);
    commit::put_new(bucket, &key, &body)?;
    commit::read_back(bucket, &key, &body)?;
    Ok(key)
}

fn put_contact(bucket: &impl Bucket, prefix: &str, doc: &ContactDoc) -> Result<String, Error> {
    check_contact(doc)?;
    let body = canon_contact(doc)?;
    let hash = key::hash16(&body);
    let key = key::contact_snapshot_key(prefix, &doc.account, doc.seq, &hash);
    commit::put_new(bucket, &key, &body)?;
    commit::read_back(bucket, &key, &body)?;
    Ok(key)
}

fn check_list(doc: &ListDoc) -> Result<(), Error> {
    if doc.uidvalidity != 1 || doc.seq < 1 || (doc.seq == 1 && doc.parent != 0) {
        return Err(Error::invalid("mailbox list header"));
    }
    match doc.kind {
        Kind::Delta if doc.jmap_state.is_some() => return Err(Error::invalid("delta state")),
        Kind::Snapshot | Kind::Confirm => match &doc.jmap_state {
            Some(state) => state.check()?,
            None => return Err(Error::invalid("missing state")),
        },
        Kind::Delta => {}
    }
    let mut prev = String::new();
    let mut inbox = 0;
    for (index, row) in doc.rows.iter().enumerate() {
        check_row(row)?;
        if index > 0 && row.id.as_str() <= prev.as_str() {
            return Err(Error::invalid("mailbox row order"));
        }
        prev.clone_from(&row.id);
        if row.role == Some(MailboxRole::Inbox) {
            inbox += 1;
        }
    }
    if inbox > 1 {
        return Err(Error::invalid("two inboxes"));
    }
    Ok(())
}

fn check_contact(doc: &ContactDoc) -> Result<(), Error> {
    if doc.seq < 1 || (doc.seq == 1 && doc.parent != 0) {
        return Err(Error::invalid("contact header"));
    }
    match doc.kind {
        Kind::Delta if doc.jmap_state.is_some() => return Err(Error::invalid("delta state")),
        Kind::Snapshot | Kind::Confirm => match &doc.jmap_state {
            Some(state) => state.check()?,
            None => return Err(Error::invalid("missing state")),
        },
        Kind::Delta => {}
    }
    let mut prev = String::new();
    for (index, row) in doc.rows.iter().enumerate() {
        if !valid_id(&row.id)
            || !crate::manifest::is_hex64(&row.vcf)
            || !crate::manifest::is_hex64(&row.json)
        {
            return Err(Error::invalid("contact row"));
        }
        if index > 0 && row.id.as_str() <= prev.as_str() {
            return Err(Error::invalid("contact row order"));
        }
        prev.clone_from(&row.id);
    }
    Ok(())
}

fn canon_list(doc: &ListDoc) -> Result<Vec<u8>, Error> {
    let mut map = Map::new();
    map.insert("account".to_string(), Value::String(doc.account.clone()));
    if let Some(state) = &doc.jmap_state {
        map.insert("jmap_state".to_string(), state_value(state));
    }
    map.insert(
        "kind".to_string(),
        Value::String(doc.kind.as_str().to_string()),
    );
    map.insert("parent".to_string(), Value::from(doc.parent));
    map.insert(
        "rows".to_string(),
        Value::Array(doc.rows.iter().map(row_value).collect()),
    );
    map.insert("seq".to_string(), Value::from(doc.seq));
    map.insert("uidvalidity".to_string(), Value::from(doc.uidvalidity));
    map.insert("v".to_string(), Value::from(1));
    serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("mailbox list json"))
}

fn canon_contact(doc: &ContactDoc) -> Result<Vec<u8>, Error> {
    let mut map = Map::new();
    map.insert("account".to_string(), Value::String(doc.account.clone()));
    map.insert(
        "entries".to_string(),
        Value::Array(doc.rows.iter().map(contact_value).collect()),
    );
    if let Some(state) = &doc.jmap_state {
        map.insert("jmap_state".to_string(), state_value(state));
    }
    map.insert(
        "kind".to_string(),
        Value::String(doc.kind.as_str().to_string()),
    );
    map.insert("parent".to_string(), Value::from(doc.parent));
    map.insert("seq".to_string(), Value::from(doc.seq));
    map.insert("v".to_string(), Value::from(1));
    serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("contact json"))
}

fn state_value(state: &JmapState) -> Value {
    let mut map = Map::new();
    map.insert(
        "AddressBook".to_string(),
        Value::String(state.address_book().to_string()),
    );
    map.insert(
        "ContactCard".to_string(),
        Value::String(state.contact_card().to_string()),
    );
    map.insert(
        "Email".to_string(),
        Value::String(state.email().to_string()),
    );
    map.insert(
        "Mailbox".to_string(),
        Value::String(state.mailbox().to_string()),
    );
    Value::Object(map)
}

fn row_value(row: &MailboxRow) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), Value::String(row.id.clone()));
    map.insert("name".to_string(), Value::String(row.name.clone()));
    map.insert(
        "role".to_string(),
        match row.role {
            Some(MailboxRole::Inbox) => Value::String("inbox".to_string()),
            None => Value::Null,
        },
    );
    Value::Object(map)
}

fn contact_value(row: &ContactRow) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), Value::String(row.id.clone()));
    map.insert("json".to_string(), Value::String(row.json.clone()));
    map.insert("vcf".to_string(), Value::String(row.vcf.clone()));
    Value::Object(map)
}

fn parse_list(bytes: &[u8]) -> Result<ListDoc, Error> {
    let raw: RawList =
        serde_json::from_slice(bytes).map_err(|_| Error::invalid("mailbox list json"))?;
    if raw.v != 1 {
        return Err(Error::invalid("mailbox list version"));
    }
    let doc = ListDoc {
        seq: raw.seq,
        parent: raw.parent,
        kind: parse_kind(&raw.kind)?,
        account: raw.account,
        uidvalidity: raw.uidvalidity,
        jmap_state: raw.jmap_state.map(raw_state).transpose()?,
        rows: raw
            .rows
            .into_iter()
            .map(|row| {
                Ok(MailboxRow {
                    id: row.id,
                    name: row.name,
                    role: parse_role(row.role.as_deref())?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?,
    };
    check_list(&doc)?;
    Ok(doc)
}

fn parse_contact(bytes: &[u8]) -> Result<ContactDoc, Error> {
    let raw: RawContact =
        serde_json::from_slice(bytes).map_err(|_| Error::invalid("contact json"))?;
    if raw.v != 1 {
        return Err(Error::invalid("contact version"));
    }
    let doc = ContactDoc {
        seq: raw.seq,
        parent: raw.parent,
        kind: parse_kind(&raw.kind)?,
        account: raw.account,
        jmap_state: raw.jmap_state.map(raw_state).transpose()?,
        rows: raw
            .entries
            .into_iter()
            .map(|row| ContactRow {
                id: row.id,
                vcf: row.vcf,
                json: row.json,
            })
            .collect(),
    };
    check_contact(&doc)?;
    Ok(doc)
}

fn parse_kind(text: &str) -> Result<Kind, Error> {
    match text {
        "delta" => Ok(Kind::Delta),
        "snapshot" => Ok(Kind::Snapshot),
        "confirm" => Ok(Kind::Confirm),
        _ => Err(Error::invalid("kind")),
    }
}

fn parse_role(role: Option<&str>) -> Result<Option<MailboxRole>, Error> {
    match role {
        None => Ok(None),
        Some("inbox") => Ok(Some(MailboxRole::Inbox)),
        Some(_) => Err(Error::invalid("role")),
    }
}

fn raw_state(raw: RawState) -> Result<JmapState, Error> {
    JmapState::new(raw.email, raw.mailbox, raw.contact_card, raw.address_book)
}

fn highest_file(listed: &[Meta]) -> u64 {
    listed
        .iter()
        .filter_map(|meta| file_of(&meta.key).map(|file| file.seq))
        .max()
        .unwrap_or(0)
}

fn file_of(key: &str) -> Option<SeqFile<'_>> {
    key.rsplit('/').next().and_then(key::parse_seq_file)
}

fn json_state<'de, D>(deserializer: D) -> Result<Option<RawState>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Err(serde::de::Error::custom("null jmap_state"));
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawList {
    v: u32,
    seq: u64,
    parent: u64,
    kind: String,
    account: String,
    uidvalidity: u32,
    #[serde(default, deserialize_with = "json_state")]
    jmap_state: Option<RawState>,
    rows: Vec<RawRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRow {
    id: String,
    name: String,
    role: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContact {
    v: u32,
    seq: u64,
    parent: u64,
    kind: String,
    account: String,
    #[serde(default, deserialize_with = "json_state")]
    jmap_state: Option<RawState>,
    entries: Vec<RawContactRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContactRow {
    id: String,
    vcf: String,
    json: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    #[serde(rename = "Email")]
    email: String,
    #[serde(rename = "Mailbox")]
    mailbox: String,
    #[serde(rename = "ContactCard")]
    contact_card: String,
    #[serde(rename = "AddressBook")]
    address_book: String,
}

#[cfg(test)]
mod tests {
    use super::{parse_contact, parse_list};

    #[test]
    fn a_null_jmap_state_on_a_delta_is_invalid() {
        let list = br#"{"account":"acct","jmap_state":null,"kind":"delta","parent":0,"rows":[],"seq":1,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(list).is_err());
        let contacts = br#"{"account":"acct","entries":[],"jmap_state":null,"kind":"delta","parent":0,"seq":1,"v":1}"#;
        assert!(parse_contact(contacts).is_err());
        let list_absent = br#"{"account":"acct","kind":"delta","parent":0,"rows":[],"seq":1,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(list_absent).unwrap().jmap_state.is_none());
        let contact_absent =
            br#"{"account":"acct","entries":[],"kind":"delta","parent":0,"seq":1,"v":1}"#;
        assert!(parse_contact(contact_absent).unwrap().jmap_state.is_none());
    }
}
