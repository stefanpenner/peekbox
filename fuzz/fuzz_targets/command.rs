#![no_main]

use libfuzzer_sys::fuzz_target;
use peekbox_imap::reject::is_write;
use peekbox_imap::seqset::{parse_set, resolve_sequence, resolve_uids};

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let mut session = common::session();
    let _ = session.push(data);
    let _ = session.poll_idle();
    if data.len() > 1 {
        let mut split = common::session();
        let mid = data.len() / 2;
        let _ = split.push(&data[..mid]);
        let _ = split.push(&data[mid..]);
        let _ = split.poll_idle();
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    check_text(text);
    for line in text.split(['\r', '\n']) {
        check_text(line);
    }
});

fn check_text(text: &str) {
    let _ = is_write(text);
    let Some(set) = parse_set(text) else {
        return;
    };
    let _ = resolve_sequence(&set, 4);
    let _ = resolve_uids(&set, &[10, 20, 30]);
}
