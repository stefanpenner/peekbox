mod common;

use std::thread;
use std::time::Duration;

use common::{cmd, must_contain, session, text_of, two_mail_store};

#[test]
fn a_byte_during_idle_ends_the_pin_at_max_pin_secs() {
    let mut imap = session(two_mail_store());
    imap.set_max_pin_secs(1);
    cmd(&mut imap, "A1 SELECT INBOX\r\n");
    must_contain(&cmd(&mut imap, "A2 IDLE\r\n"), "idling");
    let early = text_of(&imap.push(b"D"));
    assert!(!early.contains("BYE"), "{early}");
    assert!(!imap.logged_out(), "{early}");
    thread::sleep(Duration::from_secs(1));
    let late = text_of(&imap.push(b"D"));
    must_contain(&late, "* BYE");
    assert!(imap.logged_out(), "{late}");
}
