//! One step of the client byte buffer.

use imap_codec::decode::{CommandDecodeError, Decoder, IdleDoneDecodeError};
use imap_codec::imap_types::core::{LiteralMode, Tag};
use imap_codec::imap_types::response::Code;
use imap_codec::{CommandCodec, IdleDoneCodec};
use peekbox_store::ReadStore;

use super::{Phase, Session};
use crate::reject::is_write;
use crate::wire;

const MAX_LINE: usize = 1024 * 1024;
/// Low 32 bits are body bytes still due. Bit 32 means the command CRLF is still due.
const CRLF_DUE: usize = 1 << 32;

pub(super) enum Step {
    Need,
    Out(Vec<u8>),
}

/// Buffer and reply for one rejected literal.
pub enum LiteralReject {
    /// The line is not ready.
    Need {
        /// Bytes that stay in the buffer.
        buffer: Vec<u8>,
        /// Bytes still due before the next command.
        discard: usize,
    },
    /// The buffer has no literal. The caller decodes a command.
    Pass(Vec<u8>),
    /// The literal is not a write.
    Bad {
        /// Bytes that stay in the buffer.
        rest: Vec<u8>,
        /// Body bytes to drop before the next command.
        discard: usize,
    },
    /// The literal is a write.
    ReadOnly {
        /// Bytes that stay in the buffer.
        rest: Vec<u8>,
        /// Body bytes to drop before the next command.
        discard: usize,
    },
}

impl<S: ReadStore> Session<S> {
    /// Report whether the phase is Idle.
    #[must_use]
    pub fn idling(&self) -> bool {
        matches!(self.phase, Phase::Idle)
    }

    /// The tag of the open `IDLE` command.
    #[must_use]
    pub fn idle_tag(&self) -> Option<&str> {
        self.idle_tag.as_ref().map(Tag::inner)
    }

    pub(super) fn step(&mut self) -> Step {
        let waiting = self.drain_discard();
        if self.buffer.len() > MAX_LINE {
            self.buffer.clear();
            self.discard = 0;
            return Step::Out(wire::untagged_bad("line too long"));
        }
        if waiting || self.buffer.is_empty() {
            return Step::Need;
        }
        let buffer = std::mem::take(&mut self.buffer);
        if matches!(self.phase, Phase::Idle) {
            self.step_idle(buffer)
        } else {
            self.step_command(buffer)
        }
    }

    fn drain_discard(&mut self) -> bool {
        if self.discard == 0 {
            return false;
        }
        let buffer = std::mem::take(&mut self.buffer);
        match literal_reject(buffer, self.discard) {
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                true
            }
            LiteralReject::Pass(buffer) => {
                self.buffer = buffer;
                self.discard = 0;
                false
            }
            LiteralReject::Bad { rest, discard } | LiteralReject::ReadOnly { rest, discard } => {
                self.buffer = rest;
                self.discard = discard;
                discard != 0
            }
        }
    }

    fn step_command(&mut self, buffer: Vec<u8>) -> Step {
        let tag = command_tag(&buffer);
        match literal_reject(buffer, 0) {
            LiteralReject::Pass(buffer) => self.decode_command(buffer),
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                Step::Need
            }
            LiteralReject::Bad { rest, discard } => self.reject_out(tag, rest, discard, false),
            LiteralReject::ReadOnly { rest, discard } => self.reject_out(tag, rest, discard, true),
        }
    }

    fn decode_command(&mut self, buffer: Vec<u8>) -> Step {
        match CommandCodec::new().decode(&buffer) {
            Ok((rest, command)) => {
                let out = self.dispatch(&command);
                self.buffer = if self.logged_out() {
                    Vec::new()
                } else {
                    rest.to_vec()
                };
                Step::Out(out)
            }
            Err(CommandDecodeError::Incomplete) => {
                self.buffer = buffer;
                Step::Need
            }
            Err(CommandDecodeError::LiteralFound { tag, .. }) => {
                let owned = tag.as_ref().to_string();
                self.miss_literal(buffer, &owned)
            }
            Err(CommandDecodeError::Failed) => self.fail_line(buffer),
        }
    }

    fn reject_out(
        &mut self,
        tag: Option<Tag<'static>>,
        rest: Vec<u8>,
        discard: usize,
        read_only: bool,
    ) -> Step {
        self.buffer = rest;
        self.discard = discard;
        let Some(tag) = tag else {
            return Step::Out(wire::untagged_bad("literal"));
        };
        if read_only {
            Step::Out(wire::no(&tag, Some(Code::ReadOnly), "read-only"))
        } else {
            Step::Out(wire::bad(&tag, "literal"))
        }
    }

    fn miss_literal(&mut self, buffer: Vec<u8>, tag: &str) -> Step {
        let parsed = Tag::try_from(tag.to_string()).ok();
        match missed_literal(buffer) {
            LiteralReject::Bad { rest, discard } => self.reject_out(parsed, rest, discard, false),
            LiteralReject::ReadOnly { rest, discard } => {
                self.reject_out(parsed, rest, discard, true)
            }
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                Step::Need
            }
            LiteralReject::Pass(buffer) => {
                self.buffer = buffer;
                Step::Need
            }
        }
    }

    fn step_idle(&mut self, buffer: Vec<u8>) -> Step {
        match IdleDoneCodec::new().decode(&buffer) {
            Ok((rest, _)) => {
                let tag = self.idle_tag.take();
                self.phase = Phase::Auth;
                self.buffer = rest.to_vec();
                let out = match tag {
                    Some(tag) => wire::ok(&tag, None, "idle"),
                    None => wire::untagged_ok(None, "idle"),
                };
                Step::Out(out)
            }
            Err(IdleDoneDecodeError::Incomplete) => {
                self.buffer = buffer;
                Step::Need
            }
            Err(IdleDoneDecodeError::Failed) => self.idle_failed(buffer),
        }
    }

    fn idle_failed(&mut self, buffer: Vec<u8>) -> Step {
        let tag = command_tag(&buffer);
        match literal_reject(buffer, 0) {
            LiteralReject::Pass(buffer) => self.fail_line(buffer),
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                Step::Need
            }
            LiteralReject::Bad { rest, discard } => self.reject_out(tag, rest, discard, false),
            LiteralReject::ReadOnly { rest, discard } => self.reject_out(tag, rest, discard, true),
        }
    }

    fn fail_line(&mut self, buffer: Vec<u8>) -> Step {
        let Some(nl) = buffer.iter().position(|byte| *byte == b'\n') else {
            self.buffer = buffer;
            return Step::Need;
        };
        let end = if nl > 0 && buffer[nl - 1] == b'\r' {
            nl - 1
        } else {
            nl
        };
        let line = buffer[..end].to_vec();
        self.buffer = buffer[nl + 1..].to_vec();
        Step::Out(wire::reply_line(&line))
    }
}

