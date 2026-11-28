tip: b9f80f3129a5d0a25e883b0ebf6e91a62a854fcc
verdict: GO
tests: 26 passed, 0 failed
clippy: pedantic clean
model: A directory holds users and the client secret path. A user has a name, an argon2 hash, and account tokens. LOGIN, PLAIN, and SASL LOGIN check that hash. A bad user and a bad password share one denial. OAUTHBEARER and XOAUTH2 read the secret from the file and post the token. Success is an active token whose subject is that user.
direction: closer. The checks match the Auth section. Tests call only 127.0.0.1. The secret stays a file path. The denial text stays static. The crate sends no IMAP bytes.

findings: none

errors:
| failure point | error | expected or bug | handled at | context | test |
| bad config text | auth config | expected | `Directory::from_toml` | static detail, no cause chain | `rejects_bad_config_without_echo` |
| secret file missing | client secret file | expected | `read_secret` | static detail, no cause chain | `secret_is_read_from_the_file_at_check_time` |
| bad user or bad password | authentication failed | expected | `Directory::login` | same `Error::denied` for both | `bad_user_and_bad_password_are_the_same_error` |
| bad PLAIN, LOGIN, OAUTHBEARER, or XOAUTH2 message | authentication failed | expected | each parser | static detail | `plain_bad_user_and_bad_password_match`, `login_bad_user_and_bad_password_match`, `other_results_are_denied` |
| introspection failure, inactive token, or wrong subject | authentication failed | expected | `post`, `subject`, `accept` | static detail, no token and no secret in the text | `other_results_are_denied`, `inactive_token_matches_a_bad_password`, `subject_must_equal_the_claimed_user` |

tla: skip. The crate keeps no session state. The caller keeps the SASL LOGIN username.
