#![no_main]

use libfuzzer_sys::fuzz_target;
use peekbox_imap::section::slice_partial;

fuzz_target!(|data: &[u8]| {
    check(data, 0, None);
    if data.is_empty() {
        return;
    }
    let start = usize::from(data[0]);
    let count = data.get(1).copied().map(usize::from);
    check(data, start, count);
    if data.len() >= 17 {
        let start = read_usize(data, 0);
        let raw = read_usize(data, 8);
        let count = if data[16] & 1 == 0 { None } else { Some(raw) };
        check(&data[17..], start, count);
    }
});

fn check(body: &[u8], start: usize, count: Option<usize>) {
    let got = slice_partial(body, start, count);
    let expect = expect_len(body, start, count);
    assert_eq!(got.len(), expect, "start={start} count={count:?}");
    if expect > 0 {
        std::hint::black_box(got[0]);
    }
}

fn expect_len(body: &[u8], start: usize, count: Option<usize>) -> usize {
    if start >= body.len() {
        return 0;
    }
    let rest = body.len() - start;
    match count {
        None => rest,
        Some(n) => n.min(rest),
    }
}

fn read_usize(data: &[u8], at: usize) -> usize {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[at..at + 8]);
    usize::from_le_bytes(bytes)
}
