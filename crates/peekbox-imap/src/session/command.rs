//! Read-only command replies. Each reply uses one store snapshot.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use imap_codec::imap_types::command::{Command, CommandBody};
use imap_codec::imap_types::core::{Charset, IString, NString, QuotedChar, Tag};
use imap_codec::imap_types::extensions::namespace::Namespace;
use imap_codec::imap_types::fetch::{MacroOrMessageDataItemNames, MessageDataItemName};
use imap_codec::imap_types::flag::{Flag, FlagNameAttribute};
use imap_codec::imap_types::mailbox::{ListMailbox, Mailbox};
use imap_codec::imap_types::response::{Code, Data};
use imap_codec::imap_types::search::SearchKey;
use imap_codec::imap_types::status::{StatusDataItem, StatusDataItemName};
use peekbox_store::view::VisibleView;
use peekbox_store::{Error, ErrorKind, ReadStore};

use super::{Phase, Selected, Session};
use crate::fetch;
use crate::mail::{self, has_flag};
use crate::names;
use crate::reject::is_write;
use crate::search;
use crate::wire;

const MAX_WILD: usize = 256;

impl<S: ReadStore> Session<S> {
    pub(super) fn dispatch(&mut self, command: &Command<'_>) -> Vec<u8> {
        let name = command.body.name();
        self.command_names.push(name);
        if is_write(name) {
            return wire::no(&command.tag, Some(Code::ReadOnly), "read-only");
        }
        if !self.authed() && needs_auth(&command.body) {
            return wire::bad(&command.tag, "not authenticated");
        }
        self.run(command)
    }

    fn authed(&self) -> bool {
        matches!(self.phase, Phase::Auth | Phase::Idle)
    }

    fn run(&mut self, command: &Command<'_>) -> Vec<u8> {
        let tag = &command.tag;
        match &command.body {
            CommandBody::Capability => self.capability(tag),
            CommandBody::Noop => self.noop(tag),
            CommandBody::Logout => self.logout(tag),
            CommandBody::Login { .. } | CommandBody::Authenticate { .. } => {
                wire::no(tag, None, "login disabled")
            }
            CommandBody::Select { mailbox } | CommandBody::Examine { mailbox } => {
                self.select(tag, mailbox)
            }
            CommandBody::Check => self.check(tag),
            CommandBody::Close => self.leave(tag, "close"),
            CommandBody::Unselect => self.leave(tag, "unselect"),
            CommandBody::Idle => self.begin_idle(tag),
            CommandBody::List {
                reference,
                mailbox_wildcard,
            } => self.list(tag, reference, mailbox_wildcard, false),
            CommandBody::Lsub {
                reference,
                mailbox_wildcard,
            } => self.list(tag, reference, mailbox_wildcard, true),
            CommandBody::Status {
                mailbox,
                item_names,
            } => self.status(tag, mailbox, item_names.as_ref()),
            CommandBody::Fetch {
                sequence_set,
                macro_or_item_names,
                uid,
            } => self.fetch(tag, sequence_set, macro_or_item_names, *uid),
            CommandBody::Search {
                charset,
                criteria,
                uid,
            } => self.search(tag, charset.as_ref(), criteria.as_ref(), *uid),
            CommandBody::Id { .. } => id_reply(tag),
            CommandBody::Namespace => namespace_reply(tag),
            _ => wire::bad(tag, "command unknown"),
        }
    }

    fn capability(&self, tag: &Tag<'_>) -> Vec<u8> {
        match Data::capability(self.caps()) {
            Ok(data) => finish(tag, wire::data_line(data), "capability"),
            Err(_) => wire::bad(tag, "capability"),
        }
    }

    fn noop(&mut self, tag: &Tag<'_>) -> Vec<u8> {
        match self.exists_bytes() {
            Ok(bytes) => finish(tag, bytes, "noop"),
            Err(err) => no_store(tag, &err),
        }
    }

    fn logout(&mut self, tag: &Tag<'_>) -> Vec<u8> {
        self.phase = Phase::Logout;
        self.selected = None;
        self.last_exists = None;
        self.idle_tag = None;
        self.discard = 0;
        let mut out = wire::bye();
        out.extend(wire::ok(tag, None, "logout"));
        out
    }

