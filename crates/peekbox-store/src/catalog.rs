//! Mailbox list and contact snapshots. They use the same confirm rules as mail.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::bucket::{Bucket, Meta};
use crate::commit::{self, CommitAck, Gen};
use crate::error::Error;
use crate::key::{self, SeqFile};
use crate::manifest::{
    json_state, state_value, valid_jmap_id, JmapState, Kind, Manifest, RawState,
};
use crate::view::{self, Link};

/// Mailbox role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailboxRole {
    /// The inbox.
    Inbox,
    /// The archive.
    Archive,
    /// The drafts box.
    Drafts,
    /// The sent box.
    Sent,
    /// The junk box.
    Junk,
    /// The trash box.
    Trash,
}

impl MailboxRole {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Archive => "archive",
            Self::Drafts => "drafts",
            Self::Sent => "sent",
            Self::Junk => "junk",
            Self::Trash => "trash",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "inbox" => Some(Self::Inbox),
            "archive" => Some(Self::Archive),
            "drafts" => Some(Self::Drafts),
            "sent" => Some(Self::Sent),
            "junk" => Some(Self::Junk),
            "trash" => Some(Self::Trash),
            _ => None,
        }
    }
}

/// One mailbox-list row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailboxRow {
    /// Stable id.
    pub id: String,
    /// Display name. It has no slash, star, percent, or ASCII control.
    pub name: String,
    /// Role, or none.
    pub role: Option<MailboxRole>,
    /// Parent mailbox id. Null means no parent.
    pub parent: Option<String>,
}

/// One listed document the parser rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedDoc {
    /// Object key.
    pub key: String,
    /// `list` or `contact`.
    pub kind: String,
    /// Short reason. This is not the object body.
    pub reason: String,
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
    /// Listed documents that failed to parse.
    pub rejected: Vec<RejectedDoc>,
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
    let (docs, _) = load_lists(bucket, account, &listed)?;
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
    let (docs, mut rejected) = load_lists(bucket, account, &listed)?;
    let contacts = bucket.list_meta(&key::contact_snapshot_prefix(&prefix, account))?;
    rejected.extend(rejected_docs(bucket, &contacts, "contact", parse_contact)?);
    let mut list = project_lists(&docs);
    list.rejected = rejected;
    Ok(list)
}

fn rejected_docs<T>(
    bucket: &impl Bucket,
    listed: &[Meta],
    kind: &str,
    parse: fn(&[u8]) -> Result<T, Error>,
) -> Result<Vec<RejectedDoc>, Error> {
    let mut rejected = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        if let Err(err) = parse(&body) {
            rejected.push(RejectedDoc {
                key: meta.key.clone(),
                kind: kind.to_string(),
                reason: err.detail().to_string(),
            });
        }
    }
    Ok(rejected)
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
            if !body_matches_key(&meta.key, &body, doc.seq, account, &doc.account) {
                continue;
            }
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
            if !body_matches_key(&meta.key, &body, doc.seq, account, &doc.account) {
                continue;
            }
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
    let size = u64::try_from(bytes.len()).map_err(|_| Error::invalid("blob size"))?;
    commit::head_then_put(bucket, &object_key, bytes, size, "contact blob size")?;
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

fn mark_confirmed<T>(
    docs: &mut [T],
    key: impl Fn(&T) -> &str,
    seq: impl Fn(&T) -> u64,
    parent: impl Fn(&T) -> u64,
    set: impl Fn(&mut T, bool),
) {
    let mut kids: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (index, doc) in docs.iter().enumerate() {
        kids.entry(parent(doc)).or_default().push(index);
    }
    let flags: Vec<bool> = docs
        .iter()
        .map(|doc| {
            kids.get(&seq(doc))
                .is_some_and(|group| group.iter().any(|kid| key(&docs[*kid]) != key(doc)))
        })
        .collect();
    for (doc, flag) in docs.iter_mut().zip(flags) {
        set(doc, flag);
    }
}

fn load_lists(
    bucket: &impl Bucket,
    account: &str,
    listed: &[Meta],
) -> Result<(Vec<StoredList>, Vec<RejectedDoc>), Error> {
    let mut docs = Vec::new();
    let mut rejected = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        let doc = match parse_list(&body) {
            Ok(doc) => doc,
            Err(err) => {
                rejected.push(RejectedDoc {
                    key: meta.key.clone(),
                    kind: "list".to_string(),
                    reason: err.detail().to_string(),
                });
                continue;
            }
        };
        if !body_matches_key(&meta.key, &body, doc.seq, account, &doc.account) {
            continue;
        }
        docs.push(StoredList {
            key: meta.key.clone(),
            doc,
            confirmed: false,
            written_unix: meta.written_unix,
        });
    }
    mark_confirmed(
        &mut docs,
        |doc| doc.key.as_str(),
        |doc| doc.doc.seq,
        |doc| doc.doc.parent,
        |doc, flag| doc.confirmed = flag,
    );
    Ok((docs, rejected))
}

fn project_lists(docs: &[StoredList]) -> MailboxList {
    let view = project(docs.iter().map(list_node), |row| row.id.as_str());
    MailboxList {
        seq: view.seq,
        fork: view.fork,
        rows: view.rows,
        rejected: Vec::new(),
    }
}

