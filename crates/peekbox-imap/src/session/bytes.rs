//! One step of the client byte buffer.

use imap_codec::decode::{CommandDecodeError, Decoder, IdleDoneDecodeError};
use imap_codec::imap_types::command::Command;
use imap_codec::imap_types::core::{LiteralMode, Tag};
use imap_codec::imap_types::response::Code;
use imap_codec::{CommandCodec, IdleDoneCodec};
use peekbox_store::ReadStore;

use super::{Phase, Session};
use crate::reject::is_write;
use crate::wire;

const MAX_LINE: usize = 1024 * 1024;
/// A longer mailbox literal is not read. `literal_reject` answers it.
const MAX_MAILBOX_LITERAL: u32 = 1024;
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
            self.mailbox_plus = None;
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
        if let Some(wait) = mailbox_literal(&buffer) {
            return self.step_mailbox(buffer, &wait);
        }
        self.mailbox_plus = None;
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

    fn step_mailbox(&mut self, buffer: Vec<u8>, wait: &MailWait) -> Step {
        match wait {
            MailWait::Need { header_end } => self.wait_mailbox(buffer, *header_end),
            MailWait::Decode => self.decode_mailbox(buffer),
            MailWait::RejectSync { header_end } => self.reject_sync(&buffer, *header_end),
            MailWait::RejectBody { header_end, length } => {
                self.reject_mailbox(&buffer, *header_end, *length)
            }
        }
    }

    fn wait_mailbox(&mut self, buffer: Vec<u8>, header_end: usize) -> Step {
        let have = buffer.len().saturating_sub(header_end);
        self.buffer = buffer;
        if have == 0 && self.mailbox_plus != Some(header_end) {
            self.mailbox_plus = Some(header_end);
            return Step::Out(b"+ continue\r\n".to_vec());
        }
        Step::Need
    }

    fn decode_mailbox(&mut self, buffer: Vec<u8>) -> Step {
        match CommandCodec::new().decode(&buffer) {
            Ok((rest, command)) => self.finish_decode(rest, &command),
            Err(CommandDecodeError::Incomplete) => {
                self.buffer = buffer;
                Step::Need
            }
            Err(CommandDecodeError::LiteralFound { .. }) => {
                self.mailbox_plus = None;
                let tag = command_tag(&buffer);
                self.reject_out(tag, Vec::new(), 0, false)
            }
            Err(CommandDecodeError::Failed) => self.fail_mailbox(buffer),
        }
    }

    fn fail_mailbox(&mut self, buffer: Vec<u8>) -> Step {
        self.mailbox_plus = None;
        match command_tail(&buffer) {
            Some(CommandTail::Line(end)) => {
                let line_end = end.saturating_sub(2);
                let line = buffer[..line_end].to_vec();
                self.buffer = buffer[end..].to_vec();
                Step::Out(wire::reply_line(&line))
            }
            Some(CommandTail::Header(end)) => {
                let tag = command_tag(&buffer);
                let rest = buffer[end.min(buffer.len())..].to_vec();
                self.reject_out(tag, rest, 0, false)
            }
            None => {
                let tag = command_tag(&buffer);
                self.reject_out(tag, Vec::new(), 0, false)
            }
        }
    }

    /// A rejected sync literal is not read. Bytes after the header are the next command.
    fn reject_sync(&mut self, buffer: &[u8], header_end: usize) -> Step {
        self.mailbox_plus = None;
        let tag = command_tag(buffer);
        let rest = buffer[header_end.min(buffer.len())..].to_vec();
        self.reject_out(tag, rest, 0, false)
    }

    fn reject_mailbox(&mut self, buffer: &[u8], header_end: usize, length: usize) -> Step {
        self.mailbox_plus = None;
        let tag = command_tag(buffer);
        let at = header_end.min(buffer.len());
        let take = buffer.len().saturating_sub(at).min(length);
        let mut rest_at = at.saturating_add(take);
        let unread = length.saturating_sub(take);
        if unread == 0
            && buffer.get(rest_at) == Some(&b'\r')
            && buffer.get(rest_at.saturating_add(1)) == Some(&b'\n')
        {
            rest_at = rest_at.saturating_add(2);
        }
        let rest = buffer[rest_at.min(buffer.len())..].to_vec();
        self.reject_out(tag, rest, unread, false)
    }

    fn decode_command(&mut self, buffer: Vec<u8>) -> Step {
        match CommandCodec::new().decode(&buffer) {
            Ok((rest, command)) => self.finish_decode(rest, &command),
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

    fn finish_decode(&mut self, rest: &[u8], command: &Command<'_>) -> Step {
        self.mailbox_plus = None;
        let out = self.dispatch(command);
        self.buffer = if self.logged_out() {
            Vec::new()
        } else {
            rest.to_vec()
        };
        Step::Out(out)
    }
}

/// A synchronizing literal that names a mailbox.
///
/// `SELECT`, `EXAMINE`, `LIST`, `LSUB`, and `STATUS` read that literal.
/// The bytes are modified UTF-7. One `+` is sent for each literal whose body is not here yet.
/// A non-sync literal, a write, and any other literal stay on [`literal_reject`].
enum MailWait {
    /// The body after this header is still short. `{0}` counts as short until more bytes arrive.
    Need { header_end: usize },
    /// The mailbox bytes are in the buffer. The command codec reads them.
    Decode,
    /// A sync literal the server does not read. The tail is the next command.
    RejectSync { header_end: usize },
    /// A non-sync literal after an accepted mailbox literal. Skip its body.
    RejectBody { header_end: usize, length: usize },
}

fn mailbox_literal(buffer: &[u8]) -> Option<MailWait> {
    let open = command_open(buffer)?;
    let mut index = open.at;
    let mut slot = 0;
    let mut seen = false;
    while slot < open.slots {
        if index >= buffer.len() {
            return seen.then_some(MailWait::Decode);
        }
        if buffer[index] == b'{' {
            let Some(header) = header_at(buffer, index) else {
                return seen.then_some(MailWait::Decode);
            };
            if !header.sync {
                if !seen {
                    return None;
                }
                let length = usize::try_from(header.length).unwrap_or(usize::MAX);
                return Some(MailWait::RejectBody {
                    header_end: header.end,
                    length,
                });
            }
            if header.length > MAX_MAILBOX_LITERAL {
                if !seen {
                    return None;
                }
                return Some(MailWait::RejectSync {
                    header_end: header.end,
                });
            }
            let length = usize::try_from(header.length).unwrap_or(usize::MAX);
            let have = buffer.len().saturating_sub(header.end);
            // `{0}` still needs `+`. The codec asks while the buffer ends on the header.
            if have < length || header.end == buffer.len() {
                return Some(MailWait::Need {
                    header_end: header.end,
                });
            }
            index = header.end.saturating_add(length);
            seen = true;
            slot += 1;
            if slot < open.slots && !take_space(buffer, &mut index) {
                return Some(MailWait::Decode);
            }
        } else {
            let Some(len) = argument_len(&buffer[index..]) else {
                return seen.then_some(MailWait::Decode);
            };
            index = index.saturating_add(len);
            slot += 1;
            if slot < open.slots && !take_space(buffer, &mut index) {
                return seen.then_some(MailWait::Decode);
            }
        }
    }
    seen.then_some(MailWait::Decode)
}

struct OpenCmd {
    at: usize,
    slots: usize,
}

fn command_open(buffer: &[u8]) -> Option<OpenCmd> {
    let tag_end = buffer.iter().position(|byte| *byte == b' ')?;
    if tag_end == 0 || buffer[..tag_end].contains(&b'\n') {
        return None;
    }
    let after_tag = tag_end.saturating_add(1);
    let verb_len = buffer[after_tag..]
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\r' | b'\n'))
        .unwrap_or(buffer.len().saturating_sub(after_tag));
    let slots = mailbox_slots(&buffer[after_tag..after_tag.saturating_add(verb_len)])?;
    let at = after_tag.saturating_add(verb_len);
    if buffer.get(at) != Some(&b' ') {
        return None;
    }
    Some(OpenCmd {
        at: at.saturating_add(1),
        slots,
    })
}

fn mailbox_slots(verb: &[u8]) -> Option<usize> {
    if same_bytes(verb, b"select") || same_bytes(verb, b"examine") || same_bytes(verb, b"status") {
        Some(1)
    } else if same_bytes(verb, b"list") || same_bytes(verb, b"lsub") {
        Some(2)
    } else {
        None
    }
}

fn same_bytes(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(one, other)| one.eq_ignore_ascii_case(other))
}