/// Decide the buffer and the reply for one rejected literal.
///
/// A leading sync literal does not wait. Bytes after that header are the next command.
/// A non-sync body ends at the command CRLF.
/// A later header stays in that command. A sync header in that tail does not end the scan.
/// `discard` is the count still due from an earlier literal.
#[must_use]
pub fn literal_reject(buffer: Vec<u8>, discard: usize) -> LiteralReject {
    if discard != 0 {
        return resume_literal(buffer, discard);
    }
    match open_literal(&buffer, true) {
        None => LiteralReject::Pass(buffer),
        Some(OpenReject {
            at,
            rest_from,
            discard,
        }) => {
            let end = at.min(buffer.len());
            let write = prefix_is_write(&buffer[..end]);
            let from = rest_from.min(buffer.len());
            let rest = buffer[from..].to_vec();
            if write {
                LiteralReject::ReadOnly { rest, discard }
            } else {
                LiteralReject::Bad { rest, discard }
            }
        }
    }
}

/// Return the body length to skip after one literal header.
///
/// A sync header and a non-sync header use that length.
/// The slice is only that header.
/// A length above 4294967295 is not a literal.
#[must_use]
pub fn literal_skip(header: &[u8]) -> Option<usize> {
    let parsed = read_header(header)?;
    if parsed.len != header.len() {
        return None;
    }
    Some(usize::try_from(parsed.length).unwrap_or(usize::MAX))
}

struct OpenReject {
    at: usize,
    rest_from: usize,
    discard: usize,
}

fn open_literal(buffer: &[u8], sync_splits: bool) -> Option<OpenReject> {
    let mut index = 0;
    let mut saw = false;
    let mut at = 0;
    loop {
        if index >= buffer.len() {
            break;
        }
        match next_piece(buffer, index) {
            Piece::None => {
                if saw {
                    // The tail may be a partial header. Keep it until that header or the CRLF arrives.
                    return Some(due_crlf(at, index));
                }
                return None;
            }
            Piece::Line { end } => {
                if !saw {
                    return None;
                }
                // The line tail is still this command. The next command starts after the CRLF.
                return Some(OpenReject {
                    at,
                    rest_from: end,
                    discard: 0,
                });
            }
            Piece::Header { end, length, mode } => {
                let first = !saw;
                saw = true;
                at = end;
                if sync_splits && first && mode == LiteralMode::Sync {
                    // The client has not sent a body. The tail is the next command.
                    return Some(OpenReject {
                        at,
                        rest_from: end,
                        discard: 0,
                    });
                }
                let need = usize::try_from(length).unwrap_or(usize::MAX);
                let have = buffer.len().saturating_sub(end);
                if have < need {
                    return Some(OpenReject {
                        at,
                        rest_from: buffer.len(),
                        discard: (need - have) | CRLF_DUE,
                    });
                }
                index = end.saturating_add(need);
            }
        }
    }
    if !saw {
        return None;
    }
    Some(due_crlf(at, index))
}

