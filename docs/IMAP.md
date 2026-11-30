# IMAP behavior v1

Version: 1. Date: 2026-11-27.

The server is read-only. It speaks IMAP4rev1. It does not advertise IMAP4rev2.

## Listeners

The TLS listener uses rustls 0.23. The default address is `[::]:993`.

A plain listener is optional and is for tests. On a plain socket the capability list includes `LOGINDISABLED`. `LOGIN` and `AUTHENTICATE` on that socket return `NO`. This version has no `STARTTLS`.

## Session

States are not authenticated, authenticated, and selected. Selected is always read-only.

Each command loads one snapshot at the start. The command uses that snapshot until it ends. See `docs/STORAGE.md`.

A user has a list of account tokens. The server shows only those accounts. A user cannot read another account.

A child name is the parent chain. `INBOX` matches the row with role `inbox` in any ASCII case. Two or more accounts use `account/name`. The account text is the path token.

## Greeting and capability

The greeting is `* OK [CAPABILITY ...] peekbox ready`.

Before login on TLS the list is:

`IMAP4rev1`, `IDLE`, `UNSELECT`, `NAMESPACE`, `ID`, `BINARY`, `BINARY.PEEK`, `SPECIAL-USE`, `AUTH=PLAIN`, `AUTH=LOGIN`, `AUTH=OAUTHBEARER`, `AUTH=XOAUTH2`.

After login, omit every `AUTH=` item. A plain socket uses the same list plus `LOGINDISABLED`, and it omits every `AUTH=` item.

## Auth

Config is TOML. Each user has `name`, `password_hash`, and `accounts`. The hash is an argon2 PHC string. Tests build the hash in the test. The repo has no real password and no real token.

`LOGIN` and `AUTHENTICATE PLAIN` check that hash. `AUTHENTICATE LOGIN` reads a username challenge and then a password challenge. A bad user and a bad password return the same `NO` text.

`AUTHENTICATE OAUTHBEARER` and `AUTHENTICATE XOAUTH2` send the bearer token to the Authelia introspection URL. Config holds `introspection_url`, `client_id`, and `client_secret_file`. The secret is not an argument and not a log line. `active: true` and a subject equal to the IMAP user is a success. Any other result is `NO`.

Logs do not contain passwords or tokens.

## Read commands

`ID` returns name `peekbox` and the crate version. The client fields are ignored.

`NAMESPACE` returns `* NAMESPACE (("" "/")) NIL NIL`.

`LIST` returns every visible mailbox. `LSUB` returns the same set. The set is fixed.

`STATUS` supports `MESSAGES`, `RECENT`, `UIDNEXT`, `UIDVALIDITY`, and `UNSEEN`. `RECENT` is 0. `UNSEEN` counts entries with no `\Seen` flag.

`SELECT` and `EXAMINE` both return `[READ-ONLY]`. They also return flags, `EXISTS`, `RECENT 0`, `UIDVALIDITY`, and `UIDNEXT`. They do not set `\Recent`.

`FETCH` supports `FLAGS`, `UID`, `INTERNALDATE`, `RFC822.SIZE`, `RFC822`, `RFC822.HEADER`, `RFC822.TEXT`, `ENVELOPE`, `BODY`, `BODYSTRUCTURE`, `BODY[section]`, `BODY.PEEK[section]`, `BINARY[section]`, and `BINARY.PEEK[section]`. A `<start.count>` partial uses `peekbox_imap::section::slice_partial`. `UID FETCH` uses the same items.

`BODY` does not add `\Seen`. The server cannot write the flag.

`SEARCH` and `UID SEARCH` support set match, flag tests, `NOT`, `OR`, header substring, body substring, date tests, `LARGER`, and `SMALLER`. Substring match is ASCII case-insensitive on the raw header bytes or the raw body bytes. `CHARSET UTF-8` is accepted. Any other charset returns `NO`.

`NOOP` reloads the snapshot. It sends `EXPUNGE` when a uid leaves. It sends `EXISTS` when the count grows. `CHECK` returns `OK` and does not reload. `CLOSE` and `UNSELECT` leave selected state and do not expunge. `LOGOUT` sends `* BYE`, then `OK`, then it closes the socket.

## IDLE

`IDLE` sends `+ idling`. The server polls the pointer. The poll wait is `idle_poll_secs` in config. The default is 30. The minimum is 1. A new generation sends `EXPUNGE` when a uid leaves. It sends `EXISTS` when the count grows. `DONE` ends the idle. The server ends IDLE and the session when the pin age reaches `max_pin_secs`. The default is 86400.

## Writes

`peekbox_imap::reject::is_write` decides the reject set. A write gets `NO [READ-ONLY] read-only`. This includes `SUBSCRIBE` and `UNSUBSCRIBE`. An unknown command gets `BAD`.

## Metrics

The HTTP path is `/metrics` on `127.0.0.1:9090` unless config sets another address.

Expose these series:

- `peekbox_connections` as a gauge of open sockets.
- `peekbox_auth_total` with labels `mechanism`, `result`, and `account`.
- `peekbox_command_duration_seconds` as a histogram with labels `command` and `account`.
- `peekbox_errors_total` with labels `type` and `account`.
- `peekbox_garage_request_duration_seconds` with label `op`.
- `peekbox_garage_errors_total` with label `op`.
- `peekbox_cache_hits_total` and `peekbox_cache_requests_total`.
- `peekbox_manifest_age_seconds` as a gauge with labels `account` and `mailbox`.
- `peekbox_manifest_fork_total` as a counter with labels `account` and `mailbox`.
- `peekbox_manifest_count` as a gauge with labels `account` and `mailbox`.
- `peekbox_manifest_last_prune_timestamp_seconds` as a gauge with labels `account` and `mailbox`.
- `peekbox_manifest_pruned_total` as a counter with labels `account` and `mailbox`.

The fork alert and the prune alerts are in `docs/STORAGE.md`.

Before auth, `account` is an empty string. Error types are `parse`, `auth`, `store`, `tls`, and `protocol`.
