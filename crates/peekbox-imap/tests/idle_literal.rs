mod common;

use common::{cmd, must_contain, session, two_mail_store};

#[test]
fn a_non_sync_body_during_idle_is_not_a_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A1 IDLE\r\n"), "idling");
    let bad = cmd(&mut imap, "A2 NOOP {19+}\r\nA3 FETCH 1 RFC822\r\n");
    assert!(!bad.contains("Body text"), "{bad}");
    assert!(!bad.contains("A3 OK"), "{bad}");
    assert!(!bad.contains("A3 "), "{bad}");
    assert_eq!(bad.matches("BAD").count(), 1, "{bad}");
    assert!(imap.idling(), "{bad}");
    assert_eq!(imap.idle_tag(), Some("A1"), "{bad}");
}

#[test]
fn one_idle_buffer_does_not_run_the_literal_body() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let text = cmd(
        &mut imap,
        "A1 IDLE\r\nA2 NOOP {19+}\r\nA3 FETCH 1 RFC822\r\n",
    );
    must_contain(&text, "idling");
    assert!(!text.contains("Body text"), "{text}");
    assert!(!text.contains("A3 OK"), "{text}");
    assert!(!text.contains("A3 "), "{text}");
    assert!(imap.idling(), "{text}");
    assert_eq!(imap.idle_tag(), Some("A1"), "{text}");
}

#[test]
fn a_done_literal_does_not_run_the_body() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A1 IDLE\r\n"), "idling");
    let bad = cmd(&mut imap, "DONE{19+}\r\nA3 FETCH 1 RFC822\r\n");
    assert!(!bad.contains("Body text"), "{bad}");
    assert!(!bad.contains("A3 OK"), "{bad}");
    assert!(!bad.contains("A3 "), "{bad}");
    assert!(imap.idling(), "{bad}");
    assert_eq!(imap.idle_tag(), Some("A1"), "{bad}");
}

#[test]
fn a_sync_zero_in_a_non_sync_tail_is_not_a_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let text = cmd(
        &mut imap,
        "A1 SEARCH TEXT {1+}\r\nZ{0}\r\nA3 FETCH 1 RFC822\r\n",
    );
    assert!(!text.contains("Body text"), "{text}");
    assert!(!text.contains("A3 OK"), "{text}");
    assert!(!text.contains("A3 "), "{text}");
}

#[test]
fn a_sync_zero_after_a_split_body_is_not_a_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A1 SEARCH TEXT {1+}\r\n"), "A1 BAD");
    let text = cmd(&mut imap, "Z{0}\r\nA3 FETCH 1 RFC822\r\n");
    assert!(!text.contains("Body text"), "{text}");
    assert!(!text.contains("A3 OK"), "{text}");
    assert!(!text.contains("A3 "), "{text}");
}

#[test]
fn a_later_non_sync_header_still_hides_the_mail() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let text = cmd(
        &mut imap,
        "A1 SEARCH TEXT {1+}\r\nZ{19+}\r\nA3 FETCH 1 RFC822\r\n",
    );
    assert!(!text.contains("Body text"), "{text}");
    assert!(!text.contains("A3 OK"), "{text}");
}

#[test]
fn a_partial_header_stays_until_the_next_push() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let bad = cmd(&mut imap, "A1 SEARCH TEXT {1+}\r\nZ{0");
    must_contain(&bad, "A1 BAD");
    assert!(!bad.contains("Body text"), "{bad}");
    let next = cmd(&mut imap, "\r\nA3 FETCH 1 RFC822\r\n");
    assert!(!next.contains("Body text"), "{next}");
    assert!(!next.contains("A3 OK"), "{next}");
}

#[test]
fn a_partial_length_stays_until_the_next_push() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let bad = cmd(&mut imap, "A1 SEARCH TEXT {1+}\r\nZ{19");
    must_contain(&bad, "A1 BAD");
    assert!(!bad.contains("Body text"), "{bad}");
    let next = cmd(&mut imap, "}\r\nA3 FETCH 1 RFC822\r\n");
    assert!(!next.contains("Body text"), "{next}");
    assert!(!next.contains("A3 OK"), "{next}");
}

#[test]
fn a_leading_sync_header_still_runs_the_next_command() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A0 SELECT INBOX\r\n");
    let text = cmd(&mut imap, "A1 NOOP {19}\r\nA3 FETCH 1 RFC822\r\n");
    must_contain(&text, "Body text");
    must_contain(&text, "A3 OK");
}
