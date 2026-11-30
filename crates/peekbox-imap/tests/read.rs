mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use peekbox_imap::Session;
use peekbox_store::{read_mailbox, CommitStore, Error, MailboxList, MemoryStore, ReadStore};

use common::{
    accounts, cmd, mail, must_contain, session, state, text_of, two_account_store, two_mail_store,
    DATE_A, DATE_B,
};

#[test]
fn fetch_uses_the_stored_uid_and_does_not_set_seen() {
    let store = two_mail_store();
    let view = read_mailbox(&store, "acct", "inbox", None).expect("view");
    let uid = view
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "A")
        .expect("A")
        .uid;
    assert_eq!(uid, 1);
    let kept = store.clone();
    let mut imap = session(store);
    must_contain(&cmd(&mut imap, "A1 SELECT INBOX\r\n"), "[READ-ONLY]");
    let fetched = cmd(&mut imap, "A2 FETCH 1 (UID FLAGS BODY[])\r\n");
    must_contain(&fetched, &format!("UID {uid}"));
    assert!(!fetched.contains("\\Seen"), "{fetched}");
    let flags = cmd(&mut imap, "A3 FETCH 1 FLAGS\r\n");
    assert!(!flags.contains("\\Seen"), "{flags}");
    let again = read_mailbox(&kept, "acct", "inbox", None).expect("again");
    assert!(again
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "A")
        .expect("A")
        .flags
        .is_empty());
}

#[test]
fn fetch_reports_size_date_and_envelope() {
    let store = two_mail_store();
    let view = read_mailbox(&store, "acct", "inbox", None).expect("view");
    let size = view
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "A")
        .expect("A")
        .size;
    let mut imap = session(store);
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    let fetched = cmd(
        &mut imap,
        "A2 FETCH 1 (RFC822.SIZE INTERNALDATE ENVELOPE)\r\n",
    );
    must_contain(&fetched, &format!("RFC822.SIZE {size}"));
    must_contain(&fetched, "27-Nov-2026");
    must_contain(&fetched, "Hello");
    must_contain(&fetched, "ada");
}

#[test]
fn envelope_keeps_a_greater_than_in_the_name() {
    let store = common::open_store();
    common::commit_list(&store, "acct", "m0");
    let _ = store
        .commit_mailbox(
            "acct",
            "inbox",
            &[
                mail(
                    "A",
                    &[],
                    DATE_A,
                    b"From: a>b <a@b.com>\r\nSubject: Hi\r\n\r\nbody\r\n",
                ),
                mail(
                    "B",
                    &[],
                    DATE_A,
                    b"From: a>b <a@b.com\r\nSubject: Hi\r\n\r\nbody\r\n",
                ),
            ],
            &state("s1"),
        )
        .expect("mail");
    let mut imap = session(store);
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    let fetched = cmd(&mut imap, "A2 FETCH 1 (ENVELOPE)\r\n");
    must_contain(&fetched, "(\"a>b\" NIL \"a\" \"b.com\")");
    must_contain(&fetched, "A2 OK");
    let open = cmd(&mut imap, "A3 FETCH 2 (ENVELOPE)\r\n");
    must_contain(&open, "A3 OK");
    assert!(!open.contains("b.com"), "{open}");
}

#[test]
fn partial_body_uses_the_slice() {
    let mut imap = session(common::partial_store());
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    let fetched = cmd(&mut imap, "A2 FETCH 1 BODY[]<2.2>\r\n");
    must_contain(&fetched, "cd");
    let peek = cmd(&mut imap, "A3 FETCH 1 BODY.PEEK[]\r\n");
    must_contain(&peek, "abcdef");
    assert!(!peek.contains("\\Seen"), "{peek}");
}