fn list_node(doc: &StoredList) -> Node<'_, MailboxRow> {
    Node {
        key: doc.key.as_str(),
        seq: doc.doc.seq,
        parent: doc.doc.parent,
        kind: doc.doc.kind,
        confirmed: doc.confirmed,
        rows: doc.doc.rows.as_slice(),
    }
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
            if *id != inbox_id && row.role == Some(MailboxRole::Inbox) {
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
    if !valid_jmap_id(&row.id) || !valid_name(&row.name) {
        return Err(Error::invalid("mailbox row"));
    }
    if let Some(parent) = &row.parent {
        if !valid_jmap_id(parent) {
            return Err(Error::invalid("parent"));
        }
    }
    Ok(())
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
        if !body_matches_key(&meta.key, &body, doc.seq, account, &doc.account) {
            continue;
        }
        docs.push(StoredContact {
            key: meta.key.clone(),
            doc,
            confirmed: false,
            written_unix: meta.written_unix,
        });
    }
    mark_confirmed(
        &mut docs,
        |doc| doc.key.as_str(),
        |doc| doc.doc.seq,
        |doc| doc.doc.parent,
        |doc, flag| doc.confirmed = flag,
    );
    Ok(docs)
}

struct ContactView {
    seq: u64,
    fork: bool,
    rows: Vec<ContactRow>,
}

fn project_contacts(docs: &[StoredContact]) -> ContactView {
    let view = project(docs.iter().map(contact_node), |row| row.id.as_str());
    ContactView {
        seq: view.seq,
        fork: view.fork,
        rows: view.rows,
    }
}

fn contact_node(doc: &StoredContact) -> Node<'_, ContactRow> {
    Node {
        key: doc.key.as_str(),
        seq: doc.doc.seq,
        parent: doc.doc.parent,
        kind: doc.doc.kind,
        confirmed: doc.confirmed,
        rows: doc.doc.rows.as_slice(),
    }
}

struct Node<'a, T> {
    key: &'a str,
    seq: u64,
    parent: u64,
    kind: Kind,
    confirmed: bool,
    rows: &'a [T],
}

struct Projected<T> {
    seq: u64,
    fork: bool,
    rows: Vec<T>,
}

struct Walk {
    tip_seq: u64,
    chain: Vec<usize>,
    losing_roots: Vec<usize>,
    fork: bool,
}

fn project<'a, T: Clone + 'a>(
    nodes: impl Iterator<Item = Node<'a, T>>,
    id_of: impl Fn(&T) -> &str,
) -> Projected<T> {
    // A document with no child is not visible. `confirmed` means a child names this seq.
    let nodes: Vec<Node<'_, T>> = nodes.filter(|node| node.confirmed).collect();
    let walked = walk_chain(&nodes);
    let losing = losing_set(&nodes, &walked.losing_roots, &walked.chain);
    let sets = id_sets(&nodes, &id_of);
    let fork = walked.fork
        || off_chain(&nodes, &walked.chain)
        || shared_parent(&nodes)
        || snapshot_omits(&nodes, &sets)
        || child_omits(&nodes, &sets);
    Projected {
        seq: walked.tip_seq,
        fork,
        rows: union_rows(&nodes, &losing, &id_of),
    }
}

