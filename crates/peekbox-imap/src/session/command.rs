//! Read-only command replies. Each reply uses one store snapshot.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use imap_codec::imap_types::command::{Command, CommandBody};
use imap_codec::imap_types::core::{Charset, IString, NString, QuotedChar, Tag};
use imap_codec::imap_types::extensions::namespace::Namespace;
use imap_codec::imap_types::flag::{Flag, FlagNameAttribute};
use imap_codec::imap_types::mailbox::{ListMailbox, Mailbox};
use imap_codec::imap_types::response::{Code, Data};
use imap_codec::imap_types::status::{StatusDataItem, StatusDataItemName};
use peekbox_store::view::VisibleView;
use peekbox_store::ReadStore;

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
        if is_write(command.body.name()) {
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
        match self.exists_result() {
            Ok(bytes) => finish(tag, bytes, "noop"),
            Err(()) => wire::no(tag, None, "store"),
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
        let Ok(boxes) = names::list_boxes(&self.store, &self.accounts) else {
            return wire::no(tag, None, "store");
        };
        let Some(hit) = names::find(&boxes, &asked) else {
            return wire::no(tag, None, "no mailbox");
        };
        let Ok(view) = mail::load_view(&self.store, &hit.account, &hit.id, None) else {
            return wire::no(tag, None, "store");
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
        let Ok(boxes) = names::list_boxes(&self.store, &self.accounts) else {
            return wire::no(tag, None, "store");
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
        let Ok(boxes) = names::list_boxes(&self.store, &self.accounts) else {
            return wire::no(tag, None, "store");
        };
        let Some(hit) = names::find(&boxes, &names::mailbox_text(mailbox)) else {
            return wire::no(tag, None, "no mailbox");
        };
        let pin = self.pin_of(&hit.account, &hit.id);
        let Ok(view) = mail::load_view(&self.store, &hit.account, &hit.id, pin.as_ref()) else {
            return wire::no(tag, None, "store");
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
        let Ok(mails) = mail::load_mails(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
        ) else {
            return wire::no(tag, None, "store");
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
        let Ok(mails) = mail::load_mails(
            &self.store,
            &selected.account,
            &selected.mailbox_id,
            Some(&selected.pin),
        ) else {
            return wire::no(tag, None, "store");
        };
        finish(
            tag,
            wire::data_line(Data::Search(search::hits(&mails, criteria, uid))),
            "search",
        )
    }

    pub(super) fn exists_result(&mut self) -> Result<Vec<u8>, ()> {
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