#[test]
fn search_matches_flags_text_dates_and_charset() {
    let store = two_mail_store();
    let view = read_mailbox(&store, "acct", "inbox", None).expect("view");
    let uid_b = view
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "B")
        .expect("B")
        .uid;
    let size_b = view
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "B")
        .expect("B")
        .size;
    let mut imap = session(store);
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    assert_search(&cmd(&mut imap, "A2 SEARCH ALL\r\n"), "1 2");
    assert_search(&cmd(&mut imap, "A3 SEARCH UNSEEN\r\n"), "1");
    assert_search(&cmd(&mut imap, "A4 SEARCH SEEN\r\n"), "2");
    assert_search(&cmd(&mut imap, "A5 SEARCH BODY body\r\n"), "1");
    assert_search(&cmd(&mut imap, "A6 SEARCH HEADER subject hello\r\n"), "1");
    assert_search(
        &cmd(&mut imap, &format!("A7 SEARCH LARGER {size_b}\r\n")),
        "1",
    );
    assert_search(&cmd(&mut imap, "A8 SEARCH NOT SEEN\r\n"), "1");
    assert_search(&cmd(&mut imap, "A9 SEARCH OR SEEN UNSEEN\r\n"), "1 2");
    assert_search(&cmd(&mut imap, "B1 SEARCH CHARSET UTF-8 ALL\r\n"), "1 2");
    let bad = cmd(&mut imap, "B2 SEARCH CHARSET US-ASCII ALL\r\n");
    must_contain(&bad, "B2 NO");
    must_contain(&bad, "BADCHARSET");
    assert_search(&cmd(&mut imap, "B3 SEARCH SINCE 28-Nov-2026\r\n"), "2");
    assert_search(&cmd(&mut imap, "B4 SEARCH BEFORE 28-Nov-2026\r\n"), "1");
    assert_search(&cmd(&mut imap, "B5 SEARCH ON 27-Nov-2026\r\n"), "1");
    assert_search(
        &cmd(&mut imap, "B6 UID SEARCH SEEN\r\n"),
        &format!("{uid_b}"),
    );
}

fn assert_search(text: &str, ids: &str) {
    let line = text
        .lines()
        .find(|line| line.starts_with("* SEARCH"))
        .unwrap_or(text)
        .trim();
    assert_eq!(line, format!("* SEARCH {ids}"), "{text}");
}

#[test]
fn list_lsub_and_status_use_the_snapshot() {
    let store = two_mail_store();
    let view = read_mailbox(&store, "acct", "inbox", None).expect("view");
    let mut imap = session(store);
    let list = cmd(&mut imap, "A1 LIST \"\" *\r\n");
    must_contain(&list, "LIST");
    must_contain(&list, "INBOX");
    let lsub = cmd(&mut imap, "A2 LSUB \"\" *\r\n");
    must_contain(&lsub, "LSUB");
    must_contain(&lsub, "INBOX");
    let status = cmd(
        &mut imap,
        "A3 STATUS INBOX (MESSAGES RECENT UIDNEXT UIDVALIDITY UNSEEN)\r\n",
    );
    must_contain(&status, "MESSAGES 2");
    must_contain(&status, "RECENT 0");
    must_contain(&status, "UNSEEN 1");
    must_contain(&status, "UIDVALIDITY 1");
    must_contain(&status, &format!("UIDNEXT {}", view.uidnext));
}

#[test]
fn select_and_examine_are_read_only() {
    let store = two_mail_store();
    let view = read_mailbox(&store, "acct", "inbox", None).expect("view");
    let mut imap = session(store);
    let selected = cmd(&mut imap, "A1 SELECT inbox\r\n");
    must_contain(&selected, "[READ-ONLY]");
    must_contain(&selected, "EXISTS");
    must_contain(&selected, "0 RECENT");
    must_contain(&selected, &format!("UIDNEXT {}", view.uidnext));
    let examined = cmd(&mut imap, "A2 EXAMINE INBOX\r\n");
    must_contain(&examined, "[READ-ONLY]");
}

#[test]
fn noop_and_idle_report_exists_when_the_count_changes() {
    let store = two_mail_store();
    let writer = store.clone();
    let mut imap = session(store);
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    assert!(!cmd(&mut imap, "A2 NOOP\r\n").contains("EXISTS"));
    assert!(!cmd(&mut imap, "A3 CHECK\r\n").contains("EXISTS"));
    let _ = writer
        .commit_mailbox(
            "acct",
            "inbox",
            &[mail("C", &[], DATE_B, b"more\r\n")],
            &state("s2"),
        )
        .expect("commit");
    assert!(!cmd(&mut imap, "A4 CHECK\r\n").contains("EXISTS"));
    must_contain(&cmd(&mut imap, "A5 NOOP\r\n"), "EXISTS");
    must_contain(&cmd(&mut imap, "A6 IDLE\r\n"), "idling");
    assert!(imap.poll_idle().is_empty());
    let _ = writer
        .commit_mailbox(
            "acct",
            "inbox",
            &[mail("D", &[], DATE_A, b"d\r\n")],
            &state("s3"),
        )
        .expect("commit");
    must_contain(&text_of(&imap.poll_idle()), "EXISTS");
    must_contain(&cmd(&mut imap, "DONE\r\n"), "A6 OK");
}