    fn select(&mut self, tag: &Tag<'_>, mailbox: &Mailbox<'_>) -> Vec<u8> {
        self.clear_selected();
        let asked = names::mailbox_text(mailbox);
        let boxes = match names::list_boxes(&self.store, &self.accounts) {
            Ok(boxes) => boxes,
            Err(err) => return no_store(tag, &err),
        };
        let Some(hit) = names::find(&boxes, &asked) else {
            return wire::no(tag, None, "no mailbox");
        };
        let view = match mail::load_view(&self.store, &hit.account, &hit.id, None) {
            Ok(view) => view,
            Err(err) => return no_store(tag, &err),
        };
        let count = mail::count_u32(view.entries.len());
        let pin = view
            .entries
            .iter()
            .map(|entry| entry.jmap_id.clone())
            .collect();
        self.selected = Some(Selected {
            account: hit.account.clone(),
            mailbox_id: hit.id.clone(),
            pin,
            pinned_at: Instant::now(),
        });
        self.last_exists = Some(count);
        select_bytes(tag, &view, count)
    }

    fn clear_selected(&mut self) {
        if matches!(self.phase, Phase::Idle) {
            self.phase = Phase::Auth;
        }
        self.idle_tag = None;
        self.selected = None;
        self.last_exists = None;
    }

    fn check(&self, tag: &Tag<'_>) -> Vec<u8> {
        if self.selected.is_none() {
            return wire::bad(tag, "not selected");
        }
        wire::ok(tag, None, "check")
    }

    fn leave(&mut self, tag: &Tag<'_>, text: &str) -> Vec<u8> {
        if self.selected.is_none() {
            return wire::bad(tag, "not selected");
        }
        self.clear_selected();
        wire::ok(tag, None, text)
    }

    fn begin_idle(&mut self, tag: &Tag<'_>) -> Vec<u8> {
        let Ok(owned) = Tag::try_from(tag.as_ref().to_string()) else {
            return wire::bad(tag, "idle");
        };
        self.phase = Phase::Idle;
        self.idle_tag = Some(owned);
        wire::idling()
    }

    pub(super) fn pin_expired(&self) -> bool {
        let Some(selected) = &self.selected else {
            return false;
        };
        selected.pinned_at.elapsed() >= Duration::from_secs(self.max_pin_secs)
    }

    pub(super) fn end_for_pin(&mut self) -> Vec<u8> {
        self.clear_selected();
        self.phase = Phase::Logout;
        self.discard = 0;
        self.buffer.clear();
        wire::bye()
    }

    pub(super) fn idle_store_error(&mut self) -> Vec<u8> {
        let tag = self.idle_tag.take();
        self.phase = Phase::Auth;
        match tag {
            Some(tag) => wire::no(&tag, None, "store"),
            None => wire::untagged_no("store"),
        }
    }

    fn pin_of(&self, account: &str, mailbox: &str) -> Option<BTreeSet<String>> {
        let selected = self.selected.as_ref()?;
        (selected.account == account && selected.mailbox_id == mailbox)
            .then(|| selected.pin.clone())
    }

    fn list(
        &self,
        tag: &Tag<'_>,
        reference: &Mailbox<'_>,
        wildcard: &ListMailbox<'_>,
        lsub: bool,
    ) -> Vec<u8> {
        let wild = names::wildcard_text(wildcard);
        if wild.is_empty() {
            return finish(tag, hierarchy_root(lsub), "list");
        }
        let boxes = match names::list_boxes(&self.store, &self.accounts) {
            Ok(boxes) => boxes,
            Err(err) => return no_store(tag, &err),
        };
        // A long wildcard is rejected so the match stays bounded.
        if wild.len() > MAX_WILD {
            return wire::bad(tag, "list");
        }
        let pattern = format!("{}{wild}", names::mailbox_text(reference));
        let mut out = Vec::new();
        for item in &boxes {
            if names::wild_match(&pattern, &item.wire) {
                out.extend(list_data(&item.wire, lsub));
            }
        }
        finish(tag, out, "list")
    }

