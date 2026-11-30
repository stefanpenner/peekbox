//! Read-only command replies. Each reply uses one store snapshot.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use imap_codec::imap_types::command::{Command, CommandBody};
use imap_codec::imap_types::core::{Atom, Charset, IString, NString, QuotedChar, Tag};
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
        self.idle_tag = None;
        self.discard = 0;
        self.mailbox_plus = None;
        let mut out = wire::bye();
        out.extend(wire::ok(tag, None, "logout"));
        out
    }

    fn select(&mut self, tag: &Tag<'_>, mailbox: &Mailbox<'_>) -> Vec<u8> {
        self.clear_selected();
        let Some(asked) = names::mailbox_text(mailbox) else {
            return bad_encoding(tag);
        };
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
        let uids = view.entries.iter().map(|entry| entry.uid).collect();
        self.selected = Some(Selected {
            account: hit.account.clone(),
            mailbox_id: hit.id.clone(),
            pin,
            uids,
            pinned_at: Instant::now(),
        });
        select_bytes(tag, &view, count)
    }

    fn clear_selected(&mut self) {
        if matches!(self.phase, Phase::Idle) {
            self.phase = Phase::Auth;
        }
        self.idle_tag = None;
        self.selected = None;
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
        if self.selected.is_none() {
            return wire::bad(tag, "not selected");
        }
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
        self.mailbox_plus = None;
        self.buffer.clear();
        wire::bye()
    }

    fn pin_of(&self, account: &str, mailbox: &str) -> Option<&BTreeSet<String>> {
        let selected = self.selected.as_ref()?;
        if selected.account == account && selected.mailbox_id == mailbox {
            Some(&selected.pin)
        } else {
            None
        }
    }

    fn list(
        &self,
        tag: &Tag<'_>,
        reference: &Mailbox<'_>,
        wildcard: &ListMailbox<'_>,
        lsub: bool,
    ) -> Vec<u8> {
        let Some(wild) = names::wildcard_text(wildcard) else {
            return bad_encoding(tag);
        };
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
        let Some(base) = names::mailbox_text(reference) else {
            return bad_encoding(tag);
        };
        let pattern = format!("{base}{wild}");
        let mut out = Vec::new();
        for item in &boxes {
            if list_hit(&pattern, item) {
                out.extend(list_data(&item.wire, &item.attributes(), lsub));
            }
        }
        finish(tag, out, "list")
    }

    fn status(
        &mut self,
        tag: &Tag<'_>,
        mailbox: &Mailbox<'_>,
        item_names: &[StatusDataItemName],
    ) -> Vec<u8> {
        self.with_exists(tag, |session| session.status_now(tag, mailbox, item_names))
    }

    fn status_now(
        &self,
        tag: &Tag<'_>,
        mailbox: &Mailbox<'_>,
        item_names: &[StatusDataItemName],
    ) -> Vec<u8> {
        let boxes = match names::list_boxes(&self.store, &self.accounts) {
            Ok(boxes) => boxes,
            Err(err) => return no_store(tag, &err),
        };
        let Some(asked) = names::mailbox_text(mailbox) else {
            return bad_encoding(tag);
        };
        let Some(hit) = names::find(&boxes, &asked) else {
            return wire::no(tag, None, "no mailbox");
        };
        let pin = self.pin_of(&hit.account, &hit.id);
        let view = match mail::load_view(&self.store, &hit.account, &hit.id, pin) {
            Ok(view) => view,
            Err(err) => return no_store(tag, &err),
        };
        let Ok(wire_box) = Mailbox::try_from(names::encode_wire(&hit.wire)) else {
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
        &mut self,
        tag: &Tag<'_>,
        set: &imap_codec::imap_types::sequence::SequenceSet,
        spec: &imap_codec::imap_types::fetch::MacroOrMessageDataItemNames<'_>,
        uid: bool,
    ) -> Vec<u8> {
        self.with_exists(tag, |session| session.fetch_now(tag, set, spec, uid))
    }

    fn fetch_now(
        &self,
        tag: &Tag<'_>,
        set: &imap_codec::imap_types::sequence::SequenceSet,
        spec: &imap_codec::imap_types::fetch::MacroOrMessageDataItemNames<'_>,
        uid: bool,
    ) -> Vec<u8> {
        let Some(selected) = &self.selected else {
            return wire::bad(tag, "not selected");
        };
        let ranges = crate::seqset::from_sequence_set(set);
        let mails = match mail::load_mails_in_set(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
            fetch_needs_blob(spec),
            &ranges,
            uid,
        ) {
            Ok(mails) => mails,
            Err(err) => return no_store(tag, &err),
        };
        match fetch::fetch_lines(&mails, set, spec, uid) {
            Ok(lines) if lines.store => {
                let mut out = lines.bytes;
                out.extend(wire::no(tag, None, "store"));
                out
            }
            Ok(lines) => finish(tag, lines.bytes, "fetch"),
            Err(fetch::FetchFail::Nul | fetch::FetchFail::Item) => wire::no(tag, None, "store"),
            Err(fetch::FetchFail::Bad) => wire::bad(tag, "command unknown"),
        }
    }

    fn search(
        &mut self,
        tag: &Tag<'_>,
        charset: Option<&Charset<'_>>,
        criteria: &[imap_codec::imap_types::search::SearchKey<'_>],
        uid: bool,
    ) -> Vec<u8> {
        self.with_exists(tag, |session| {
            session.search_now(tag, charset, criteria, uid)
        })
    }

    fn search_now(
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

    fn with_exists(&mut self, tag: &Tag<'_>, reply: impl FnOnce(&mut Self) -> Vec<u8>) -> Vec<u8> {
        match self.exists_bytes() {
            Ok(ahead) => put_before(ahead, reply(self)),
            Err(err) => no_store(tag, &err),
        }
    }

    fn exists_bytes(&mut self) -> Result<Vec<u8>, Error> {
        if self.selected.is_none() {
            return Ok(Vec::new());
        }
        let view = self.next_view()?;
        if self.uids_match(&view) {
            return Ok(Vec::new());
        }
        let bytes = uid_change(&self.selected.as_ref().expect("selected").uids, &view);
        self.keep_view(&view);
        Ok(bytes)
    }

    fn next_view(&mut self) -> Result<VisibleView, Error> {
        let pinned = {
            let selected = self
                .selected
                .as_ref()
                .ok_or_else(|| Error::invalid("selected"))?;
            mail::load_view(
                &self.store,
                &selected.account,
                &selected.mailbox_id,
                Some(&selected.pin),
            )
        };
        match pinned {
            Ok(view) => Ok(view),
            Err(err) if err.kind() == ErrorKind::Shrunk => self.view_after_shrink(err),
            Err(err) => Err(err),
        }
    }

    fn view_after_shrink(&self, err: Error) -> Result<VisibleView, Error> {
        let Some(selected) = &self.selected else {
            return Err(err);
        };
        let open = mail::load_view(&self.store, &selected.account, &selected.mailbox_id, None)?;
        // An empty open view stays the pin error.
        if open.entries.is_empty() {
            return Err(err);
        }
        Ok(open)
    }

    fn uids_match(&self, view: &VisibleView) -> bool {
        let Some(selected) = &self.selected else {
            return false;
        };
        selected.uids.len() == view.entries.len()
            && selected
                .uids
                .iter()
                .zip(view.entries.iter())
                .all(|(uid, entry)| *uid == entry.uid)
    }

    fn keep_view(&mut self, view: &VisibleView) {
        let Some(selected) = &mut self.selected else {
            return;
        };
        selected.uids = view.entries.iter().map(|entry| entry.uid).collect();
        selected.pin = view
            .entries
            .iter()
            .map(|entry| entry.jmap_id.clone())
            .collect();
    }

    pub(super) fn exists_result(&mut self) -> Vec<u8> {
        match self.exists_bytes() {
            Ok(bytes) => bytes,
            Err(err) => self.idle_reply(&err),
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

/// Report whether the command needs a login.
/// ID, CAPABILITY, NOOP, LOGOUT, LOGIN, and AUTHENTICATE do not.
#[must_use]
pub fn needs_auth(body: &CommandBody<'_>) -> bool {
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

fn uid_change(old: &[u32], view: &VisibleView) -> Vec<u8> {
    let mut out = Vec::new();
    let mut removed = 0u32;
    for (index, uid) in old.iter().enumerate() {
        if view_has(view, *uid) {
            continue;
        }
        // Each later EXPUNGE uses the sequence in the set that remains.
        let seq = mail::count_u32(index)
            .saturating_add(1)
            .saturating_sub(removed);
        removed = removed.saturating_add(1);
        if let Some(seq) = std::num::NonZeroU32::new(seq) {
            out.extend(wire::data_line(Data::Expunge(seq)));
        }
    }
    if view
        .entries
        .iter()
        .any(|entry| old.binary_search(&entry.uid).is_err())
    {
        out.extend(wire::data_line(Data::Exists(mail::count_u32(
            view.entries.len(),
        ))));
    }
    out
}

fn view_has(view: &VisibleView, uid: u32) -> bool {
    view.entries
        .binary_search_by_key(&uid, |entry| entry.uid)
        .is_ok()
}

fn put_before(mut ahead: Vec<u8>, rest: Vec<u8>) -> Vec<u8> {
    ahead.extend(rest);
    ahead
}

fn finish(tag: &Tag<'_>, mut bytes: Vec<u8>, text: &str) -> Vec<u8> {
    bytes.extend(wire::ok(tag, None, text));
    bytes
}

fn no_store(tag: &Tag<'_>, err: &Error) -> Vec<u8> {
    wire::no(tag, None, store_text(err))
}

fn bad_encoding(tag: &Tag<'_>) -> Vec<u8> {
    wire::no(tag, None, "bad encoding")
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

fn list_hit(pattern: &str, item: &names::BoxName) -> bool {
    if names::wild_match(pattern, &item.wire) {
        return true;
    }
    if !item.inbox {
        return false;
    }
    // The inbox leaf matches in any ASCII case. Other names stay case sensitive.
    let Some(folded) = inbox_pattern(pattern) else {
        return false;
    };
    names::wild_match(&folded, &item.wire)
}

fn inbox_pattern(pattern: &str) -> Option<String> {
    let (prefix, leaf) = pattern.rsplit_once('/').unwrap_or(("", pattern));
    if !leaf.eq_ignore_ascii_case("INBOX") || leaf == "INBOX" {
        return None;
    }
    if !prefix.is_empty() {
        return Some(format!("{prefix}/INBOX"));
    }
    if pattern.starts_with('/') {
        return Some("/INBOX".to_string());
    }
    Some("INBOX".to_string())
}

fn list_data(wire_name: &str, attrs: &[&str], lsub: bool) -> Vec<u8> {
    let Ok(mailbox) = Mailbox::try_from(names::encode_wire(wire_name)) else {
        return Vec::new();
    };
    let Ok(delimiter) = QuotedChar::try_from('/') else {
        return Vec::new();
    };
    let items = list_items(attrs);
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

fn list_items(attrs: &[&str]) -> Vec<FlagNameAttribute<'static>> {
    let mut items = Vec::with_capacity(attrs.len());
    for attr in attrs {
        let name = attr.strip_prefix('\\').unwrap_or(attr);
        let Ok(atom) = Atom::try_from(name.to_owned()) else {
            continue;
        };
        items.push(FlagNameAttribute::from(atom));
    }
    items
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    use peekbox_store::key::{self, hash16};
    use peekbox_store::{
        CommitStore, Error, ErrorKind, JmapState, Kind, MailIn, MailboxList, MailboxRole,
        MailboxRow, Manifest, MemoryStore, ReadStore,
    };

    use super::SEEN_STORE_KIND;
    use crate::Session;

    mod test_policy;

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
                rejected: Vec::new(),
                rows: vec![MailboxRow {
                    id: "inbox".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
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
        mailbox_with(b"Subject: Hi\r\n\r\nbody\r\n")
    }

    fn mailbox_with(body: &[u8]) -> MemoryStore {
        let store = MemoryStore::new("");
        store.set_policy(test_policy::policy()).expect("policy");
        let list_state = JmapState::new("s0", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox_list(
                "acct",
                &[MailboxRow {
                    id: "inbox".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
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
                    body: body.to_vec(),
                }],
                &mail_state,
            )
            .expect("mail");
        store
    }

    fn accounts() -> Vec<String> {
        vec!["acct".to_string()]
    }

    fn probe_nul() -> Vec<u8> {
        let mut body = b"Subject: hi\r\n\r\nHi".to_vec();
        body.push(0);
        body.extend_from_slice(b"there");
        body
    }

    fn has_window(hay: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty() && hay.windows(needle.len()).any(|window| window == needle)
    }

    #[test]
    fn a_body_nul_is_masked_and_text_nul_is_no_store() {
        let _ = take_kind();
        let body = probe_nul();
        let mut replaced = body.clone();
        let at = replaced.iter().position(|byte| *byte == 0).expect("nul");
        replaced[at] = 0x80;
        let mut imap = Session::authenticated(mailbox_with(&body), accounts());
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        for line in ["A2 FETCH 1 BODY[]\r\n", "A3 FETCH 1 RFC822\r\n"] {
            let reply = imap.push(line.as_bytes());
            assert!(has_window(&reply, &replaced), "{reply:?}");
            assert!(!has_window(&reply, &body), "{reply:?}");
            assert!(has_window(&reply, b" OK "), "{reply:?}");
            assert!(!has_window(&reply, b"NIL"), "{reply:?}");
            assert!(!has_window(&reply, b" NO "), "{reply:?}");
            assert!(!has_window(&reply, b"BAD"), "{reply:?}");
        }
        let reply = push(&mut imap, "A4 FETCH 1 RFC822.TEXT\r\n");
        assert!(reply.contains(" NO "), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("NIL"), "{reply}");
        assert!(!reply.contains("BAD"), "{reply}");
        assert!(!reply.contains("OK"), "{reply}");
        assert_eq!(take_kind(), None);
        let header = push(&mut imap, "A5 FETCH 1 BODY[HEADER]\r\n");
        assert!(header.contains("Subject: hi"), "{header}");
        assert!(header.contains("A5 OK"), "{header}");
        assert!(!header.contains("NIL"), "{header}");
        let missing = push(&mut imap, "A6 FETCH 1 BODY[2]\r\n");
        assert!(missing.contains("BODY[2] NIL"), "{missing}");
        assert!(missing.contains("A6 OK"), "{missing}");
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

    struct BlobCount {
        inner: MemoryStore,
        hits: Arc<AtomicUsize>,
    }

    impl BlobCount {
        fn new(inner: MemoryStore, hits: Arc<AtomicUsize>) -> Self {
            Self { inner, hits }
        }
    }

    impl ReadStore for BlobCount {
        fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
            self.inner.list_manifests(account, mailbox)
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
            self.inner.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
            self.inner.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
            self.hits.fetch_add(1, Ordering::SeqCst);
            self.inner.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
            self.inner.load_mailbox_list(account)
        }
    }

    fn eacute_store() -> MemoryStore {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                inbox_row(),
                MailboxRow {
                    id: "e".to_string(),
                    name: "é".to_string(),
                    role: None,
                    parent: None,
                },
            ],
        );
        commit_mail(&store, "inbox", "s1", b"Subject: I\r\n\r\nINBOX-MAIL\r\n");
        commit_mail(&store, "e", "s2", b"Subject: E\r\n\r\nE-MAIL\r\n");
        store
    }

    fn literal_name<S: ReadStore>(session: &mut Session<S>, header: &str, body: &str) -> String {
        let plus = push(session, header);
        assert_eq!(plus, "+ continue\r\n", "{header} -> {plus}");
        push(session, body)
    }

    fn open_store() -> MemoryStore {
        let store = MemoryStore::new("");
        store.set_policy(test_policy::policy()).expect("policy");
        store
    }

    fn commit_rows(store: &MemoryStore, account: &str, token: &str, rows: &[MailboxRow]) {
        let state = JmapState::new(token, "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox_list(account, rows, &state)
            .expect("list");
    }

    fn commit_mail(store: &MemoryStore, mailbox: &str, token: &str, body: &[u8]) {
        let state = JmapState::new(token, "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox("acct", mailbox, &[mail_in("A", &[], body)], &state)
            .expect("mail");
    }

    fn inbox_row() -> MailboxRow {
        MailboxRow {
            id: "inbox".to_string(),
            name: "Inbox".to_string(),
            role: Some(MailboxRole::Inbox),
            parent: None,
        }
    }

    fn sent_row() -> MailboxRow {
        MailboxRow {
            id: "sent".to_string(),
            name: "Sent".to_string(),
            role: None,
            parent: None,
        }
    }

    fn mail_in(id: &str, flags: &[&str], body: &[u8]) -> MailIn {
        MailIn {
            jmap_id: id.to_string(),
            flags: flags.iter().map(|flag| (*flag).to_string()).collect(),
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            body: body.to_vec(),
        }
    }

    fn search_line(text: &str) -> &str {
        text.lines()
            .find(|line| line.starts_with("* SEARCH"))
            .unwrap_or(text)
            .trim()
    }

    #[test]
    fn idle_without_a_selected_mailbox_is_bad() {
        let mut imap = Session::authenticated(mailbox(), accounts());
        let idle = push(&mut imap, "A1 IDLE\r\n");
        assert!(idle.contains("A1 BAD"), "{idle}");
        assert!(idle.contains("not selected"), "{idle}");
        assert!(!idle.contains("idling"), "{idle}");
        let next = push(&mut imap, "A2 NOOP\r\n");
        assert!(next.contains("A2 OK"), "{next}");
        assert!(imap.poll_idle().is_empty());
    }

    #[test]
    fn list_matches_inbox_in_any_ascii_case() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row(), sent_row()]);
        let mut imap = Session::authenticated(store, accounts());
        let lower = push(&mut imap, "A1 LIST \"\" \"inbox\"\r\n");
        assert!(lower.contains("INBOX"), "{lower}");
        assert!(!lower.contains("Sent"), "{lower}");
        assert!(lower.contains("A1 OK"), "{lower}");
        let mixed = push(&mut imap, "A2 LIST \"\" \"InBoX\"\r\n");
        assert!(mixed.contains("INBOX"), "{mixed}");
        assert!(!mixed.contains("Sent"), "{mixed}");
        let upper = push(&mut imap, "A3 LIST \"\" \"INBOX\"\r\n");
        assert!(upper.contains("INBOX"), "{upper}");
        assert!(!upper.contains("Sent"), "{upper}");
        let lsub = push(&mut imap, "A4 LSUB \"\" \"inbox\"\r\n");
        assert!(lsub.contains("INBOX"), "{lsub}");
        assert!(!lsub.contains("Sent"), "{lsub}");
        let sent_lower = push(&mut imap, "A5 LIST \"\" \"sent\"\r\n");
        assert!(!sent_lower.contains("Sent"), "{sent_lower}");
        assert!(!sent_lower.contains("INBOX"), "{sent_lower}");
        assert!(sent_lower.contains("A5 OK"), "{sent_lower}");
        let sent = push(&mut imap, "A6 LIST \"\" \"Sent\"\r\n");
        assert!(sent.contains("Sent"), "{sent}");
        assert!(!sent.contains("INBOX"), "{sent}");
    }

    #[test]
    fn list_folds_only_the_inbox_leaf() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        commit_rows(&store, "other", "s1", &[inbox_row()]);
        let mut imap = Session::authenticated(store, vec!["acct".to_string(), "other".to_string()]);
        let hit = push(&mut imap, "A1 LIST \"acct/\" \"inbox\"\r\n");
        assert!(hit.contains("acct/INBOX"), "{hit}");
        assert!(!hit.contains("other/INBOX"), "{hit}");
        let wrong_account = push(&mut imap, "A2 LIST \"\" \"ACCT/inbox\"\r\n");
        assert!(!wrong_account.contains("acct/INBOX"), "{wrong_account}");
        assert!(!wrong_account.contains("other/INBOX"), "{wrong_account}");
        let other = push(&mut imap, "A3 LIST \"\" \"other/InBoX\"\r\n");
        assert!(other.contains("other/INBOX"), "{other}");
        assert!(!other.contains("acct/INBOX"), "{other}");
    }

    #[test]
    fn select_inbox_opens_the_role_not_a_mailbox_named_inbox() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                MailboxRow {
                    id: "a".to_string(),
                    name: "INBOX".to_string(),
                    role: None,
                    parent: None,
                },
                MailboxRow {
                    id: "z".to_string(),
                    name: "Real".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
                },
            ],
        );
        commit_mail(&store, "a", "s1", b"Subject: X\r\n\r\nOTHER-MAIL\r\n");
        commit_mail(&store, "z", "s2", b"Subject: Y\r\n\r\nROLE-MAIL\r\n");
        let mut imap = Session::authenticated(store, accounts());
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains("no mailbox"), "{selected}");
        let body = push(&mut imap, "A2 FETCH 1 BODY[]\r\n");
        assert!(
            !body.contains("OTHER-MAIL"),
            "SELECT INBOX returned the named mailbox: {body}"
        );
        assert!(body.contains("ROLE-MAIL"), "{body}");
        let real = push(&mut imap, "A3 SELECT Real\r\n");
        assert!(!real.contains("no mailbox"), "{real}");
        assert!(real.contains("[READ-ONLY]"), "{real}");
        let real_body = push(&mut imap, "A4 FETCH 1 BODY[]\r\n");
        assert!(real_body.contains("ROLE-MAIL"), "{real_body}");
        assert!(!real_body.contains("OTHER-MAIL"), "{real_body}");
        let list = push(&mut imap, "A5 LIST \"\" \"*\"\r\n");
        let inbox_rows = list
            .lines()
            .filter(|line| line.starts_with("* LIST") && line.contains("INBOX"))
            .count();
        assert_eq!(inbox_rows, 1, "{list}");
        assert!(
            list.contains("* LIST (\\HasNoChildren) \"/\" a"),
            "the named mailbox keeps a selectable name: {list}"
        );
        let named = push(&mut imap, "A6 SELECT a\r\n");
        assert!(!named.contains("no mailbox"), "{named}");
        let named_body = push(&mut imap, "A7 FETCH 1 BODY[]\r\n");
        assert!(named_body.contains("OTHER-MAIL"), "{named_body}");
        assert!(!named_body.contains("ROLE-MAIL"), "{named_body}");
    }

    #[test]
    fn select_inbox_opens_the_only_mailbox_named_inbox() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[MailboxRow {
                id: "box".to_string(),
                name: "Inbox".to_string(),
                role: None,
                parent: None,
            }],
        );
        commit_mail(&store, "box", "s1", b"Subject: Z\r\n\r\nNAMED-MAIL\r\n");
        let mut imap = Session::authenticated(store, accounts());
        let list = push(&mut imap, "A1 LIST \"\" \"*\"\r\n");
        assert!(list.contains("INBOX"), "{list}");
        assert!(list.contains("A1 OK"), "{list}");
        let selected = push(&mut imap, "A2 SELECT INBOX\r\n");
        assert!(!selected.contains("no mailbox"), "{selected}");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let body = push(&mut imap, "A3 FETCH 1 BODY[]\r\n");
        assert!(body.contains("NAMED-MAIL"), "{body}");
        let lower = push(&mut imap, "A4 LIST \"\" \"inbox\"\r\n");
        assert!(lower.contains("INBOX"), "{lower}");
        let mixed = push(&mut imap, "A5 LIST \"\" \"InBoX\"\r\n");
        assert!(mixed.contains("INBOX"), "{mixed}");
    }

    #[test]
    fn list_hides_inbox_when_two_named_inboxes_have_no_role() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                MailboxRow {
                    id: "a".to_string(),
                    name: "Inbox".to_string(),
                    role: None,
                    parent: None,
                },
                MailboxRow {
                    id: "b".to_string(),
                    name: "INBOX".to_string(),
                    role: None,
                    parent: None,
                },
            ],
        );
        let mut imap = Session::authenticated(store, accounts());
        let list = push(&mut imap, "A1 LIST \"\" \"*\"\r\n");
        let inbox_rows = list
            .lines()
            .filter(|line| line.starts_with("* LIST") && line.contains("INBOX"))
            .count();
        assert_eq!(inbox_rows, 0, "{list}");
        assert!(list.contains("* LIST (\\HasNoChildren) \"/\" a"), "{list}");
        assert!(list.contains("* LIST (\\HasNoChildren) \"/\" b"), "{list}");
        let selected = push(&mut imap, "A2 SELECT INBOX\r\n");
        assert!(selected.contains("no mailbox"), "{selected}");
        let named = push(&mut imap, "A3 SELECT a\r\n");
        assert!(named.contains("[READ-ONLY]"), "{named}");
        assert!(!named.contains("no mailbox"), "{named}");
    }

    #[test]
    fn list_shows_has_children_and_the_archive_role() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                MailboxRow {
                    id: "arc".to_string(),
                    name: "Archive".to_string(),
                    role: Some(MailboxRole::Archive),
                    parent: None,
                },
                MailboxRow {
                    id: "y".to_string(),
                    name: "2025".to_string(),
                    role: None,
                    parent: Some("arc".to_string()),
                },
                MailboxRow {
                    id: "s".to_string(),
                    name: "Sent".to_string(),
                    role: Some(MailboxRole::Sent),
                    parent: None,
                },
                MailboxRow {
                    id: "j".to_string(),
                    name: "Junk".to_string(),
                    role: Some(MailboxRole::Junk),
                    parent: None,
                },
                MailboxRow {
                    id: "t".to_string(),
                    name: "Trash".to_string(),
                    role: Some(MailboxRole::Trash),
                    parent: None,
                },
            ],
        );
        let mut imap = Session::authenticated(store, accounts());
        let list = push(&mut imap, "A1 LIST \"\" \"*\"\r\n");
        assert!(
            list.contains("* LIST (\\HasChildren \\Archive) \"/\" Archive"),
            "{list}"
        );
        assert!(
            list.contains("* LIST (\\HasNoChildren) \"/\" Archive/2025"),
            "{list}"
        );
        assert!(
            list.contains("* LIST (\\HasNoChildren \\Sent) \"/\" Sent"),
            "{list}"
        );
        assert!(
            list.contains("* LIST (\\HasNoChildren \\Junk) \"/\" Junk"),
            "{list}"
        );
        assert!(
            list.contains("* LIST (\\HasNoChildren \\Trash) \"/\" Trash"),
            "{list}"
        );
        let one = push(&mut imap, "A2 LIST \"\" \"%\"\r\n");
        assert!(one.contains("\\HasChildren"), "{one}");
        assert!(one.contains("\\Archive"), "{one}");
        assert!(!one.contains("Archive/2025"), "{one}");
        let lsub = push(&mut imap, "A3 LSUB \"\" \"Archive\"\r\n");
        assert!(
            lsub.contains("* LSUB (\\HasChildren \\Archive) \"/\" Archive"),
            "{lsub}"
        );
    }

    #[test]
    fn list_uses_the_next_free_number_when_that_leaf_exists() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                MailboxRow {
                    id: "m".to_string(),
                    name: "Sent".to_string(),
                    role: None,
                    parent: None,
                },
                MailboxRow {
                    id: "a".to_string(),
                    name: "Sent".to_string(),
                    role: None,
                    parent: None,
                },
                MailboxRow {
                    id: "b".to_string(),
                    name: "Sent (2)".to_string(),
                    role: None,
                    parent: None,
                },
            ],
        );
        commit_mail(&store, "m", "s1", b"Subject: M\r\n\r\nSECOND-SENT\r\n");
        commit_mail(&store, "b", "s2", b"Subject: B\r\n\r\nTAKEN-TWO\r\n");
        let mut imap = Session::authenticated(store, accounts());
        let list = push(&mut imap, "A1 LIST \"\" \"*\"\r\n");
        let sent_two = list
            .lines()
            .filter(|line| line.starts_with("* LIST") && line.contains("Sent (2)"))
            .count();
        assert_eq!(sent_two, 1, "{list}");
        let selected = push(&mut imap, "A2 SELECT \"Sent (3)\"\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains("no mailbox"), "{selected}");
        let body = push(&mut imap, "A3 FETCH 1 BODY[]\r\n");
        assert!(body.contains("SECOND-SENT"), "{body}");
        assert!(!body.contains("TAKEN-TWO"), "{body}");
        let taken = push(&mut imap, "A4 SELECT \"Sent (2)\"\r\n");
        assert!(taken.contains("[READ-ONLY]"), "{taken}");
        let taken_body = push(&mut imap, "A5 FETCH 1 BODY[]\r\n");
        assert!(taken_body.contains("TAKEN-TWO"), "{taken_body}");
        assert!(!taken_body.contains("SECOND-SENT"), "{taken_body}");
    }

    #[test]
    fn a_sync_literal_select_opens_eacute() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let plus = push(&mut imap, "A1 SELECT {5}\r\n");
        assert_eq!(plus, "+ continue\r\n");
        let selected = push(&mut imap, "&AOk-\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains("no mailbox"), "{selected}");
        assert!(!selected.contains("BAD"), "{selected}");
        let body = push(&mut imap, "A2 FETCH 1 BODY[]\r\n");
        assert!(body.contains("E-MAIL"), "{body}");
        assert!(!body.contains("INBOX-MAIL"), "{body}");
    }

    #[test]
    fn a_sync_literal_name_is_accepted_on_each_read_command() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let examine = literal_name(&mut imap, "A1 EXAMINE {5}\r\n", "&AOk-\r\n");
        assert!(examine.contains("[READ-ONLY]"), "{examine}");
        assert!(!examine.contains("no mailbox"), "{examine}");
        let list = literal_name(&mut imap, "A2 LIST \"\" {5}\r\n", "&AOk-\r\n");
        assert!(list.contains("&AOk-"), "{list}");
        assert!(list.contains("A2 OK"), "{list}");
        let lsub = literal_name(&mut imap, "A3 LSUB \"\" {5}\r\n", "&AOk-\r\n");
        assert!(lsub.contains("&AOk-"), "{lsub}");
        assert!(lsub.contains("A3 OK"), "{lsub}");
        let status = literal_name(&mut imap, "A4 STATUS {5}\r\n", "&AOk- (MESSAGES)\r\n");
        assert!(status.contains("&AOk-"), "{status}");
        assert!(status.contains("MESSAGES"), "{status}");
        assert!(status.contains("A4 OK"), "{status}");
        assert_eq!(push(&mut imap, "A5 LIST {0}\r\n"), "+ continue\r\n");
        assert_eq!(push(&mut imap, " {5}\r\n"), "+ continue\r\n");
        let listed = push(&mut imap, "&AOk-\r\n");
        assert!(listed.contains("&AOk-"), "{listed}");
        assert!(listed.contains("A5 OK"), "{listed}");
    }

    #[test]
    fn a_padded_sync_literal_selects_sent() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row(), sent_row()]);
        commit_mail(&store, "sent", "s1", b"Subject: S\r\n\r\nSENT-MAIL\r\n");
        let mut imap = Session::authenticated(store, accounts());
        let selected = literal_name(&mut imap, "A1 SELECT {04}\r\n", "Sent\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains("no mailbox"), "{selected}");
        let body = push(&mut imap, "A2 FETCH 1 BODY[]\r\n");
        assert!(body.contains("SENT-MAIL"), "{body}");
    }

    #[test]
    fn a_literal_inbox_opens_the_role_inbox() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let selected = literal_name(&mut imap, "A1 SELECT {5}\r\n", "INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let body = push(&mut imap, "A2 FETCH 1 BODY[]\r\n");
        assert!(body.contains("INBOX-MAIL"), "{body}");
        assert!(!body.contains("E-MAIL"), "{body}");
    }

    #[test]
    fn a_bad_literal_encoding_returns_no() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let reply = literal_name(&mut imap, "A1 SELECT {4}\r\n", "&AOk\r\n");
        assert!(reply.contains("A1 NO"), "{reply}");
        assert!(reply.contains("bad encoding"), "{reply}");
        assert!(!reply.contains("E-MAIL"), "{reply}");
        let selected = push(&mut imap, "A2 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
    }

    #[test]
    fn a_short_literal_waits_without_a_second_plus() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 SELECT {5}\r\n"), "+ continue\r\n");
        let mid = push(&mut imap, "&AO");
        assert!(mid.is_empty(), "{mid}");
        let selected = push(&mut imap, "k-\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains('+'), "{selected}");
    }

    #[test]
    fn a_complete_sync_literal_does_not_ask_again() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let selected = push(&mut imap, "A1 SELECT {5}\r\n&AOk-\r\nA2 NOOP\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(selected.contains("A2 OK"), "{selected}");
        assert!(!selected.starts_with('+'), "{selected}");
    }

    #[test]
    fn a_long_mailbox_literal_stays_a_rejected_sync_literal() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let reply = push(&mut imap, "A1 SELECT {1025}\r\nA2 NOOP\r\n");
        assert!(reply.contains("A1 BAD"), "{reply}");
        assert!(reply.contains("literal"), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
        assert!(!reply.contains("E-MAIL"), "{reply}");
    }

    #[test]
    fn a_write_literal_stays_read_only() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let reply = push(&mut imap, "A1 APPEND INBOX {5}\r\nA2 NOOP\r\n");
        assert!(reply.contains("A1 NO"), "{reply}");
        assert!(reply.contains("[READ-ONLY]"), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
        assert!(!reply.contains("E-MAIL"), "{reply}");
    }

    #[test]
    fn a_literal_that_is_not_a_mailbox_name_stays_bad() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let reply = push(&mut imap, "A1 SEARCH TEXT {4}\r\nA2 NOOP\r\n");
        assert!(reply.contains("A1 BAD"), "{reply}");
        assert!(reply.contains("literal"), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
        let nonsync = push(&mut imap, "A3 SELECT {4+}\r\nSent\r\nA4 NOOP\r\n");
        assert!(nonsync.contains("A3 BAD"), "{nonsync}");
        assert!(nonsync.contains("A4 OK"), "{nonsync}");
        assert!(!nonsync.contains('+'), "{nonsync}");
        assert!(!nonsync.contains("E-MAIL"), "{nonsync}");
        let extra = push(&mut imap, "A5 SELECT INBOX {4}\r\nA6 NOOP\r\n");
        assert!(extra.contains("A5 BAD"), "{extra}");
        assert!(extra.contains("literal"), "{extra}");
        assert!(extra.contains("A6 OK"), "{extra}");
        assert!(!extra.contains('+'), "{extra}");
        let create = push(&mut imap, "A7 CREATE {4}\r\nA8 NOOP\r\n");
        assert!(create.contains("A7 NO"), "{create}");
        assert!(create.contains("[READ-ONLY]"), "{create}");
        assert!(create.contains("A8 OK"), "{create}");
        assert!(!create.contains('+'), "{create}");
    }

    #[test]
    fn a_rejected_sync_literal_after_an_accepted_one_keeps_the_next_command() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 LIST {1}\r\n"), "+ continue\r\n");
        let bad = push(&mut imap, "X {1025}\r\n");
        assert!(bad.contains("A1 BAD"), "{bad}");
        assert!(bad.contains("literal"), "{bad}");
        assert!(!bad.contains('+'), "{bad}");
        let next = push(&mut imap, "A2 NOOP\r\n");
        assert!(next.contains("A2 OK"), "{next}");
    }

    #[test]
    fn a_failed_mailbox_command_does_not_run_the_literal_body() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        let reply = push(&mut imap, "A1 SELECT {14}\r\nA2 NOOP\r\nXXXX {3}\r\n");
        assert!(!reply.contains("A2 OK"), "{reply}");
        assert!(!reply.contains("noop"), "{reply}");
    }

    #[test]
    fn a_failed_mailbox_command_keeps_the_same_buffer_tail() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 SELECT {5}\r\n"), "+ continue\r\n");
        let reply = push(&mut imap, "INBOX {100}\r\nA2 NOOP\r\n");
        assert!(reply.contains("A1 BAD"), "{reply}");
        assert!(reply.contains("literal"), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
    }

    #[test]
    fn a_rejected_sync_literal_keeps_the_next_command_at_every_length() {
        let mut missed = Vec::new();
        for length in [0, 4, 9, 14, 100, 1024, 1025] {
            let mut imap = Session::authenticated(eacute_store(), accounts());
            let plus = push(&mut imap, "A1 SELECT {5}\r\n");
            let reply = push(&mut imap, &format!("INBOX {{{length}}}\r\nA2 NOOP\r\n"));
            let kept = plus == "+ continue\r\n"
                && reply.contains("A1 BAD")
                && reply.contains("A2 OK")
                && !reply.contains('+');
            if !kept {
                missed.push(format!("{length} plus={plus:?} reply={reply:?}"));
            }
        }
        assert!(missed.is_empty(), "{missed:?}");
    }

    #[test]
    fn a_list_atom_keeps_the_next_command() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 LIST {3}\r\n"), "+ continue\r\n");
        let reply = push(&mut imap, "ABC * {0}\r\nA2 NOOP\r\n");
        assert!(reply.contains("A1 BAD"), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
    }

    #[test]
    fn a_list_atom_keeps_a_following_status() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 LIST {3}\r\n"), "+ continue\r\n");
        let reply = push(&mut imap, "ABC * {8}\r\nA2 STATUS INBOX (MESSAGES)\r\n");
        assert!(reply.contains("A2 "), "{reply}");
        assert!(!reply.contains('+'), "{reply}");
    }

    #[test]
    fn a_nul_in_a_mailbox_literal_is_not_a_command() {
        let mut imap = Session::authenticated(eacute_store(), accounts());
        assert_eq!(push(&mut imap, "A1 SELECT {3}\r\n"), "+ continue\r\n");
        let reply = String::from_utf8_lossy(&imap.push(b"A\0B\r\nA2 NOOP\r\n")).into_owned();
        assert!(!reply.contains("E-MAIL"), "{reply}");
        assert!(reply.contains("A2 OK"), "{reply}");
    }

    #[test]
    fn list_encodes_eacute_and_select_of_that_form_opens_it() {
        let store = open_store();
        commit_rows(
            &store,
            "acct",
            "s0",
            &[
                inbox_row(),
                MailboxRow {
                    id: "e".to_string(),
                    name: "é".to_string(),
                    role: None,
                    parent: None,
                },
            ],
        );
        commit_mail(&store, "inbox", "s1", b"Subject: I\r\n\r\nINBOX-MAIL\r\n");
        commit_mail(&store, "e", "s2", b"Subject: E\r\n\r\nE-MAIL\r\n");
        let mut imap = Session::authenticated(store, accounts());
        let list = push(&mut imap, "A1 LIST \"\" \"*\"\r\n");
        assert!(list.contains("&AOk-"), "{list}");
        assert!(!list.contains('é'), "{list}");
        let selected = push(&mut imap, "A2 SELECT &AOk-\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert!(!selected.contains("no mailbox"), "{selected}");
        let body = push(&mut imap, "A3 FETCH 1 BODY[]\r\n");
        assert!(body.contains("E-MAIL"), "{body}");
        assert!(!body.contains("INBOX-MAIL"), "{body}");
        let lsub = push(&mut imap, "A4 LSUB \"\" &AOk-\r\n");
        assert!(lsub.contains("&AOk-"), "{lsub}");
        assert!(lsub.contains("A4 OK"), "{lsub}");
        let status = push(&mut imap, "A5 STATUS &AOk- (MESSAGES)\r\n");
        assert!(status.contains("&AOk-"), "{status}");
        assert!(status.contains("MESSAGES"), "{status}");
        assert!(status.contains("A5 OK"), "{status}");
        assert!(!status.contains('é'), "{status}");
        let examine = push(&mut imap, "A6 EXAMINE &AOk-\r\n");
        assert!(examine.contains("[READ-ONLY]"), "{examine}");
        assert!(!examine.contains("no mailbox"), "{examine}");
    }

    #[test]
    fn a_bad_mailbox_encoding_returns_no() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        let mut imap = Session::authenticated(store, accounts());
        let lines = [
            "A1 SELECT &AOk\r\n",
            "A2 EXAMINE &\r\n",
            "A3 LIST \"\" &AOk\r\n",
            "A4 LSUB \"\" &\r\n",
            "A5 STATUS &AOk (MESSAGES)\r\n",
            "A6 SELECT &2AA-\r\n",
            "A7 LIST & Sent\r\n",
            "A8 SELECT &AOk-&AOk-\r\n",
        ];
        for line in lines {
            let reply = push(&mut imap, line);
            let tag = line.split_whitespace().next().unwrap_or(line);
            assert!(
                reply.contains(&format!("{tag} NO")) && reply.contains("bad encoding"),
                "{line} -> {reply}"
            );
        }
        let selected = push(&mut imap, "A9 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
    }

    #[test]
    fn search_seen_does_not_match_keyword_seen() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        let state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[
                    mail_in("A", &[r"\Seen"], b"Subject: One\r\n\r\nseen\r\n"),
                    mail_in("B", &["Seen"], b"Subject: Two\r\n\r\nkeyword\r\n"),
                ],
                &state,
            )
            .expect("mail");
        let mut imap = Session::authenticated(store, accounts());
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let seen = push(&mut imap, "A2 SEARCH SEEN\r\n");
        assert_eq!(search_line(&seen), "* SEARCH 1", "{seen}");
        let keyword = push(&mut imap, "A3 SEARCH KEYWORD Seen\r\n");
        assert_eq!(search_line(&keyword), "* SEARCH 2", "{keyword}");
        let lower = push(&mut imap, "A4 SEARCH KEYWORD seen\r\n");
        assert_eq!(search_line(&lower), "* SEARCH 2", "{lower}");
        let unseen = push(&mut imap, "A5 SEARCH UNSEEN\r\n");
        assert_eq!(search_line(&unseen), "* SEARCH 2", "{unseen}");
    }

    #[test]
    fn body_fetch_reads_a_blob_only_inside_the_sequence_set() {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        let state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[
                    mail_in("A", &[], b"Subject: One\r\n\r\nfirst-body\r\n"),
                    mail_in("B", &[], b"Subject: Two\r\n\r\nsecond-body\r\n"),
                    mail_in("C", &[], b"Subject: Three\r\n\r\nthird-body\r\n"),
                ],
                &state,
            )
            .expect("mail");
        let hits = Arc::new(AtomicUsize::new(0));
        let mut imap = Session::authenticated(BlobCount::new(store, Arc::clone(&hits)), accounts());
        let selected = push(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let flags = push(&mut imap, "A2 FETCH 1:3 FLAGS\r\n");
        assert!(flags.contains("A2 OK"), "{flags}");
        assert!(flags.contains("FLAGS"), "{flags}");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let one = push(&mut imap, "A3 FETCH 2 BODY[]\r\n");
        assert_eq!(body_hits(&one), 1, "{one}");
        assert!(one.contains("A3 OK"), "{one}");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "{one}");
        let uids = push(&mut imap, "A4 FETCH 1 (UID)\r\n");
        assert!(uids.contains("A4 OK"), "{uids}");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "{uids}");
        let uid = uid_text(&uids);
        let by_uid = push(&mut imap, &format!("A5 UID FETCH {uid} BODY[]\r\n"));
        assert_eq!(body_hits(&by_uid), 1, "{by_uid}");
        assert!(by_uid.contains("A5 OK"), "{by_uid}");
        assert_eq!(hits.load(Ordering::SeqCst), 2, "{by_uid}");
        let all = push(&mut imap, "A6 FETCH 1:* BODY[]\r\n");
        assert_eq!(body_hits(&all), 3, "{all}");
        assert!(all.contains("A6 OK"), "{all}");
        assert_eq!(hits.load(Ordering::SeqCst), 5, "{all}");
    }

    fn body_hits(text: &str) -> usize {
        ["first-body", "second-body", "third-body"]
            .into_iter()
            .filter(|body| text.contains(body))
            .count()
    }

    fn uid_text(text: &str) -> String {
        let line = text.lines().find(|line| line.contains("UID")).expect("uid");
        line.split("UID")
            .nth(1)
            .expect("uid field")
            .split_whitespace()
            .next()
            .expect("uid number")
            .trim_end_matches(')')
            .to_string()
    }

    #[test]
    fn a_departed_message_is_expunge_for_its_old_sequence() {
        let store = two_message_store();
        let mut client = Session::authenticated(store.clone(), accounts());
        let mut idle = Session::authenticated(store.clone(), accounts());
        let selected = push(&mut client, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        push(&mut idle, "B1 SELECT INBOX\r\n");
        let idling = push(&mut idle, "B2 IDLE\r\n");
        assert!(idling.contains("idling"), "{idling}");
        let uid = leave_the_first_uid(&store);
        let open = peekbox_store::read_mailbox(&store, "acct", "inbox", None).expect("open");
        assert_eq!(open.entries.len(), 1);
        assert_eq!(open.entries[0].uid, uid);
        assert_eq!(open.uidvalidity, 1);
        let noop = push(&mut client, "A2 NOOP\r\n");
        assert!(noop.contains("* 1 EXPUNGE"), "{noop}");
        assert!(noop.contains("A2 OK"), "{noop}");
        assert!(!noop.contains("UIDNEXT"), "{noop}");
        let poll = String::from_utf8(idle.poll_idle()).expect("utf8");
        assert!(poll.contains("* 1 EXPUNGE"), "{poll}");
        assert!(!poll.contains(" NO "), "{poll}");
        let fetched = push(&mut client, "A3 FETCH 1 (UID)\r\n");
        assert!(fetched.contains(&format!("UID {uid}")), "{fetched}");
        assert!(fetched.contains("A3 OK"), "{fetched}");
        let denied = push(&mut client, "A4 EXPUNGE\r\n");
        assert!(denied.contains("NO [READ-ONLY]"), "{denied}");
        let quiet = push(&mut client, "A5 NOOP\r\n");
        assert!(!quiet.contains("EXPUNGE"), "{quiet}");
        assert!(quiet.contains("A5 OK"), "{quiet}");
    }

    #[test]
    fn the_only_message_leaves_and_noop_expunges() {
        let store = mailbox();
        let mut client = Session::authenticated(store.clone(), accounts());
        let selected = push(&mut client, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        plant_kept(&store, &[]);
        let noop = push(&mut client, "A2 NOOP\r\n");
        assert!(noop.contains("* 1 EXPUNGE"), "{noop}");
        assert!(noop.contains("A2 OK"), "{noop}");
        assert!(!noop.contains("NO"), "{noop}");
    }

    #[test]
    fn fetch_expunges_the_first_message_and_keeps_the_uid() {
        let store = two_message_store();
        let mut client = Session::authenticated(store.clone(), accounts());
        let selected = push(&mut client, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let uid = plant_kept(&store, &["B"]);
        let fetched = push(&mut client, "C3 FETCH 1:* (UID FLAGS)\r\n");
        assert!(fetched.contains("* 1 EXPUNGE"), "{fetched}");
        assert!(fetched.contains(&uid.to_string()), "{fetched}");
        assert!(fetched.contains("C3 OK"), "{fetched}");
        assert!(!fetched.contains("NO"), "{fetched}");
    }

    fn plant_kept(store: &MemoryStore, keep: &[&str]) -> u32 {
        let view = peekbox_store::read_mailbox(store, "acct", "inbox", None).expect("view");
        let entries: Vec<_> = view
            .entries
            .iter()
            .filter(|entry| keep.contains(&entry.jmap_id.as_str()))
            .cloned()
            .collect();
        let uid = entries.first().map(|entry| entry.uid).unwrap_or(0);
        let seq = store
            .list_manifests("acct", "inbox")
            .expect("list")
            .iter()
            .filter_map(|key| key::parse_manifest_key(key).map(|parsed| parsed.seq))
            .max()
            .unwrap_or(0)
            + 1;
        let state = JmapState::new("s9", "m", "c", "a").expect("state");
        let snap = Manifest {
            v: 1,
            seq,
            parent: view.seq,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "inbox".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(state.clone()),
            entries: entries.clone(),
        };
        let confirm = Manifest {
            v: 1,
            seq: seq + 1,
            parent: seq,
            kind: Kind::Confirm,
            account: "acct".to_string(),
            mailbox: "inbox".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(state),
            entries,
        };
        for manifest in [snap, confirm] {
            let body = manifest.canonical().expect("body");
            let key = key::manifest_key("", "acct", "inbox", manifest.seq, &hash16(&body));
            store.plant(&key, &body);
        }
        uid
    }

    #[test]
    fn the_second_expunge_uses_the_sequence_that_remains() {
        let store = three_message_store();
        let mut client = Session::authenticated(store.clone(), accounts());
        let selected = push(&mut client, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let uid = keep_only(&store, "B");
        let open = peekbox_store::read_mailbox(&store, "acct", "inbox", None).expect("open");
        assert_eq!(open.entries.len(), 1);
        assert_eq!(open.entries[0].uid, uid);
        let noop = push(&mut client, "A2 NOOP\r\n");
        let expunged: Vec<_> = noop
            .lines()
            .filter(|line| line.contains("EXPUNGE"))
            .collect();
        assert_eq!(expunged, ["* 1 EXPUNGE", "* 2 EXPUNGE"], "{noop}");
        assert!(noop.contains("A2 OK"), "{noop}");
        let fetched = push(&mut client, "A3 FETCH 1 (UID)\r\n");
        assert!(fetched.contains(&format!("UID {uid}")), "{fetched}");
        assert!(fetched.contains("A3 OK"), "{fetched}");
    }

    fn two_message_store() -> MemoryStore {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        let state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[
                    mail_in("A", &[], b"Subject: A\r\n\r\nfirst\r\n"),
                    mail_in("B", &[], b"Subject: B\r\n\r\nsecond\r\n"),
                ],
                &state,
            )
            .expect("mail");
        store
    }

    fn leave_the_first_uid(store: &MemoryStore) -> u32 {
        let view = peekbox_store::read_mailbox(store, "acct", "inbox", None).expect("view");
        let second = view
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "B")
            .expect("second")
            .clone();
        let uid = second.uid;
        let manifest = Manifest {
            v: 1,
            seq: view.seq.saturating_add(2).max(1),
            parent: 0,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "inbox".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(JmapState::new("s9", "m", "c", "a").expect("state")),
            entries: vec![second],
        };
        let body = manifest.canonical().expect("body");
        let key = key::manifest_key("", "acct", "inbox", manifest.seq, &hash16(&body));
        for old in store.reader_keys() {
            if old.contains("manifests/") {
                store.hide_key(&old);
            }
        }
        store.plant(&key, &body);
        uid
    }

    fn three_message_store() -> MemoryStore {
        let store = open_store();
        commit_rows(&store, "acct", "s0", &[inbox_row()]);
        let state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[
                    mail_in("A", &[], b"Subject: A\r\n\r\nfirst\r\n"),
                    mail_in("B", &[], b"Subject: B\r\n\r\nsecond\r\n"),
                    mail_in("C", &[], b"Subject: C\r\n\r\nthird\r\n"),
                ],
                &state,
            )
            .expect("mail");
        store
    }

    fn keep_only(store: &MemoryStore, id: &str) -> u32 {
        let view = peekbox_store::read_mailbox(store, "acct", "inbox", None).expect("view");
        let kept = view
            .entries
            .iter()
            .find(|entry| entry.jmap_id == id)
            .expect("kept")
            .clone();
        let uid = kept.uid;
        let manifest = Manifest {
            v: 1,
            seq: view.seq.saturating_add(2).max(1),
            parent: 0,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "inbox".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(JmapState::new("s9", "m", "c", "a").expect("state")),
            entries: vec![kept],
        };
        let body = manifest.canonical().expect("body");
        let key = key::manifest_key("", "acct", "inbox", manifest.seq, &hash16(&body));
        for old in store.reader_keys() {
            if old.contains("manifests/") {
                store.hide_key(&old);
            }
        }
        store.plant(&key, &body);
        uid
    }
}