#[test]
fn close_unselect_logout_and_unknown() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A2 CLOSE\r\n"), "A2 OK");
    must_contain(&cmd(&mut imap, "A3 FETCH 1 FLAGS\r\n"), "A3 BAD");
    cmd(&mut imap, "A4 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A5 UNSELECT\r\n"), "A5 OK");
    must_contain(&cmd(&mut imap, "A6 FETCH 1 FLAGS\r\n"), "A6 BAD");
    let bye = cmd(&mut imap, "A7 LOGOUT\r\n");
    must_contain(&bye, "* BYE");
    must_contain(&bye, "A7 OK");
    assert!(imap.logged_out());
    assert!(imap.push(b"A8 NOOP\r\n").is_empty());
    let mut fresh = session(two_mail_store());
    must_contain(&cmd(&mut fresh, "A1 FOOBAR\r\n"), "A1 BAD");
}

#[test]
fn writes_are_rejected_as_read_only() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    for line in [
        "B1 STORE 1 +FLAGS (\\Seen)\r\n",
        "B2 UID STORE 1 +FLAGS (\\Seen)\r\n",
        "B3 EXPUNGE\r\n",
        "B4 SUBSCRIBE INBOX\r\n",
        "B5 MOVE 1 INBOX\r\n",
    ] {
        must_contain(&cmd(&mut imap, line), "NO [READ-ONLY] read-only");
    }
}

#[test]
fn two_accounts_use_account_names() {
    let mut imap = accounts(
        two_account_store(),
        vec!["acct".to_string(), "other".to_string()],
    );
    let list = cmd(&mut imap, "A1 LIST \"\" *\r\n");
    must_contain(&list, "acct/INBOX");
    must_contain(&list, "other/INBOX");
    must_contain(&cmd(&mut imap, "A2 SELECT INBOX\r\n"), "A2 NO");
    must_contain(&cmd(&mut imap, "A3 SELECT acct/inbox\r\n"), "[READ-ONLY]");
}

#[test]
fn id_on_a_plain_session_matches_id_reply() {
    let mut plain = Session::plain(two_mail_store(), vec!["acct".to_string()]);
    let mut authed = session(two_mail_store());
    let got = plain.push(b"A1 ID NIL\r\n");
    let want = authed.push(b"A1 ID NIL\r\n");
    let text = text_of(&got);
    assert!(!text.contains("not authenticated"), "{text}");
    assert_eq!(got, want);
}

#[test]
fn id_namespace_and_hostile_bytes() {
    let mut imap = session(two_mail_store());
    must_contain(&cmd(&mut imap, "A1 ID NIL\r\n"), "peekbox");
    must_contain(&cmd(&mut imap, "A2 NAMESPACE\r\n"), "NAMESPACE");
    let samples: &[&[u8]] = &[
        b"",
        b"\0",
        b"\r\n",
        b"A1\r\n",
        b"\xff\xff\r\n",
        b"A9 NOOP",
        b"DONE\r\n",
    ];
    for sample in samples {
        let _ = imap.push(sample);
    }
    must_contain(&cmd(&mut imap, "B1 NOOP\r\n"), "B1 OK");
}

#[test]
fn a_sync_literal_keeps_the_next_command() {
    let mut split = session(two_mail_store());
    cmd(&mut split, "A1 SELECT INBOX\r\n");
    must_contain(&cmd(&mut split, "A2 SEARCH TEXT {4}\r\n"), "A2 BAD");
    let next = cmd(&mut split, "A3 NOOP\r\n");
    must_contain(&next, "A3 OK");
    assert!(!next.contains("OOP"), "{next}");

    let mut joined = session(two_mail_store());
    cmd(&mut joined, "A1 SELECT INBOX\r\n");
    let both = cmd(&mut joined, "A2 SEARCH TEXT {4}\r\nA3 NOOP\r\n");
    must_contain(&both, "A2 BAD");
    must_contain(&both, "A3 OK");
}