    fn status(
        &self,
        tag: &Tag<'_>,
        mailbox: &Mailbox<'_>,
        item_names: &[StatusDataItemName],
    ) -> Vec<u8> {
        let boxes = match names::list_boxes(&self.store, &self.accounts) {
            Ok(boxes) => boxes,
            Err(err) => return no_store(tag, &err),
        };
        let Some(hit) = names::find(&boxes, &names::mailbox_text(mailbox)) else {
            return wire::no(tag, None, "no mailbox");
        };
        let pin = self.pin_of(&hit.account, &hit.id);
        let view = match mail::load_view(&self.store, &hit.account, &hit.id, pin.as_ref()) {
            Ok(view) => view,
            Err(err) => return no_store(tag, &err),
        };
        let Ok(wire_box) = Mailbox::try_from(hit.wire.clone()) else {
            return wire::bad(tag, "status");
        };
        let items: Vec<StatusDataItem> = item_names
            .iter()
            .filter_map(|name| status_item(name, &view))
            .collect();
        let data = Data::Status {
            mailbox: wire_box,
            items: items.into(),
        };
        finish(tag, wire::data_line(data), "status")
    }

    fn fetch(
        &self,
        tag: &Tag<'_>,
        set: &imap_codec::imap_types::sequence::SequenceSet,
        spec: &imap_codec::imap_types::fetch::MacroOrMessageDataItemNames<'_>,
        uid: bool,
    ) -> Vec<u8> {
        let Some(selected) = &self.selected else {
            return wire::bad(tag, "not selected");
        };
        let mails = match mail::load_mails(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
            fetch_needs_blob(spec),
        ) {
            Ok(mails) => mails,
            Err(err) => return no_store(tag, &err),
        };
        match fetch::fetch_lines(&mails, set, spec, uid) {
            Ok(lines) => finish(tag, lines, "fetch"),
            Err(()) => wire::bad(tag, "command unknown"),
        }
    }