fn resume_literal(mut buffer: Vec<u8>, discard: usize) -> LiteralReject {
    let due = discard & CRLF_DUE != 0;
    let mut left = discard & (CRLF_DUE - 1);
    if left > 0 {
        let take = left.min(buffer.len());
        buffer.drain(..take);
        left -= take;
    }
    if left > 0 {
        return LiteralReject::Need {
            buffer,
            discard: left | if due { CRLF_DUE } else { 0 },
        };
    }
    if !due {
        return LiteralReject::Pass(buffer);
    }
    // The same scan as a new command. A later header is still this command.
    match next_piece(&buffer, 0) {
        Piece::Line { end } => {
            let rest = buffer.split_off(end);
            LiteralReject::Pass(rest)
        }
        Piece::None => LiteralReject::Need {
            buffer,
            discard: CRLF_DUE,
        },
        Piece::Header { .. } => match open_literal(&buffer, false) {
            Some(OpenReject {
                rest_from, discard, ..
            }) => {
                let rest = buffer.split_off(rest_from.min(buffer.len()));
                if discard == 0 {
                    LiteralReject::Pass(rest)
                } else {
                    LiteralReject::Need {
                        buffer: rest,
                        discard,
                    }
                }
            }
            None => LiteralReject::Need {
                buffer,
                discard: CRLF_DUE,
            },
        },
    }
}

fn due_crlf(at: usize, rest_from: usize) -> OpenReject {
    OpenReject {
        at,
        rest_from,
        discard: CRLF_DUE,
    }
}

enum Piece {
    None,
    Line {
        end: usize,
    },
    Header {
        end: usize,
        length: u32,
        mode: LiteralMode,
    },
}

fn next_piece(buffer: &[u8], from: usize) -> Piece {
    let mut index = from;
    let mut partial = false;
    while index < buffer.len() {
        if buffer[index] == b'\r' && buffer.get(index + 1) == Some(&b'\n') {
            if !partial {
                return Piece::Line { end: index + 2 };
            }
            // This CRLF ends an unfinished header. It does not end the command.
            partial = false;
            index += 2;
            continue;
        }
        if buffer[index] == b'{' {
            if let Some(header) = read_header(&buffer[index..]) {
                return Piece::Header {
                    end: index + header.len,
                    length: header.length,
                    mode: header.mode,
                };
            }
            if partial_literal(&buffer[index + 1..]) {
                partial = true;
            }
        }
        index += 1;
    }
    Piece::None
}

fn partial_literal(bytes: &[u8]) -> bool {
    match bytes.first() {
        None => true,
        Some(byte) => byte.is_ascii_digit(),
    }
}

fn command_tag(buffer: &[u8]) -> Option<Tag<'static>> {
    let end = buffer.iter().position(u8::is_ascii_whitespace)?;
    Tag::try_from(buffer[..end].to_vec()).ok()
}

/// Return the bytes after the first line.
/// No newline means the caller still needs bytes.
#[must_use]
pub fn missed_literal(mut buffer: Vec<u8>) -> LiteralReject {
    let Some(nl) = buffer.iter().position(|byte| *byte == b'\n') else {
        return LiteralReject::Need { buffer, discard: 0 };
    };
    buffer.drain(..=nl);
    LiteralReject::Bad {
        rest: buffer,
        discard: 0,
    }
}

fn prefix_is_write(prefix: &[u8]) -> bool {
    let text = String::from_utf8_lossy(prefix);
    let mut parts = text.split(' ').filter(|part| !part.is_empty());
    let _ = parts.next();
    let rest = parts.collect::<Vec<_>>().join(" ");
    is_write(&rest)
}

/// Return the end of the last `{length}` or `{length+}` header.
///
/// Leading zeros match. `{15+}` is not length 5.
#[must_use]
pub fn literal_header_end(buffer: &[u8], length: u32) -> Option<usize> {
    let mut index = 0;
    let mut found = None;
    while index < buffer.len() {
        let Some(rel) = buffer[index..].iter().position(|byte| *byte == b'{') else {
            break;
        };
        let open = index + rel;
        if let Some(len) = header_len(&buffer[open..], length) {
            found = Some(open + len);
            index = open + len;
        } else {
            index = open + 1;
        }
    }
    found
}