#[test]
fn padded_non_sync_literal_discards_the_body() {
    let mut padded = session(two_mail_store());
    let mut plain = session(two_mail_store());
    let padded_bad = padded.push(b"A1 SEARCH TEXT {05+}\r\n");
    let plain_bad = plain.push(b"A1 SEARCH TEXT {5+}\r\n");
    assert!(padded_bad.len() < 8192, "{}", padded_bad.len());
    assert_eq!(padded_bad, plain_bad);
    let next = text_of(&padded.push(b"hello\r\nA3 NOOP\r\n"));
    assert!(next.lines().any(|line| line.starts_with("A3 OK")), "{next}");
    assert_eq!(next, text_of(&plain.push(b"hello\r\nA3 NOOP\r\n")));

    let mut padded_append = session(two_mail_store());
    let mut plain_append = session(two_mail_store());
    let padded_no = padded_append.push(b"A1 APPEND INBOX {05+}\r\n");
    let plain_no = plain_append.push(b"A1 APPEND INBOX {5+}\r\n");
    assert_eq!(padded_no, plain_no);
    let append = text_of(&padded_no);
    must_contain(&append, "A1 NO");
    must_contain(&append, "READ-ONLY");
}

#[test]
fn a_padded_literal_with_a_body_matches_the_plain_header() {
    let mut plain = session(two_mail_store());
    let mut padded = session(two_mail_store());
    let plain_out = text_of(&plain.push(b"A1 SEARCH TEXT {5+}\r\nhello TEXT {5+}\r\n"));
    let padded_out = text_of(&padded.push(b"A1 SEARCH TEXT {05+}\r\nhello TEXT {5+}\r\n"));
    assert_eq!(plain_out, padded_out);
    assert!(!plain_out.contains("TEXT BAD"), "{plain_out}");
    let next = text_of(&padded.push(b"helloA3 NOOP\r\n"));
    assert!(!next.contains("A3 OK"), "{next}");
    assert!(!next.contains("helloA3"), "{next}");
}

#[test]
fn a_sync_literal_with_later_bytes_replies() {
    let mut search = session(two_mail_store());
    cmd(&mut search, "A1 SELECT INBOX\r\n");
    let both = cmd(&mut search, "A2 SEARCH TEXT {20}\r\nA3 NOOP\r\n");
    must_contain(&both, "A2 BAD");
    must_contain(&both, "A3 OK");
    let later = cmd(&mut search, "A4 NOOP\r\n");
    must_contain(&later, "A4 OK");

    let mut append = session(two_mail_store());
    cmd(&mut append, "A1 SELECT INBOX\r\n");
    let text = cmd(&mut append, "A2 APPEND INBOX {20}\r\nA3 NOOP\r\n");
    must_contain(&text, "A2 NO");
    must_contain(&text, "[READ-ONLY]");
    must_contain(&text, "A3 OK");
    let status = cmd(&mut append, "A5 STATUS INBOX (MESSAGES)\r\n");
    must_contain(&status, "MESSAGES 2");
}

#[test]
fn a_non_sync_body_is_not_a_command() {
    let mut nonsync = session(two_mail_store());
    cmd(&mut nonsync, "A0 SELECT INBOX\r\n");
    let hidden = cmd(&mut nonsync, "A1 NOOP {19+}\r\nA2 FETCH 1 RFC822\r\n");
    must_contain(&hidden, "A1 BAD");
    assert!(!hidden.contains("Body text"), "{hidden}");
    assert!(!hidden.contains("A2 OK"), "{hidden}");

    let mut sync = session(two_mail_store());
    cmd(&mut sync, "A0 SELECT INBOX\r\n");
    let fetched = cmd(&mut sync, "A1 NOOP {19}\r\nA2 FETCH 1 RFC822\r\n");
    must_contain(&fetched, "A1 BAD");
    must_contain(&fetched, "Body text");
    must_contain(&fetched, "A2 OK");
}