    fn search(
        &self,
        tag: &Tag<'_>,
        charset: Option<&Charset<'_>>,
        criteria: &[imap_codec::imap_types::search::SearchKey<'_>],
        uid: bool,
    ) -> Vec<u8> {
        if !charset_ok(charset) {
            let allowed = Charset::try_from("UTF-8".to_string())
                .ok()
                .into_iter()
                .collect();
            return wire::no(tag, Some(Code::badcharset(allowed)), "charset");
        }
        let Some(selected) = &self.selected else {
            return wire::bad(tag, "not selected");
        };
        let mails = match mail::load_mails(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
            search_needs_blob(criteria),
        ) {
            Ok(mails) => mails,
            Err(err) => return no_store(tag, &err),
        };
        finish(
            tag,
            wire::data_line(Data::Search(search::hits(&mails, criteria, uid))),
            "search",
        )
    }

    fn exists_bytes(&mut self) -> Result<Vec<u8>, Error> {
        let Some(selected) = self.selected.clone() else {
            return Ok(Vec::new());
        };
        let view = mail::load_view(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
        )?;
        let count = mail::count_u32(view.entries.len());
        if self.last_exists == Some(count) {
            return Ok(Vec::new());
        }
        self.last_exists = Some(count);
        Ok(wire::data_line(Data::Exists(count)))
    }

    // `poll_idle` matches this `Result`. The idle reply is built here, while `err` is in scope.
    #[allow(clippy::unnecessary_wraps, reason = "poll_idle matches Err(())")]
    pub(super) fn exists_result(&mut self) -> Result<Vec<u8>, ()> {
        match self.exists_bytes() {
            Ok(bytes) => Ok(bytes),
            Err(err) => Ok(self.idle_reply(&err)),
        }
    }

    fn idle_reply(&mut self, err: &Error) -> Vec<u8> {
        let text = store_text(err);
        let tag = self.idle_tag.take();
        self.phase = Phase::Auth;
        match tag {
            Some(tag) => wire::no(&tag, None, text),
            None => wire::untagged_no(text),
        }
    }
}

fn fetch_needs_blob(spec: &MacroOrMessageDataItemNames<'_>) -> bool {
    match spec {
        MacroOrMessageDataItemNames::Macro(mac) => mac.expand().iter().any(item_needs_blob),
        MacroOrMessageDataItemNames::MessageDataItemNames(items) => {
            items.iter().any(item_needs_blob)
        }
    }
}

fn item_needs_blob(name: &MessageDataItemName<'_>) -> bool {
    match name {
        MessageDataItemName::Flags
        | MessageDataItemName::InternalDate
        | MessageDataItemName::Rfc822Size
        | MessageDataItemName::Uid => false,
        MessageDataItemName::Body
        | MessageDataItemName::BodyExt { .. }
        | MessageDataItemName::BodyStructure
        | MessageDataItemName::Envelope
        | MessageDataItemName::Rfc822
        | MessageDataItemName::Rfc822Header
        | MessageDataItemName::Rfc822Text
        | MessageDataItemName::Binary { .. }
        | MessageDataItemName::BinarySize { .. } => true,
    }
}

fn search_needs_blob(keys: &[SearchKey<'_>]) -> bool {
    keys.iter().any(key_needs_blob)
}

fn key_needs_blob(key: &SearchKey<'_>) -> bool {
    match key {
        SearchKey::And(keys) => keys.as_ref().iter().any(key_needs_blob),
        SearchKey::Not(inner) => key_needs_blob(inner),
        SearchKey::Or(left, right) => key_needs_blob(left) || key_needs_blob(right),
        SearchKey::Bcc(_)
        | SearchKey::Body(_)
        | SearchKey::Cc(_)
        | SearchKey::From(_)
        | SearchKey::Header(_, _)
        | SearchKey::SentBefore(_)
        | SearchKey::SentOn(_)
        | SearchKey::SentSince(_)
        | SearchKey::Subject(_)
        | SearchKey::Text(_)
        | SearchKey::To(_) => true,
        SearchKey::All
        | SearchKey::Answered
        | SearchKey::Before(_)
        | SearchKey::Deleted
        | SearchKey::Draft
        | SearchKey::Flagged
        | SearchKey::Keyword(_)
        | SearchKey::Larger(_)
        | SearchKey::New
        | SearchKey::Old
        | SearchKey::On(_)
        | SearchKey::Recent
        | SearchKey::Seen
        | SearchKey::SequenceSet(_)
        | SearchKey::Since(_)
        | SearchKey::Smaller(_)
        | SearchKey::Uid(_)
        | SearchKey::Unanswered
        | SearchKey::Undeleted
        | SearchKey::Undraft
        | SearchKey::Unflagged
        | SearchKey::Unkeyword(_)
        | SearchKey::Unseen => false,
    }
}

fn needs_auth(body: &CommandBody<'_>) -> bool {
    !matches!(
        body,
        CommandBody::Capability
            | CommandBody::Noop
            | CommandBody::Logout
            | CommandBody::Login { .. }
            | CommandBody::Authenticate { .. }
            | CommandBody::Id { .. }
    )
}

fn finish(tag: &Tag<'_>, mut bytes: Vec<u8>, text: &str) -> Vec<u8> {
    bytes.extend(wire::ok(tag, None, text));
    bytes
}

fn no_store(tag: &Tag<'_>, err: &Error) -> Vec<u8> {
    wire::no(tag, None, store_text(err))
}

#[cfg(test)]
thread_local! {
    static SEEN_STORE_KIND: std::cell::Cell<Option<ErrorKind>> = const { std::cell::Cell::new(None) };
}

fn store_text(err: &Error) -> &'static str {
    #[cfg(test)]
    SEEN_STORE_KIND.with(|seen| seen.set(Some(err.kind())));
    match err.kind() {
        ErrorKind::Invalid
        | ErrorKind::UidCollision
        | ErrorKind::Missing
        | ErrorKind::Conflict
        | ErrorKind::LockBusy
        | ErrorKind::Shrunk
        | ErrorKind::Io => "store",
    }
}

fn select_bytes(tag: &Tag<'_>, view: &VisibleView, count: u32) -> Vec<u8> {
    let flags = vec![
        Flag::Answered,
        Flag::Flagged,
        Flag::Deleted,
        Flag::Seen,
        Flag::Draft,
    ];
    let mut out = wire::data_line(Data::Flags(flags));
    out.extend(wire::data_line(Data::Exists(count)));
    out.extend(wire::data_line(Data::Recent(0)));
    if let Some(seq) = first_unseen(view) {
        if let Ok(code) = Code::unseen(seq) {
            out.extend(wire::untagged_ok(Some(code), "unseen"));
        }
    }
    out.extend(wire::untagged_ok(
        Some(Code::permanentflags(Vec::new())),
        "flags",
    ));
    if let Ok(code) = Code::uidnext(view.uidnext) {
        out.extend(wire::untagged_ok(Some(code), "uidnext"));
    }
    if let Ok(code) = Code::uidvalidity(view.uidvalidity) {
        out.extend(wire::untagged_ok(Some(code), "uidvalidity"));
    }
    out.extend(wire::ok(tag, Some(Code::ReadOnly), "read-only"));
    out
}

fn first_unseen(view: &VisibleView) -> Option<u32> {
    let (index, _) = view
        .entries
        .iter()
        .enumerate()
        .find(|(_, entry)| !has_flag(&entry.flags, "\\Seen"))?;
    mail::count_u32(index).checked_add(1)
}

fn status_item(name: &StatusDataItemName, view: &VisibleView) -> Option<StatusDataItem> {
    let count = mail::count_u32(view.entries.len());
    let unseen = mail::count_u32(
        view.entries
            .iter()
            .filter(|entry| !has_flag(&entry.flags, "\\Seen"))
            .count(),
    );
    let deleted = mail::count_u32(
        view.entries
            .iter()
            .filter(|entry| has_flag(&entry.flags, "\\Deleted"))
            .count(),
    );
    match name {
        StatusDataItemName::Messages => Some(StatusDataItem::Messages(count)),
        StatusDataItemName::Recent => Some(StatusDataItem::Recent(0)),
        StatusDataItemName::UidNext => std::num::NonZeroU32::try_from(view.uidnext)
            .ok()
            .map(StatusDataItem::UidNext),
        StatusDataItemName::UidValidity => std::num::NonZeroU32::try_from(view.uidvalidity)
            .ok()
            .map(StatusDataItem::UidValidity),
        StatusDataItemName::Unseen => Some(StatusDataItem::Unseen(unseen)),
        StatusDataItemName::Deleted => Some(StatusDataItem::Deleted(deleted)),
        StatusDataItemName::DeletedStorage => Some(StatusDataItem::DeletedStorage(0)),
    }
}

fn hierarchy_root(lsub: bool) -> Vec<u8> {
    let Ok(delimiter) = QuotedChar::try_from('/') else {
        return root_fallback(lsub);
    };
    let Ok(mailbox) = Mailbox::try_from(String::new()) else {
        return root_fallback(lsub);
    };
    let items = vec![FlagNameAttribute::Noselect];
    let data = if lsub {
        Data::Lsub {
            items,
            delimiter: Some(delimiter),
            mailbox,
        }
    } else {
        Data::List {
            items,
            delimiter: Some(delimiter),
            mailbox,
        }
    };
    wire::data_line(data)
}

fn root_fallback(lsub: bool) -> Vec<u8> {
    if lsub {
        b"* LSUB (\\Noselect) \"/\" \"\"\r\n".to_vec()
    } else {
        b"* LIST (\\Noselect) \"/\" \"\"\r\n".to_vec()
    }
}

fn list_data(wire_name: &str, lsub: bool) -> Vec<u8> {
    let Ok(mailbox) = Mailbox::try_from(wire_name.to_string()) else {
        return Vec::new();
    };
    let Ok(delimiter) = QuotedChar::try_from('/') else {
        return Vec::new();
    };
    let data = if lsub {
        Data::Lsub {
            items: Vec::new(),
            delimiter: Some(delimiter),
            mailbox,
        }
    } else {
        Data::List {
            items: Vec::new(),
            delimiter: Some(delimiter),
            mailbox,
        }
    };
    wire::data_line(data)
}

/// Build the ID reply. Login does not change these bytes.
#[must_use]
pub fn id_reply(tag: &Tag<'_>) -> Vec<u8> {
    let Ok(name_key) = IString::try_from("name") else {
        return wire::bad(tag, "id");
    };
    let Ok(version_key) = IString::try_from("version") else {
        return wire::bad(tag, "id");
    };
    let Ok(name_val) = NString::try_from("peekbox") else {
        return wire::bad(tag, "id");
    };
    let Ok(version_val) = NString::try_from(env!("CARGO_PKG_VERSION")) else {
        return wire::bad(tag, "id");
    };
    let data = Data::Id {
        parameters: Some(vec![(name_key, name_val), (version_key, version_val)]),
    };
    finish(tag, wire::data_line(data), "id")
}

fn namespace_reply(tag: &Tag<'_>) -> Vec<u8> {
    let Ok(prefix) = IString::try_from("") else {
        return wire::bad(tag, "namespace");
    };
    let Ok(delimiter) = QuotedChar::try_from('/') else {
        return wire::bad(tag, "namespace");
    };
    let personal = vec![Namespace::new(prefix, Some(delimiter))];
    match Data::namespace(personal, Vec::new(), Vec::new()) {
        Ok(data) => finish(tag, wire::data_line(data), "namespace"),
        Err(_) => wire::bad(tag, "namespace"),
    }
}

fn charset_ok(charset: Option<&Charset<'_>>) -> bool {
    charset.is_none_or(|charset| charset.as_ref().eq_ignore_ascii_case("utf-8"))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use peekbox_store::{
        CommitStore, Error, ErrorKind, JmapState, MailIn, MailboxList, MailboxRole, MailboxRow,
        MemoryStore, Policy, ReadStore,
    };

    use super::SEEN_STORE_KIND;
    use crate::Session;

    fn push<S: ReadStore>(session: &mut Session<S>, text: &str) -> String {
        String::from_utf8(session.push(text.as_bytes())).expect("utf8")
    }

    fn take_kind() -> Option<ErrorKind> {
        SEEN_STORE_KIND.with(|seen| seen.replace(None))
    }

    struct KindStore {
        err: Error,
        fail_mailbox_list: bool,
    }

    impl KindStore {
        fn new(err: Error) -> Self {
            Self {
                err,
                fail_mailbox_list: false,
            }
        }

        fn mailbox_list_fails(err: Error) -> Self {
            Self {
                err,
                fail_mailbox_list: true,
            }
        }
    }

    impl ReadStore for KindStore {
        fn list_manifests(&self, _account: &str, _mailbox: &str) -> Result<Vec<String>, Error> {
            Err(self.err.clone())
        }

        fn load_manifest(&self, _key: &str) -> Result<Option<Vec<u8>>, Error> {
            Err(self.err.clone())
        }

        fn head_blob(&self, _hash: &str) -> Result<Option<u64>, Error> {
            Err(self.err.clone())
        }

        fn get_blob(&self, _hash: &str) -> Result<Option<Vec<u8>>, Error> {
            Err(self.err.clone())
        }

        fn load_mailbox_list(&self, _account: &str) -> Result<MailboxList, Error> {
            if self.fail_mailbox_list {
                return Err(self.err.clone());
            }
            Ok(MailboxList {
                seq: 1,
                fork: false,
                rows: vec![MailboxRow {
                    id: "inbox".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                }],
            })
        }
    }

    struct Gate {
        inner: MemoryStore,
        fail_list: Arc<AtomicBool>,
        fail_blob: Arc<AtomicBool>,
    }

    impl Gate {
        fn new(inner: MemoryStore, fail_list: Arc<AtomicBool>, fail_blob: Arc<AtomicBool>) -> Self {
            Self {
                inner,
                fail_list,
                fail_blob,
            }
        }
    }

    impl ReadStore for Gate {
        fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
            if self.fail_list.load(Ordering::SeqCst) {
                return Err(Error::io("down"));
            }
            self.inner.list_manifests(account, mailbox)
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
            self.inner.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
            self.inner.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
            if self.fail_blob.load(Ordering::SeqCst) {
                return Err(Error::conflict("blob"));
            }
            self.inner.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
            self.inner.load_mailbox_list(account)
        }
    }