fn walk_chain<T>(nodes: &[Node<'_, T>]) -> Walk {
    let confirmed: Vec<Link<'_>> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.confirmed)
        .map(|(id, node)| Link {
            id,
            key: node.key,
            seq: node.seq,
            parent: node.parent,
        })
        .collect();
    let start = newest_snapshot(nodes).map(|id| Link {
        id,
        key: nodes[id].key,
        seq: nodes[id].seq,
        parent: nodes[id].parent,
    });
    let scanned = view::walk(start, &confirmed);
    Walk {
        tip_seq: scanned.tip_seq,
        chain: scanned.chain,
        losing_roots: scanned.losing,
        fork: scanned.fork,
    }
}

fn newest_snapshot<T>(nodes: &[Node<'_, T>]) -> Option<usize> {
    let mut best = None;
    for (index, node) in nodes.iter().enumerate() {
        if !node.confirmed || node.kind != Kind::Snapshot {
            continue;
        }
        let replace = best.is_none_or(|old: usize| {
            node.seq > nodes[old].seq || (node.seq == nodes[old].seq && node.key < nodes[old].key)
        });
        if replace {
            best = Some(index);
        }
    }
    best
}

fn losing_set<T>(nodes: &[Node<'_, T>], roots: &[usize], chain: &[usize]) -> BTreeSet<usize> {
    let mut losing: BTreeSet<usize> = roots.iter().copied().collect();
    // Parent is a seq. The chosen sibling and the losing sibling can share it.
    let on_chain: BTreeSet<usize> = chain.iter().copied().collect();
    loop {
        let mut added = false;
        for (index, node) in nodes.iter().enumerate() {
            if losing.contains(&index) || on_chain.contains(&index) {
                continue;
            }
            let child = nodes.iter().enumerate().any(|(parent, other)| {
                losing.contains(&parent)
                    && node.parent == other.seq
                    && index != parent
                    && node.seq != other.seq
            });
            if child {
                losing.insert(index);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    losing
}

fn ancestor_indexes<T>(nodes: &[Node<'_, T>]) -> BTreeSet<usize> {
    let Some(start) = newest_snapshot(nodes) else {
        return BTreeSet::new();
    };
    let mut indexes = BTreeSet::new();
    let mut pending = vec![nodes[start].parent];
    let mut seen = BTreeSet::new();
    while let Some(parent) = pending.pop() {
        if !seen.insert(parent) {
            continue;
        }
        for (index, node) in nodes.iter().enumerate() {
            if !node.confirmed || node.seq != parent {
                continue;
            }
            if indexes.insert(index) {
                pending.push(node.parent);
            }
        }
    }
    indexes
}

fn off_chain<T>(nodes: &[Node<'_, T>], chain: &[usize]) -> bool {
    let ancestors = ancestor_indexes(nodes);
    nodes.iter().enumerate().any(|(index, node)| {
        node.confirmed && !ancestors.contains(&index) && !chain.contains(&index)
    })
}

fn shared_parent<T>(nodes: &[Node<'_, T>]) -> bool {
    let mut seen = BTreeSet::new();
    nodes
        .iter()
        .filter(|node| node.confirmed)
        .any(|node| !seen.insert(node.parent))
}

fn id_sets<T>(nodes: &[Node<'_, T>], id_of: &impl Fn(&T) -> &str) -> Vec<BTreeSet<String>> {
    nodes
        .iter()
        .map(|node| node.rows.iter().map(id_of).map(str::to_string).collect())
        .collect()
}

fn snapshot_omits<T>(nodes: &[Node<'_, T>], sets: &[BTreeSet<String>]) -> bool {
    nodes.iter().enumerate().any(|(index, snap)| {
        snap.kind == Kind::Snapshot
            && nodes.iter().enumerate().any(|(older, other)| {
                other.seq < snap.seq && sets[older].iter().any(|id| !sets[index].contains(id))
            })
    })
}

fn child_omits<T>(nodes: &[Node<'_, T>], sets: &[BTreeSet<String>]) -> bool {
    nodes.iter().enumerate().any(|(index, child)| {
        nodes.iter().enumerate().any(|(parent, other)| {
            other.seq == child.parent
                && other.seq != child.seq
                && sets[parent].iter().any(|id| !sets[index].contains(id))
        })
    })
}

fn union_rows<T: Clone>(
    nodes: &[Node<'_, T>],
    losing: &BTreeSet<usize>,
    id_of: &impl Fn(&T) -> &str,
) -> Vec<T> {
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|left, right| nodes[*left].key.cmp(nodes[*right].key));
    let mut rows = BTreeMap::new();
    for index in &order {
        if losing.contains(index) {
            continue;
        }
        for row in nodes[*index].rows {
            rows.insert(id_of(row).to_string(), row.clone());
        }
    }
    for index in &order {
        if !losing.contains(index) {
            continue;
        }
        for row in nodes[*index].rows {
            let id = id_of(row);
            if rows.contains_key(id) {
                continue;
            }
            rows.insert(id.to_string(), row.clone());
        }
    }
    rows.into_values().collect()
}

fn merge_contacts(prev: &[ContactRow], incoming: &[ContactRow]) -> Result<Vec<ContactRow>, Error> {
    let mut map = BTreeMap::new();
    for row in prev {
        map.insert(row.id.clone(), row.clone());
    }
    let mut seen = BTreeSet::new();
    for row in incoming {
        if !valid_jmap_id(&row.id)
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

fn check_kind_state(kind: Kind, state: Option<&JmapState>) -> Result<(), Error> {
    // The header is fixed. `check_shape` then checks kind and state only.
    Manifest {
        v: 1,
        seq: 1,
        parent: 0,
        kind,
        account: "a".to_string(),
        mailbox: "m".to_string(),
        uidvalidity: 1,
        uidnext: 1,
        jmap_state: state.cloned(),
        entries: Vec::new(),
    }
    .check_shape(None)
}

fn check_list(doc: &ListDoc) -> Result<(), Error> {
    if doc.uidvalidity != 1 || doc.seq < 1 || doc.parent >= doc.seq {
        return Err(Error::invalid("mailbox list header"));
    }
    check_kind_state(doc.kind, doc.jmap_state.as_ref())?;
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
    if doc.seq < 1 || doc.parent >= doc.seq {
        return Err(Error::invalid("contact header"));
    }
    check_kind_state(doc.kind, doc.jmap_state.as_ref())?;
    let mut prev = String::new();
    for (index, row) in doc.rows.iter().enumerate() {
        if !valid_jmap_id(&row.id)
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

fn row_value(row: &MailboxRow) -> Value {
    let mut map = Map::new();
    map.insert("id".to_string(), Value::String(row.id.clone()));
    map.insert("name".to_string(), Value::String(row.name.clone()));
    map.insert(
        "parent".to_string(),
        match &row.parent {
            Some(parent) => Value::String(parent.clone()),
            None => Value::Null,
        },
    );
    map.insert(
        "role".to_string(),
        match row.role {
            Some(role) => Value::String(role.as_str().to_string()),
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
    let raw: RawList = serde_json::from_slice(bytes).map_err(|_| list_json_error(bytes))?;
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
                    parent: row.parent,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?,
    };
    check_list(&doc)?;
    Ok(doc)
}

fn parse_contact(bytes: &[u8]) -> Result<ContactDoc, Error> {
    let raw: RawContact = serde_json::from_slice(bytes).map_err(|_| contact_json_error(bytes))?;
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
    Kind::parse(text).ok_or_else(|| Error::invalid("kind"))
}

fn required_parent<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

fn parse_role(role: Option<&str>) -> Result<Option<MailboxRole>, Error> {
    match role {
        None => Ok(None),
        Some(text) => MailboxRole::parse(text)
            .map(Some)
            .ok_or_else(|| Error::invalid("role")),
    }
}

const LIST_KEYS: &[&str] = &[
    "account",
    "jmap_state",
    "kind",
    "parent",
    "rows",
    "seq",
    "uidvalidity",
    "v",
];
const ROW_KEYS: &[&str] = &["id", "name", "parent", "role"];
const CONTACT_KEYS: &[&str] = &[
    "account",
    "entries",
    "jmap_state",
    "kind",
    "parent",
    "seq",
    "v",
];

fn list_json_error(bytes: &[u8]) -> Error {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Error::invalid("mailbox list json");
    };
    let Some(obj) = value.as_object() else {
        return Error::invalid("mailbox list json");
    };
    if obj.contains_key("uidnext") {
        return Error::invalid("uidnext");
    }
    if has_unknown(obj, LIST_KEYS) {
        return Error::invalid("unknown");
    }
    if let Some(rows) = obj.get("rows").and_then(Value::as_array) {
        for row in rows {
            let Some(row) = row.as_object() else {
                return Error::invalid("mailbox list json");
            };
            if has_unknown(row, ROW_KEYS) {
                return Error::invalid("unknown");
            }
            if !row.contains_key("parent") {
                return Error::invalid("parent");
            }
        }
    }
    Error::invalid("mailbox list json")
}

fn contact_json_error(bytes: &[u8]) -> Error {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Error::invalid("contact json");
    };
    let Some(obj) = value.as_object() else {
        return Error::invalid("contact json");
    };
    if obj.contains_key("uidnext") {
        return Error::invalid("uidnext");
    }
    if obj.contains_key("uidvalidity") {
        return Error::invalid("uidvalidity");
    }
    if has_unknown(obj, CONTACT_KEYS) {
        return Error::invalid("unknown");
    }
    Error::invalid("contact json")
}

fn has_unknown(obj: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    obj.keys().any(|key| !allowed.contains(&key.as_str()))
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

fn body_matches_key(key: &str, body: &[u8], seq: u64, account: &str, doc_account: &str) -> bool {
    doc_account == account
        && file_of(key)
            .is_some_and(|file| file.seq == seq && key::sha256_hex(body).starts_with(file.hash16))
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
    #[serde(deserialize_with = "required_parent")]
    parent: Option<String>,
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

#[cfg(test)]
#[allow(unused_must_use)]
mod tests {
    use serde_json::{Map, Value};

    use super::{
        load_mailbox_list, parse_contact, parse_list, resume_heads, MailboxRole, MailboxRow,
    };
    use crate::bucket::Bucket;
    use crate::key::{self, hash16};
    use crate::memory::MemoryStore;
    use crate::resume::Resume;
    use crate::test_state::state;

    fn row(id: &str, name: &str) -> MailboxRow {
        MailboxRow {
            id: id.to_string(),
            name: name.to_string(),
            role: if id == "in" {
                Some(MailboxRole::Inbox)
            } else {
                None
            },
            parent: None,
        }
    }

    fn state_value(email: &str) -> Value {
        let mut map = Map::new();
        map.insert("AddressBook".to_string(), Value::from("a1"));
        map.insert("ContactCard".to_string(), Value::from("c1"));
        map.insert("Email".to_string(), Value::from(email));
        map.insert("Mailbox".to_string(), Value::from("m1"));
        Value::Object(map)
    }

    fn list_body(
        seq: u64,
        parent: u64,
        kind: &str,
        rows: &[MailboxRow],
        email: Option<&str>,
    ) -> Vec<u8> {
        let mut stored = rows.to_vec();
        stored.sort_by(|left, right| left.id.cmp(&right.id));
        let mut map = Map::new();
        map.insert("account".to_string(), Value::from("acct"));
        if let Some(email) = email {
            map.insert("jmap_state".to_string(), state_value(email));
        }
        map.insert("kind".to_string(), Value::from(kind));
        map.insert("parent".to_string(), Value::from(parent));
        map.insert(
            "rows".to_string(),
            Value::Array(
                stored
                    .iter()
                    .map(|row| {
                        let mut item = Map::new();
                        item.insert("id".to_string(), Value::from(row.id.as_str()));
                        item.insert("name".to_string(), Value::from(row.name.as_str()));
                        item.insert(
                            "parent".to_string(),
                            match &row.parent {
                                Some(parent) => Value::from(parent.as_str()),
                                None => Value::Null,
                            },
                        );
                        item.insert(
                            "role".to_string(),
                            match row.role {
                                Some(role) => Value::from(role.as_str()),
                                None => Value::Null,
                            },
                        );
                        Value::Object(item)
                    })
                    .collect(),
            ),
        );
        map.insert("seq".to_string(), Value::from(seq));
        map.insert("uidvalidity".to_string(), Value::from(1));
        map.insert("v".to_string(), Value::from(1));
        let body = serde_json::to_vec(&Value::Object(map)).unwrap();
        parse_list(&body).unwrap();
        body
    }

    fn plant_list(
        store: &MemoryStore,
        seq: u64,
        parent: u64,
        kind: &str,
        rows: &[MailboxRow],
        email: Option<&str>,
    ) {
        let body = list_body(seq, parent, kind, rows, email);
        let key = key::mailbox_snapshot_key("", "acct", seq, &hash16(&body));
        store.plant(&key, &body);
    }

    fn contact_body(seq: u64, parent: u64, kind: &str, email: Option<&str>) -> Vec<u8> {
        let mut map = Map::new();
        map.insert("account".to_string(), Value::from("acct"));
        map.insert("entries".to_string(), Value::Array(Vec::new()));
        if let Some(email) = email {
            map.insert("jmap_state".to_string(), state_value(email));
        }
        map.insert("kind".to_string(), Value::from(kind));
        map.insert("parent".to_string(), Value::from(parent));
        map.insert("seq".to_string(), Value::from(seq));
        map.insert("v".to_string(), Value::from(1));
        let body = serde_json::to_vec(&Value::Object(map)).unwrap();
        parse_contact(&body).unwrap();
        body
    }

    fn ids_of(store: &MemoryStore) -> Vec<String> {
        load_mailbox_list(store, "acct")
            .unwrap()
            .rows
            .into_iter()
            .map(|row| row.id)
            .collect()
    }

    fn contact_json(store: &MemoryStore, data_key: &str, id: &str) -> String {
        let body = store.get(data_key).unwrap().unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap()["json"]
            .as_str()
            .unwrap()
            .to_string()
    }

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

    #[test]
    fn a_parent_at_or_above_seq_is_invalid() {
        let list = br#"{"account":"acct","jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"snapshot","parent":3,"rows":[],"seq":3,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(list).is_err());
        let above = br#"{"account":"acct","jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"snapshot","parent":4,"rows":[],"seq":3,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(above).is_err());
        let contacts = br#"{"account":"acct","entries":[],"jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"snapshot","parent":3,"seq":3,"v":1}"#;
        assert!(parse_contact(contacts).is_err());
        let later = br#"{"account":"acct","jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"snapshot","parent":0,"rows":[],"seq":4,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(later).is_ok());
    }

    #[test]
    fn a_confirmed_parent_snapshot_is_not_a_fork() {
        let store = MemoryStore::new("");
        plant_list(&store, 1, 0, "snapshot", &[row("in", "Inbox")], Some("s1"));
        plant_list(
            &store,
            2,
            1,
            "snapshot",
            &[row("in", "Inbox"), row("sent", "Sent")],
            Some("s2"),
        );
        plant_list(
            &store,
            3,
            2,
            "confirm",
            &[row("in", "Inbox"), row("sent", "Sent")],
            Some("s2"),
        );
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(
            loaded
                .rows
                .iter()
                .map(|row| (row.id.as_str(), row.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("in", "Inbox"), ("sent", "Sent")]
        );
        assert!(!loaded.fork);
    }

    #[test]
    fn a_rename_stays_visible() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        super::commit_mailbox_list(&store, "acct", &[row("in", "Mail")], &state("s2")).unwrap();
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(loaded.rows[0].name, "Mail");
        assert!(!loaded.fork);
    }

    #[test]
    fn a_crash_before_confirm_stays_visible() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        store.fail_after(1);
        assert!(super::commit_mailbox_list(
            &store,
            "acct",
            &[row("in", "Inbox"), row("sent", "Sent")],
            &state("s2"),
        )
        .is_err());
        assert_eq!(ids_of(&store), vec!["in".to_string()]);
        let kept = store
            .list_meta(&key::mailbox_list_prefix("", "acct"))
            .unwrap();
        assert_eq!(kept.len(), 3);
    }

    #[test]
    fn an_older_id_stays_when_a_snapshot_omits_it() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(
            &store,
            "acct",
            &[row("in", "Inbox"), row("sent", "Sent")],
            &state("s1"),
        )
        .unwrap();
        plant_list(&store, 10, 1, "snapshot", &[row("in", "Mail")], Some("s9"));
        plant_list(&store, 11, 10, "confirm", &[row("in", "Mail")], Some("s9"));
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(
            loaded
                .rows
                .iter()
                .map(|row| (row.id.as_str(), row.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("in", "Mail"), ("sent", "Sent")]
        );
        assert!(loaded.fork);
    }

    #[test]
    fn a_child_that_omits_a_parent_id_still_emits_it() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(
            &store,
            "acct",
            &[row("in", "Inbox"), row("sent", "Sent")],
            &state("s1"),
        )
        .unwrap();
        plant_list(&store, 3, 1, "delta", &[row("in", "Mail")], None);
        plant_list(&store, 4, 3, "confirm", &[row("in", "Mail")], Some("s2"));
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(
            loaded
                .rows
                .iter()
                .map(|row| (row.id.as_str(), row.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("in", "Mail"), ("sent", "Sent")]
        );
        assert!(loaded.fork);
    }

    #[test]
    fn shared_children_keep_the_lowest_key_and_both_ids() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        plant_list(
            &store,
            3,
            1,
            "delta",
            &[row("in", "Low"), row("b", "B")],
            None,
        );
        plant_list(
            &store,
            4,
            3,
            "confirm",
            &[row("in", "Low"), row("b", "B")],
            Some("low"),
        );
        plant_list(
            &store,
            5,
            1,
            "delta",
            &[row("in", "High"), row("c", "C")],
            None,
        );
        plant_list(
            &store,
            6,
            5,
            "confirm",
            &[row("in", "High"), row("c", "C")],
            Some("high"),
        );
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        let inbox = loaded.rows.iter().find(|row| row.id == "in").unwrap();
        assert_eq!(inbox.name, "Low");
        assert_eq!(
            ids_of(&store),
            vec!["b".to_string(), "c".to_string(), "in".to_string()]
        );
        assert!(loaded.fork);
    }

    #[test]
    fn a_later_commit_after_a_same_seq_fork_shows_the_new_name() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        plant_list(&store, 3, 1, "delta", &[row("in", "High")], None);
        plant_list(&store, 3, 1, "delta", &[row("in", "Low")], None);
        plant_list(&store, 4, 3, "confirm", &[row("in", "High")], Some("fork"));
        super::commit_mailbox_list(&store, "acct", &[row("in", "New")], &state("s2")).unwrap();
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        let inbox = loaded.rows.iter().find(|row| row.id == "in").unwrap();
        assert_eq!(inbox.name, "New");
    }

    #[test]
    fn a_card_update_stays_visible() {
        let store = MemoryStore::new("");
        super::commit_contacts(
            &store,
            "acct",
            &[crate::catalog::ContactIn {
                id: "c".to_string(),
                vcf: b"v1".to_vec(),
                json: b"{}".to_vec(),
            }],
            &state("s1"),
        )
        .unwrap();
        super::commit_contacts(
            &store,
            "acct",
            &[crate::catalog::ContactIn {
                id: "c".to_string(),
                vcf: b"v1".to_vec(),
                json: br#"{"n":1}"#.to_vec(),
            }],
            &state("s2"),
        )
        .unwrap();
        let ack = super::commit_contacts(&store, "acct", &[], &state("s3")).unwrap();
        assert_eq!(
            contact_json(&store, &ack.data_key, "c"),
            key::sha256_hex(br#"{"n":1}"#)
        );
        assert!(!ack.fork);
    }

    #[test]
    fn a_crashed_contact_stays_visible() {
        let store = MemoryStore::new("");
        super::commit_contacts(
            &store,
            "acct",
            &[crate::catalog::ContactIn {
                id: "c".to_string(),
                vcf: b"v1".to_vec(),
                json: b"{}".to_vec(),
            }],
            &state("s1"),
        )
        .unwrap();
        store.fail_after(3);
        assert!(super::commit_contacts(
            &store,
            "acct",
            &[crate::catalog::ContactIn {
                id: "d".to_string(),
                vcf: b"v2".to_vec(),
                json: b"{\"d\":1}".to_vec(),
            }],
            &state("s2"),
        )
        .is_err());
        let kept = store
            .list_meta(&key::contact_snapshot_prefix("", "acct"))
            .unwrap();
        assert_eq!(kept.len(), 3);
        let ack = super::commit_contacts(&store, "acct", &[], &state("s3")).unwrap();
        let body = store.get(&ack.data_key).unwrap().unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        let mut ids: Vec<_> = value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["c"]);
        let kept = store
            .list_meta(&key::contact_snapshot_prefix("", "acct"))
            .unwrap();
        assert_eq!(kept.len(), 5);
    }

    fn evil_list(seq: u64, parent: u64) -> Vec<u8> {
        let body = br#"{"account":"evil","jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"evil","Mailbox":"m1"},"kind":"confirm","parent":0,"rows":[{"id":"in","name":"Pwned","parent":null,"role":"inbox"}],"seq":0,"uidvalidity":1,"v":1}"#;
        let mut value: Value = serde_json::from_slice(body).unwrap();
        value["parent"] = Value::from(parent);
        value["seq"] = Value::from(seq);
        let body = serde_json::to_vec(&value).unwrap();
        parse_list(&body).unwrap();
        body
    }

    fn evil_contact(seq: u64, parent: u64) -> Vec<u8> {
        let body = br#"{"account":"evil","entries":[],"jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"evil","Mailbox":"m1"},"kind":"confirm","parent":0,"seq":0,"v":1}"#;
        let mut value: Value = serde_json::from_slice(body).unwrap();
        value["parent"] = Value::from(parent);
        value["seq"] = Value::from(seq);
        let body = serde_json::to_vec(&value).unwrap();
        parse_contact(&body).unwrap();
        body
    }

    #[test]
    fn a_list_confirm_under_good_with_body_account_evil_is_not_a_token() {
        let store = MemoryStore::new("");
        let ack = super::commit_mailbox_list(&store, "good", &[row("in", "Inbox")], &state("s1"))
            .unwrap();
        let seq = ack.confirm_seq + 1;
        let body = evil_list(seq, ack.confirm_seq);
        let key = key::mailbox_snapshot_key("", "good", seq, &hash16(&body));
        store.plant(&key, &body);
        let loaded = load_mailbox_list(&store, "good").unwrap();
        assert!(!loaded.fork);
        assert_eq!(loaded.rows[0].name, "Inbox");
        match store.sync_state("good").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected the good token, got {other:?}"),
        }
    }

    #[test]
    fn a_contact_confirm_under_good_with_body_account_evil_is_not_a_token() {
        let store = MemoryStore::new("");
        let ack = super::commit_contacts(&store, "good", &[], &state("s1")).unwrap();
        let seq = ack.confirm_seq + 1;
        let body = evil_contact(seq, ack.confirm_seq);
        let key = key::contact_snapshot_key("", "good", seq, &hash16(&body));
        store.plant(&key, &body);
        match store.sync_state("good").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected the good token, got {other:?}"),
        }
    }

    #[test]
    fn resume_rejects_a_list_body_that_misses_its_key() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        let body = list_body(8, 2, "confirm", &[row("in", "Inbox")], Some("evil"));
        let wrong_hash = key::mailbox_snapshot_key("", "acct", 8, "0000000000000000");
        store.plant(&wrong_hash, &body);
        let wrong_seq = list_body(4, 2, "confirm", &[row("in", "Inbox")], Some("evil"));
        let seq_key = key::mailbox_snapshot_key("", "acct", 9, &hash16(&wrong_seq));
        store.plant(&seq_key, &wrong_seq);
        let heads = resume_heads(&store, "", "acct").unwrap();
        assert!(heads.iter().all(|head| head.seq != 8 && head.seq != 4));
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected state, got {other:?}"),
        }
    }

    #[test]
    fn resume_rejects_a_contact_body_that_misses_its_key() {
        let store = MemoryStore::new("");
        super::commit_contacts(
            &store,
            "acct",
            &[crate::catalog::ContactIn {
                id: "c".to_string(),
                vcf: b"v1".to_vec(),
                json: b"{}".to_vec(),
            }],
            &state("s1"),
        )
        .unwrap();
        let body = contact_body(8, 2, "confirm", Some("evil"));
        let wrong_hash = key::contact_snapshot_key("", "acct", 8, "0000000000000000");
        store.plant(&wrong_hash, &body);
        let heads = resume_heads(&store, "", "acct").unwrap();
        assert!(heads.iter().all(|head| head.seq != 8));
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected state, got {other:?}"),
        }
    }

    #[test]
    fn an_inbox_commit_keeps_an_archive_role() {
        let archive = MailboxRow {
            id: "arc".to_string(),
            name: "Archive".to_string(),
            role: Some(MailboxRole::Archive),
            parent: None,
        };
        let sent = MailboxRow {
            id: "sent".to_string(),
            name: "Sent".to_string(),
            role: Some(MailboxRole::Sent),
            parent: None,
        };
        let inbox = MailboxRow {
            id: "in".to_string(),
            name: "Inbox".to_string(),
            role: Some(MailboxRole::Inbox),
            parent: None,
        };
        let old_inbox = MailboxRow {
            id: "old".to_string(),
            name: "Old".to_string(),
            role: Some(MailboxRole::Inbox),
            parent: None,
        };
        let store = MemoryStore::new("");
        super::commit_mailbox_list(
            &store,
            "acct",
            &[archive.clone(), sent.clone()],
            &state("s1"),
        )
        .unwrap();
        let next = [inbox.clone()];
        super::commit_mailbox_list(&store, "acct", &next, &state("s2")).unwrap();
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(role_of(&loaded, "arc"), Some(MailboxRole::Archive));
        assert_eq!(role_of(&loaded, "sent"), Some(MailboxRole::Sent));
        assert_eq!(role_of(&loaded, "in"), Some(MailboxRole::Inbox));

        let both = MemoryStore::new("");
        super::commit_mailbox_list(
            &both,
            "acct",
            &[archive.clone(), sent.clone(), inbox.clone()],
            &state("s1"),
        )
        .unwrap();
        let loaded = load_mailbox_list(&both, "acct").unwrap();
        assert_eq!(role_of(&loaded, "arc"), Some(MailboxRole::Archive));
        assert_eq!(role_of(&loaded, "sent"), Some(MailboxRole::Sent));
        assert_eq!(role_of(&loaded, "in"), Some(MailboxRole::Inbox));

        let moved = MemoryStore::new("");
        super::commit_mailbox_list(&moved, "acct", &[old_inbox, archive], &state("s1")).unwrap();
        super::commit_mailbox_list(&moved, "acct", &[inbox, sent], &state("s2")).unwrap();
        let loaded = load_mailbox_list(&moved, "acct").unwrap();
        assert_eq!(role_of(&loaded, "arc"), Some(MailboxRole::Archive));
        assert_eq!(role_of(&loaded, "sent"), Some(MailboxRole::Sent));
        assert_eq!(role_of(&loaded, "in"), Some(MailboxRole::Inbox));
        assert_eq!(role_of(&loaded, "old"), None);
        assert_eq!(
            loaded
                .rows
                .iter()
                .filter(|row| row.role == Some(MailboxRole::Inbox))
                .count(),
            1
        );
    }

    #[test]
    fn a_rejected_contact_keeps_kind_contact() {
        let store = MemoryStore::new("");
        let bad = br#"{"secret":"SECRET-BODY","uidnext":1}"#;
        let bad_key = key::contact_snapshot_key("", "acct", 1, "0123456789abcdef");
        store.plant(&bad_key, bad);
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(loaded.rejected.len(), 1);
        assert_eq!(loaded.rejected[0].key, bad_key);
        assert_eq!(loaded.rejected[0].kind, "contact");
        assert_eq!(loaded.rejected[0].reason, "uidnext");
        assert!(!loaded.rejected[0].reason.contains("SECRET-BODY"));
    }

    fn role_of(list: &super::MailboxList, id: &str) -> Option<MailboxRole> {
        list.rows.iter().find(|row| row.id == id).unwrap().role
    }

    #[test]
    fn a_fork_is_not_a_token() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        plant_list(
            &store,
            4,
            1,
            "confirm",
            &[row("in", "Inbox")],
            Some("other"),
        );
        assert_eq!(store.sync_state("acct").unwrap(), Resume::Fork);
    }

    #[test]
    fn a_list_with_uidnext_is_an_error_and_archive_parses() {
        let old = br#"{"account":"acct","kind":"delta","parent":0,"rows":[{"id":"in","name":"Inbox","role":"inbox"}],"seq":1,"uidnext":2,"uidvalidity":1,"v":1}"#;
        assert_eq!(parse_list(old).unwrap_err().detail(), "uidnext");
        let missing = br#"{"account":"acct","kind":"delta","parent":0,"rows":[{"id":"arc","name":"Archive","role":"archive"}],"seq":1,"uidvalidity":1,"v":1}"#;
        assert_eq!(parse_list(missing).unwrap_err().detail(), "parent");
        let bad_role = br#"{"account":"acct","kind":"delta","parent":0,"rows":[{"id":"arc","name":"Archive","parent":null,"role":"other"}],"seq":1,"uidvalidity":1,"v":1}"#;
        assert_eq!(parse_list(bad_role).unwrap_err().detail(), "role");
        let fresh = br#"{"account":"acct","kind":"delta","parent":0,"rows":[{"id":"arc","name":"Archive","parent":"in","role":"archive"}],"seq":1,"uidvalidity":1,"v":1}"#;
        let doc = parse_list(fresh).expect("archive list");
        assert_eq!(doc.rows[0].name, "Archive");
        assert_eq!(doc.rows[0].role, Some(MailboxRole::Archive));
        assert_eq!(doc.rows[0].parent.as_deref(), Some("in"));
        let null_parent = br#"{"account":"acct","kind":"delta","parent":0,"rows":[{"id":"arc","name":"Archive","parent":null,"role":"archive"}],"seq":1,"uidvalidity":1,"v":1}"#;
        assert!(parse_list(null_parent).expect("null parent").rows[0]
            .parent
            .is_none());
        let contacts = br#"{"account":"acct","entries":[],"kind":"delta","parent":0,"seq":1,"uidnext":1,"v":1}"#;
        assert_eq!(parse_contact(contacts).unwrap_err().detail(), "uidnext");
        let with_validity =
            br#"{"account":"acct","entries":[],"kind":"delta","parent":0,"seq":1,"uidvalidity":1,"v":1}"#;
        assert_eq!(
            parse_contact(with_validity).unwrap_err().detail(),
            "uidvalidity"
        );
        let contact_ok =
            br#"{"account":"acct","entries":[],"kind":"delta","parent":0,"seq":1,"v":1}"#;
        assert!(parse_contact(contact_ok).is_ok());
    }

    #[test]
    fn a_rejected_list_doc_keeps_its_key_and_reason() {
        let store = MemoryStore::new("");
        let row = MailboxRow {
            id: "arc".to_string(),
            name: "Archive".to_string(),
            role: Some(MailboxRole::Archive),
            parent: None,
        };
        super::commit_mailbox_list(&store, "acct", &[row], &state("s1")).unwrap();
        let bad = br#"{"account":"acct","kind":"delta","parent":0,"rows":[],"seq":2,"uidnext":2,"uidvalidity":1,"v":1}"#;
        let bad_key = key::mailbox_snapshot_key("", "acct", 9, "0123456789abcdef");
        store.plant(&bad_key, bad);
        let loaded = load_mailbox_list(&store, "acct").unwrap();
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.rows[0].role, Some(MailboxRole::Archive));
        assert_eq!(loaded.rejected.len(), 1);
        assert_eq!(loaded.rejected[0].key, bad_key);
        assert_eq!(loaded.rejected[0].kind, "list");
        assert_eq!(loaded.rejected[0].reason, "uidnext");
    }

    #[test]
    fn docs_vectors_parse() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/vectors");
        let mut paths = std::fs::read_dir(&root)
            .expect("docs/vectors")
            .map(|entry| entry.expect("vector entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect::<Vec<_>>();
        paths.sort();
        assert!(!paths.is_empty(), "docs/vectors has no json");
        for path in paths {
            let bytes = std::fs::read(&path).expect("vector bytes");
            let file: Value = serde_json::from_slice(&bytes).expect("vector json");
            let body = match &file["body"] {
                Value::String(text) => text.as_bytes().to_vec(),
                other => serde_json::to_vec(other).expect("vector body"),
            };
            let ok = file["ok"].as_bool().expect("ok");
            let parsed = match file["kind"].as_str().expect("kind") {
                "list" => parse_list(&body).map(|_| ()),
                "contact" => parse_contact(&body).map(|_| ()),
                other => panic!("kind {other}"),
            };
            let name = path
                .file_name()
                .and_then(|item| item.to_str())
                .unwrap_or("vector");
            assert_eq!(parsed.is_ok(), ok, "{name}");
        }
    }

    #[test]
    fn a_confirm_without_state_is_not_a_candidate() {
        let store = MemoryStore::new("");
        super::commit_mailbox_list(&store, "acct", &[row("in", "Inbox")], &state("s1")).unwrap();
        let body = br#"{"account":"acct","kind":"confirm","parent":1,"rows":[{"id":"in","name":"Inbox","parent":null,"role":"inbox"}],"seq":4,"uidvalidity":1,"v":1}"#;
        let key = key::mailbox_snapshot_key("", "acct", 4, &hash16(body));
        store.plant(&key, body);
        let heads = resume_heads(&store, "", "acct").unwrap();
        assert!(heads.iter().all(|head| head.seq != 4));
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected state, got {other:?}"),
        }
    }
}