#[test]
fn a_complete_non_sync_literal_does_not_run_the_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    let text = cmd(&mut imap, "A2 SEARCH TEXT {5+}\r\nhello\r\nA3 NOOP\r\n");
    must_contain(&text, "A2 BAD");
    must_contain(&text, "A3 OK");
    assert!(!text.contains("* SEARCH"), "{text}");
}

#[test]
fn the_open_literal_is_the_last_header() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let first = cmd(&mut imap, "A1 SEARCH TEXT {5+}\r\nhello TEXT {5+}\r\n");
    assert!(!first.contains("TEXT BAD"), "{first}");
    let next = cmd(&mut imap, "helloA3 FETCH 1 RFC822\r\n");
    assert!(!next.contains("helloA3"), "{next}");
    assert!(!next.contains("Body text"), "{next}");
    assert!(!next.contains("A3 OK"), "{next}");
}

#[test]
fn a_non_sync_tail_is_not_the_next_command() {
    let mut fetch = session(two_mail_store());
    cmd(&mut fetch, "A0 SELECT INBOX\r\n");
    let hidden = cmd(&mut fetch, "A1 SEARCH TEXT {1+}\r\nXA2 FETCH 1 RFC822\r\n");
    must_contain(&hidden, "A1 BAD");
    assert!(!hidden.contains("Body text"), "{hidden}");
    assert!(!hidden.contains("A2 OK"), "{hidden}");

    let mut text = session(two_mail_store());
    let bug = cmd(&mut text, "A1 SEARCH TEXT {5+}\r\nhello TEXT bug\r\n");
    must_contain(&bug, "A1 BAD");
    assert!(!bug.contains("TEXT BAD"), "{bug}");

    let mut noop = session(two_mail_store());
    let tail = cmd(&mut noop, "A1 SEARCH TEXT {5+}\r\nhelloA2 NOOP\r\n");
    must_contain(&tail, "A1 BAD");
    assert!(!tail.contains("A2 OK"), "{tail}");
}

#[test]
fn a_later_crlf_closes_the_command() {
    let mut whole = session(two_mail_store());
    let _ = cmd(&mut whole, "A2 SEARCH TEXT {5+}\r\nhello");
    let next = cmd(&mut whole, "\r\nA3 NOOP\r\n");
    assert!(!next.contains("* BAD"), "{next}");
    must_contain(&next, "A3 OK");

    let mut parts = session(two_mail_store());
    must_contain(&cmd(&mut parts, "A2 SEARCH TEXT {5+}\r\nhel"), "A2 BAD");
    let mid = cmd(&mut parts, "lo");
    assert!(!mid.contains("* BAD"), "{mid}");
    let end = cmd(&mut parts, "\r\nA3 NOOP\r\n");
    assert!(!end.contains("* BAD"), "{end}");
    must_contain(&end, "A3 OK");
}

#[test]
fn a_later_literal_header_stays_in_the_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A1 SEARCH TEXT {5+}\r\nhello"), "A1 BAD");
    let next = cmd(&mut imap, " TEXT {5+}\r\nworld\r\nA3 NOOP\r\n");
    assert!(!next.contains("world"), "{next}");
    must_contain(&next, "A3 OK");
    let later = cmd(&mut imap, "A4 NOOP\r\n");
    must_contain(&later, "A4 OK");
}

#[test]
fn a_tail_past_the_line_limit_is_too_long() {
    let mut imap = session(two_mail_store());
    must_contain(&cmd(&mut imap, "A1 SEARCH TEXT {1+}\r\nZ"), "A1 BAD");
    let too_long = text_of(&imap.push(&vec![b'x'; 1024 * 1024 + 1]));
    must_contain(&too_long, "line too long");
    let next = cmd(&mut imap, "A3 NOOP\r\n");
    assert!(!next.contains("line too long"), "{next}");
    must_contain(&next, "A3 OK");
}

#[test]
fn a_rejected_non_sync_body_drops_the_command_crlf() {
    let mut imap = session(two_mail_store());
    let bad = cmd(&mut imap, "A2 SEARCH TEXT {5+}\r\n");
    must_contain(&bad, "A2 BAD");
    let next = cmd(&mut imap, "hello\r\nA3 NOOP\r\n");
    assert!(!next.contains("* BAD"), "{next}");
    must_contain(&next, "A3 OK");
}