struct Header {
    len: usize,
    length: u32,
    mode: LiteralMode,
}

fn read_header(bytes: &[u8]) -> Option<Header> {
    if bytes.first() != Some(&b'{') {
        return None;
    }
    let mut cursor = 1;
    let mut value: u32 = 0;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        let digit = u32::from(bytes[cursor] - b'0');
        value = value.checked_mul(10)?.checked_add(digit)?;
        cursor += 1;
    }
    if cursor == 1 {
        return None;
    }
    let mode = if bytes.get(cursor) == Some(&b'+') {
        cursor += 1;
        LiteralMode::NonSync
    } else {
        LiteralMode::Sync
    };
    if bytes.get(cursor) != Some(&b'}') {
        return None;
    }
    cursor += 1;
    if bytes.get(cursor) != Some(&b'\r') || bytes.get(cursor + 1) != Some(&b'\n') {
        return None;
    }
    Some(Header {
        len: cursor + 2,
        length: value,
        mode,
    })
}

fn header_len(bytes: &[u8], length: u32) -> Option<usize> {
    let header = read_header(bytes)?;
    if header.length != length {
        return None;
    }
    Some(header.len)
}

#[cfg(test)]
mod tests {
    use super::{literal_header_end, literal_reject, literal_skip, missed_literal, LiteralReject};

    #[test]
    fn a_sync_header_skips_its_body() {
        assert_eq!(literal_skip(b"{12}\r\n"), Some(12));
        assert_eq!(literal_skip(b"{0}\r\n"), Some(0));
        assert_eq!(literal_skip(b"{05}\r\n"), Some(5));
    }

    #[test]
    fn a_non_sync_header_skips_its_body() {
        assert_eq!(literal_skip(b"{12+}\r\n"), Some(12));
        assert_eq!(literal_skip(b"{0+}\r\n"), Some(0));
        assert_eq!(literal_skip(b"{05+}\r\n"), Some(5));
        assert_eq!(literal_skip(b"{15+}\r\n"), Some(15));
    }

    #[test]
    fn a_length_past_u32_is_not_a_skip() {
        assert_eq!(literal_skip(b"{4294967295}\r\n"), Some(4_294_967_295));
        assert_eq!(literal_skip(b"{4294967296}\r\n"), None);
        assert_eq!(literal_skip(b"{5}"), None);
        assert_eq!(literal_skip(b"{5}\n"), None);
    }

    #[test]
    fn a_partial_zero_stays_in_the_rest() {
        match literal_reject(b"A1 SEARCH TEXT {1+}\r\nZ{0".to_vec(), 0) {
            LiteralReject::Bad { rest, discard } => {
                assert_eq!(rest, b"{0", "{discard:#x} {rest:?}");
                assert_eq!(discard, 1 << 32);
            }
            LiteralReject::Need { .. } => panic!("need"),
            LiteralReject::Pass(_) => panic!("pass"),
            LiteralReject::ReadOnly { .. } => panic!("read only"),
        }
    }

    #[test]
    fn a_padded_header_matches_its_length() {
        let line = b"p024 SEARCH TEXT {05+}\r\n";
        assert_eq!(literal_header_end(line, 5), Some(line.len()));
        assert_eq!(literal_header_end(b"{5+}\r\n", 5), Some(6));
        assert_eq!(literal_header_end(b"{5}\r\n", 5), Some(5));
        assert_eq!(literal_header_end(b"{05}\r\n", 5), Some(6));
        assert_eq!(literal_header_end(b"{15+}\r\n", 5), None);
        assert_eq!(literal_header_end(b"{15+}\r\n", 15), Some(7));
        let body = b"TEXT {05+}\r\nhello";
        let end = literal_header_end(body, 5).expect("body");
        assert_eq!(&body[end..], b"hello");
        let line = b"A2 SEARCH TEXT {5+}\r\nhello TEXT {5+}\r\n";
        assert_eq!(literal_header_end(line, 5), Some(line.len()));
    }

    #[test]
    fn a_miss_with_no_newline_returns_need() {
        let buffer = b"A1 SEARCH {5}".to_vec();
        let LiteralReject::Need {
            buffer: back,
            discard,
        } = missed_literal(buffer.clone())
        else {
            panic!("need");
        };
        assert_eq!(discard, 0);
        assert_eq!(back, buffer);
    }

    #[test]
    fn a_miss_with_a_newline_keeps_the_tail() {
        let LiteralReject::Bad { rest, discard } =
            missed_literal(b"A1 NO {5}\r\nA3 NOOP\r\n".to_vec())
        else {
            panic!("bad");
        };
        assert_eq!(discard, 0);
        assert_eq!(rest, b"A3 NOOP\r\n");
    }
}