fn take_space(buffer: &[u8], index: &mut usize) -> bool {
    if buffer.get(*index) != Some(&b' ') {
        return false;
    }
    *index = index.saturating_add(1);
    true
}

struct HeaderAt {
    end: usize,
    length: u32,
    sync: bool,
}

fn header_at(buffer: &[u8], index: usize) -> Option<HeaderAt> {
    let header = read_header(&buffer[index..])?;
    Some(HeaderAt {
        end: index.saturating_add(header.len),
        length: header.length,
        sync: header.mode == LiteralMode::Sync,
    })
}

fn argument_len(bytes: &[u8]) -> Option<usize> {
    if bytes.is_empty() {
        return None;
    }
    if bytes[0] == b'"' {
        return quoted_len(bytes);
    }
    let len = bytes
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\r' | b'\n' | b'{'))
        .unwrap_or(bytes.len());
    if len == 0 {
        None
    } else {
        Some(len)
    }
}

fn quoted_len(bytes: &[u8]) -> Option<usize> {
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut index = 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = index.checked_add(2)?,
            b'"' => return Some(index.saturating_add(1)),
            b'\r' | b'\n' => return None,
            _ => index = index.saturating_add(1),
        }
    }
    None
}

/// Where a failed command ends.
enum CommandTail {
    /// Index after the CRLF. The bytes after it are the next command.
    Line(usize),
    /// Index after a literal header. The bytes after it are the next command.
    /// A rejected sync literal has no body.
    Header(usize),
}