#[test]
fn a_short_non_sync_body_sets_discard() {
    let mut imap = session(two_mail_store());
    let bad = cmd(&mut imap, "A2 SEARCH TEXT {5+}\r\nhel");
    must_contain(&bad, "A2 BAD");
    let next = cmd(&mut imap, "lo\r\nA3 NOOP\r\n");
    assert!(!next.contains("* BAD"), "{next}");
    must_contain(&next, "A3 OK");
}

#[test]
fn list_empty_name_returns_the_delimiter_and_the_root() {
    let mut imap = session(two_mail_store());
    let list = cmd(&mut imap, "A1 LIST \"\" \"\"\r\n");
    let root = list
        .lines()
        .find(|line| line.starts_with("* LIST"))
        .unwrap_or("");
    assert!(root.contains("\\Noselect"), "{list}");
    assert!(root.contains('/'), "{list}");
    assert!(root.contains("\"\""), "{list}");
    must_contain(&list, "A1 OK");
}

#[test]
fn the_session_pins_the_mailbox_and_idle_ends_at_max_pin_secs() {
    let mut pinned = Session::authenticated(FaultStore::shrink(two_mail_store()), one_account());
    must_contain(&line(&mut pinned, "A1 SELECT INBOX\r\n"), "[READ-ONLY]");
    let shrunk = line(&mut pinned, "A2 NOOP\r\n");
    must_contain(&shrunk, "A2 NO");
    must_contain(&shrunk, "store");
    assert!(!shrunk.contains("EXISTS"), "{shrunk}");

    let mut idle = session(two_mail_store());
    idle.set_max_pin_secs(0);
    cmd(&mut idle, "A1 SELECT INBOX\r\n");
    must_contain(&cmd(&mut idle, "A2 IDLE\r\n"), "idling");
    let poll = text_of(&idle.poll_idle());
    must_contain(&poll, "* BYE");
    assert!(idle.logged_out(), "{poll}");
}

#[test]
fn flags_fetch_skips_a_failed_blob_and_body_fetch_does_not() {
    let gets = Arc::new(AtomicUsize::new(0));
    let mut imap = Session::authenticated(
        BlobStore::fail(two_mail_store(), Arc::clone(&gets)),
        one_account(),
    );
    must_contain(&line(&mut imap, "A1 SELECT INBOX\r\n"), "[READ-ONLY]");
    let before = gets.load(Ordering::SeqCst);
    let flags = line(&mut imap, "A2 FETCH 1 (FLAGS UID INTERNALDATE)\r\n");
    must_contain(&flags, "FLAGS");
    must_contain(&flags, "UID");
    must_contain(&flags, "INTERNALDATE");
    must_contain(&flags, "A2 OK");
    assert!(!flags.contains("NO store"), "{flags}");
    assert_eq!(gets.load(Ordering::SeqCst), before, "{flags}");
    let body = line(&mut imap, "A3 FETCH 1 BODY[]\r\n");
    must_contain(&body, "A3 NO");
    must_contain(&body, "store");
    assert!(
        gets.load(Ordering::SeqCst) > before,
        "body fetch did not read the blob"
    );
}

#[test]
fn a_good_blob_still_returns_body_header_and_rfc822() {
    let gets = Arc::new(AtomicUsize::new(0));
    let mut imap = Session::authenticated(
        BlobStore::count(two_mail_store(), Arc::clone(&gets)),
        one_account(),
    );
    line(&mut imap, "A1 SELECT INBOX\r\n");
    let flags = line(&mut imap, "A2 FETCH 1 FLAGS\r\n");
    must_contain(&flags, "A2 OK");
    assert_eq!(gets.load(Ordering::SeqCst), 0, "{flags}");
    let size = line(&mut imap, "A3 FETCH 1 RFC822.SIZE\r\n");
    must_contain(&size, "RFC822.SIZE");
    must_contain(&size, "A3 OK");
    assert_eq!(gets.load(Ordering::SeqCst), 0, "{size}");
    for (tag, command, needle) in [
        ("A4", "BODY[]", "Body text"),
        ("A5", "BODYSTRUCTURE", "TEXT"),
        ("A6", "RFC822", "Body text"),
        ("A7", "RFC822.HEADER", "Subject"),
    ] {
        let before = gets.load(Ordering::SeqCst);
        let reply = line(&mut imap, &format!("{tag} FETCH 1 {command}\r\n"));
        must_contain(&reply, needle);
        must_contain(&reply, &format!("{tag} OK"));
        assert!(
            gets.load(Ordering::SeqCst) > before,
            "{command} did not read the blob: {reply}"
        );
    }
}

