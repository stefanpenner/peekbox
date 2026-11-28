mod common;

use common::{cmd, must_contain, session, two_mail_store};

#[test]
fn a_line_that_is_not_done_keeps_idle() {
    let mut imap = session(two_mail_store());
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A2 IDLE\r\n"), "idling");
    let bad = cmd(&mut imap, "B1 NOOP\r\n");
    assert!(imap.idling(), "{bad}");
    assert_eq!(imap.idle_tag(), Some("A2"), "{bad}");
    assert_eq!(bad.matches("BAD").count(), 1, "{bad}");
    must_contain(&bad, "B1 BAD");
    let done = cmd(&mut imap, "DONE\r\n");
    must_contain(&done, "A2 OK");
    assert!(!imap.idling(), "{done}");
    assert_eq!(imap.idle_tag(), None, "{done}");
}