fn command_tail(buffer: &[u8]) -> Option<CommandTail> {
    let mut index = 0;
    let mut slot = 0;
    let mut slots = 0;
    if let Some(open) = command_open(buffer) {
        index = open.at;
        slots = open.slots;
    }
    // Every complete argument advances the slot. That includes an atom such as `*`.
    while slot < slots && index < buffer.len() {
        if buffer[index] == b'{' {
            let Some(header) = header_at(buffer, index) else {
                break;
            };
            if header.sync && header.length > MAX_MAILBOX_LITERAL {
                return Some(CommandTail::Header(header.end));
            }
            let Some(body_end) = literal_body_end(&header) else {
                return Some(CommandTail::Header(header.end));
            };
            if buffer.len() < body_end {
                return Some(CommandTail::Header(header.end));
            }
            index = body_end;
        } else {
            let Some(len) = argument_len(&buffer[index..]) else {
                break;
            };
            index = index.saturating_add(len);
        }
        slot = slot.saturating_add(1);
        if slot < slots && !take_space(buffer, &mut index) {
            break;
        }
    }
    while index < buffer.len() {
        if buffer[index] == b'{' {
            if let Some(header) = header_at(buffer, index) {
                // A rejected sync literal has no body. Do not skip its length.
                if header.sync {
                    return Some(CommandTail::Header(header.end));
                }
                let Some(body_end) = literal_body_end(&header) else {
                    return Some(CommandTail::Header(header.end));
                };
                if buffer.len() < body_end {
                    return Some(CommandTail::Header(header.end));
                }
                index = body_end;
                continue;
            }
        }
        if buffer[index] == b'\r' && buffer.get(index.saturating_add(1)) == Some(&b'\n') {
            return Some(CommandTail::Line(index.saturating_add(2)));
        }
        index = index.saturating_add(1);
    }
    None
}

fn literal_body_end(header: &HeaderAt) -> Option<usize> {
    let length = usize::try_from(header.length).unwrap_or(usize::MAX);
    header.end.checked_add(length)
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