    fn mailbox() -> MemoryStore {
        let store = MemoryStore::new("");
        store
            .set_policy(Policy {
                compact_every_commits: 100,
                compact_every_secs: u64::MAX / 4,
                prune_interval_secs: u64::MAX / 4,
                retention_secs: 100,
                max_pin_secs: 10,
            })
            .expect("policy");
        let list_state = JmapState::new("s0", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox_list(
                "acct",
                &[MailboxRow {
                    id: "inbox".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                }],
                &list_state,
            )
            .expect("list");
        let mail_state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[MailIn {
                    jmap_id: "A".to_string(),
                    flags: vec!["\\Seen".to_string()],
                    internaldate: "2026-11-27T00:00:00Z".to_string(),
                    body: b"Subject: Hi\r\n\r\nbody\r\n".to_vec(),
                }],
                &mail_state,
            )
            .expect("mail");
        store
    }

    fn accounts() -> Vec<String> {
        vec!["acct".to_string()]
    }

    #[test]
    fn list_keeps_the_store_kind_until_the_reply() {
        let _ = take_kind();
        let reply = push(
            &mut Session::authenticated(
                KindStore::mailbox_list_fails(Error::io("down")),
                accounts(),
            ),
            "A1 LIST \"\" *\r\n",
        );
        assert!(reply.contains("A1 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("down"), "{reply}");
        assert_eq!(take_kind(), Some(ErrorKind::Io));
    }

    #[test]
    fn select_keeps_the_store_kind_until_the_reply() {
        let _ = take_kind();
        let reply = push(
            &mut Session::authenticated(KindStore::new(Error::io("down")), accounts()),
            "A1 SELECT INBOX\r\n",
        );
        assert!(reply.contains("A1 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("down"), "{reply}");
        assert_eq!(take_kind(), Some(ErrorKind::Io));
    }

    #[test]
    fn a_missing_manifest_keeps_that_kind_until_the_reply() {
        let _ = take_kind();
        let reply = push(
            &mut Session::authenticated(KindStore::new(Error::missing("manifest")), accounts()),
            "A1 SELECT INBOX\r\n",
        );
        assert!(reply.contains("A1 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("manifest"), "{reply}");
        assert_eq!(take_kind(), Some(ErrorKind::Missing));
    }

    #[test]
    fn body_fetch_keeps_the_blob_error_kind_until_the_reply() {
        let _ = take_kind();
        let fail_blob = Arc::new(AtomicBool::new(false));
        let mut imap = Session::authenticated(
            Gate::new(
                mailbox(),
                Arc::new(AtomicBool::new(false)),
                Arc::clone(&fail_blob),
            ),
            accounts(),
        );
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert_eq!(take_kind(), None);
        fail_blob.store(true, Ordering::SeqCst);
        let flags = push(&mut imap, "A2 FETCH 1 FLAGS\r\n");
        assert!(flags.contains("A2 OK"), "{flags}");
        assert!(flags.contains("\\Seen"), "{flags}");
        assert_eq!(take_kind(), None);
        let body = push(&mut imap, "A3 FETCH 1 BODY[]\r\n");
        assert!(body.contains("A3 NO"), "{body}");
        assert!(body.contains("store"), "{body}");
        assert!(!body.contains("blob"), "{body}");
        assert_eq!(take_kind(), Some(ErrorKind::Conflict));
    }

    #[test]
    fn idle_keeps_the_store_kind_until_the_reply() {
        let _ = take_kind();
        let fail_list = Arc::new(AtomicBool::new(false));
        let mut imap = Session::authenticated(
            Gate::new(
                mailbox(),
                Arc::clone(&fail_list),
                Arc::new(AtomicBool::new(false)),
            ),
            accounts(),
        );
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert_eq!(take_kind(), None);
        let idle = push(&mut imap, "A2 IDLE\r\n");
        assert!(idle.contains("idling"), "{idle}");
        fail_list.store(true, Ordering::SeqCst);
        let poll = String::from_utf8(imap.poll_idle()).expect("utf8");
        assert!(poll.contains("A2 NO"), "{poll}");
        assert!(poll.contains("store"), "{poll}");
        assert!(!poll.contains("down"), "{poll}");
        assert_eq!(take_kind(), Some(ErrorKind::Io));
    }

    #[test]
    fn store_text_reads_the_kind_and_keeps_the_error() {
        let _ = take_kind();
        let err = Error::shrunk();
        assert_eq!(super::store_text(&err), "store");
        assert_eq!(err.kind(), ErrorKind::Shrunk);
        assert_eq!(take_kind(), Some(ErrorKind::Shrunk));
    }
}