#[test]
fn flag_search_skips_the_blob_and_text_search_reads_it() {
    let gets = Arc::new(AtomicUsize::new(0));
    let mut imap = Session::authenticated(
        BlobStore::count(two_mail_store(), Arc::clone(&gets)),
        one_account(),
    );
    line(&mut imap, "A1 SELECT INBOX\r\n");
    let unseen = line(&mut imap, "A2 SEARCH UNSEEN\r\n");
    assert_search(&unseen, "1");
    assert_eq!(gets.load(Ordering::SeqCst), 0, "{unseen}");
    let seen = line(&mut imap, "A3 SEARCH SEEN\r\n");
    assert_search(&seen, "2");
    assert_eq!(gets.load(Ordering::SeqCst), 0, "{seen}");
    let text = line(&mut imap, "A4 SEARCH TEXT Body\r\n");
    assert_search(&text, "1");
    must_contain(&text, "A4 OK");
    assert!(
        gets.load(Ordering::SeqCst) > 0,
        "text search did not read the blob: {text}"
    );
}

#[test]
fn a_store_error_during_idle_is_visible() {
    let fail = Arc::new(AtomicBool::new(false));
    let mut imap = Session::authenticated(
        FaultStore::fail(two_mail_store(), Arc::clone(&fail)),
        one_account(),
    );
    line(&mut imap, "A1 SELECT INBOX\r\n");
    must_contain(&line(&mut imap, "A2 IDLE\r\n"), "idling");
    fail.store(true, Ordering::SeqCst);
    let poll = text_of(&imap.poll_idle());
    must_contain(&poll, "A2 NO");
    must_contain(&poll, "store");
    fail.store(false, Ordering::SeqCst);
    must_contain(&line(&mut imap, "A3 NOOP\r\n"), "A3 OK");
}

fn one_account() -> Vec<String> {
    vec!["acct".to_string()]
}

fn line<S: ReadStore>(session: &mut Session<S>, text: &str) -> String {
    String::from_utf8_lossy(&session.push(text.as_bytes())).into_owned()
}

struct FaultStore {
    inner: MemoryStore,
    lists: AtomicUsize,
    shrink: bool,
    fail: Option<Arc<AtomicBool>>,
}

impl FaultStore {
    fn shrink(inner: MemoryStore) -> Self {
        Self {
            inner,
            lists: AtomicUsize::new(0),
            shrink: true,
            fail: None,
        }
    }

    fn fail(inner: MemoryStore, fail: Arc<AtomicBool>) -> Self {
        Self {
            inner,
            lists: AtomicUsize::new(0),
            shrink: false,
            fail: Some(fail),
        }
    }
}

impl ReadStore for FaultStore {
    fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
        if self
            .fail
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
        {
            return Err(Error::io("down"));
        }
        let seen = self.lists.fetch_add(1, Ordering::SeqCst);
        if self.shrink && seen > 0 {
            return Ok(Vec::new());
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
        self.inner.get_blob(hash)
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
        self.inner.load_mailbox_list(account)
    }
}

struct BlobStore {
    inner: MemoryStore,
    gets: Arc<AtomicUsize>,
    fail_get: bool,
}

impl BlobStore {
    fn count(inner: MemoryStore, gets: Arc<AtomicUsize>) -> Self {
        Self {
            inner,
            gets,
            fail_get: false,
        }
    }

    fn fail(inner: MemoryStore, gets: Arc<AtomicUsize>) -> Self {
        Self {
            inner,
            gets,
            fail_get: true,
        }
    }
}

impl ReadStore for BlobStore {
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
        self.gets.fetch_add(1, Ordering::SeqCst);
        if self.fail_get {
            return Err(Error::io("blob"));
        }
        self.inner.get_blob(hash)
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
        self.inner.load_mailbox_list(account)
    }
}
