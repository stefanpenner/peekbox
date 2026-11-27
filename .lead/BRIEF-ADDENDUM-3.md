# Addendum 3: no mutable pull state file (from Stefan, Nov 27 2026)

Drop state/{acct}/pull.json. The JMAP state tokens (Email, Mailbox, ContactCard,
AddressBook) for a batch live inside the confirm manifest that commits that batch,
so data and sync state commit in one atomic PUT and are immutable + sequenced.
On resume the writer reads state from the newest confirmed manifest (or snapshot).
Snapshots carry state too. Update STORAGE.md, TLA+ (state can never be ahead of
durable data; racing writers appear as forks, never silent overwrite), tests, and
sync jhoard's GARAGE-CONTRACT.md.
