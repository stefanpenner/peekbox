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

pub(super) enum Step {
    Need,
    Out(Vec<u8>),
}

/// Buffer and reply for one rejected literal.
pub enum LiteralReject {
    /// The bytes do not end a line.
    Need(Vec<u8>),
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
    pub(super) fn step(&mut self) -> Step {
        if self.drain_discard() {
            return Step::Need;
        }
        if self.buffer.len() > MAX_LINE {
            self.buffer.clear();
            return Step::Out(wire::untagged_bad("line too long"));
        }
        if self.buffer.is_empty() {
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
        let take = self.discard.min(self.buffer.len());
        self.buffer.drain(..take);
        self.discard -= take;
        self.discard > 0
    }

    fn step_command(&mut self, buffer: Vec<u8>) -> Step {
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
            Err(CommandDecodeError::LiteralFound { tag, length, mode }) => {
                let Ok(tag) = Tag::try_from(tag.as_ref().to_string()) else {
                    self.buffer = buffer;
                    return Step::Out(wire::untagged_bad("literal"));
                };
                self.take_literal(buffer, &tag, length, mode)
            }
            Err(CommandDecodeError::Failed) => self.fail_line(buffer),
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
            Err(IdleDoneDecodeError::Failed) => {
                self.phase = Phase::Auth;
                self.idle_tag = None;
                self.fail_line(buffer)
            }
        }
    }

    fn take_literal(
        &mut self,
        buffer: Vec<u8>,
        tag: &Tag<'_>,
        length: u32,
        mode: LiteralMode,
    ) -> Step {
        match literal_reject(buffer, length, mode) {
            LiteralReject::Need(buffer) => {
                self.buffer = buffer;
                Step::Need
            }
            LiteralReject::Bad { rest, discard } => {
                self.buffer = rest;
                self.discard = discard;
                Step::Out(wire::bad(tag, "literal"))
            }
            LiteralReject::ReadOnly { rest, discard } => {
                self.buffer = rest;
                self.discard = discard;
                Step::Out(wire::no(tag, Some(Code::ReadOnly), "read-only"))
            }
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
#[must_use]
pub fn literal_reject(buffer: Vec<u8>, length: u32, mode: LiteralMode) -> LiteralReject {
    let Some(at) = literal_header_end(&buffer, length) else {
        return missed_literal(buffer);
    };
    let need = usize::try_from(length).unwrap_or(usize::MAX);
    let have = buffer.len().saturating_sub(at);
    let write = prefix_is_write(&buffer[..at]);
    // A sync literal waits for `+`. A tagged reject must not eat the next command.
    let (rest, discard) = if mode == LiteralMode::Sync {
        (buffer[at..].to_vec(), 0)
    } else if have < need {
        (Vec::new(), need - have)
    } else {
        (buffer[at + need..].to_vec(), 0)
    };
    if write {
        LiteralReject::ReadOnly { rest, discard }
    } else {
        LiteralReject::Bad { rest, discard }
    }
}

fn missed_literal(mut buffer: Vec<u8>) -> LiteralReject {
    let Some(nl) = buffer.iter().position(|byte| *byte == b'\n') else {
        return LiteralReject::Need(buffer);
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

/// Return the end offset of `{length}` or `{length+}` with leading zeros, and do not match `{15+}` as length 5.
#[must_use]
pub fn literal_header_end(buffer: &[u8], length: u32) -> Option<usize> {
    let mut index = 0;
    while index < buffer.len() {
        let rel = buffer[index..].iter().position(|byte| *byte == b'{')?;
        let open = index + rel;
        if let Some(len) = header_len(&buffer[open..], length) {
            return Some(open + len);
        }
        index = open + 1;
    }
    None
}

fn header_len(bytes: &[u8], length: u32) -> Option<usize> {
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
    if cursor == 1 || value != length {
        return None;
    }
    if bytes.get(cursor) == Some(&b'+') {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'}') {
        return None;
    }
    cursor += 1;
    if bytes.get(cursor) != Some(&b'\r') || bytes.get(cursor + 1) != Some(&b'\n') {
        return None;
    }
    Some(cursor + 2)
}

#[cfg(test)]
mod tests {
    use super::literal_header_end;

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
    }
}
