#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let length = read_u32(data);
    let flag = data.get(4).copied().unwrap_or(0);
    let plus = if flag & 1 == 1 { "+" } else { "" };
    let verb = match flag % 3 {
        0 => "APPEND INBOX",
        1 => "LOGIN user",
        _ => "SEARCH TEXT",
    };
    let mut session = common::session();
    let head = format!("T1 {verb} {{{length}{plus}}}\r\n");
    let _ = session.push(head.as_bytes());
    let _ = session.push(data);
    let _ = session.poll_idle();

    let mut raw = common::session();
    let _ = raw.push(data);
    let _ = raw.poll_idle();
});

fn read_u32(data: &[u8]) -> u32 {
    let mut bytes = [0u8; 4];
    let n = data.len().min(4);
    bytes[..n].copy_from_slice(&data[..n]);
    u32::from_le_bytes(bytes)
}
