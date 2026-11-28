# peekbox

The peekbox server is read-only.

Garage is the store.

The metrics path is `/metrics`.

You can use this project under the Apache-2.0 license or the MIT license.

## How to use it

jhoard writes to Garage.

peekbox reads that bucket over IMAP.

Build the release binary.

```text
cargo build --release --manifest-path crates/peekbox/Cargo.toml
```

The binary is `release/peekbox` in the cargo target directory.

The program takes one argument. That argument is the config path.

```text
peekbox /etc/peekbox/peekbox.toml
```

The Docker entrypoint is `/peekbox`.

The image has no shell.

Put your image name where `IMAGE` is.

```text
docker run --rm -p 993:993 -v "$PWD/peekbox.toml:/etc/peekbox/peekbox.toml:ro" -v "$PWD/cert.pem:/etc/peekbox/cert.pem:ro" -v "$PWD/key.pem:/etc/peekbox/key.pem:ro" -v "$PWD/client-secret:/etc/peekbox/client-secret:ro" -v "$PWD/state:/var/lib/peekbox" IMAGE /etc/peekbox/peekbox.toml
```

PHC is the text of an argon2 password hash.

Replace `marker-hash-value` with a real PHC hash.

Replace `replace-me`.

```toml
cert_file = "/etc/peekbox/cert.pem"
key_file = "/etc/peekbox/key.pem"
introspection_url = "http://127.0.0.1:9/introspect"
client_id = "peekbox"
client_secret_file = "/etc/peekbox/client-secret"

[store]
bucket = "mail"
endpoint = "http://127.0.0.1:3900"
region = "garage"
access_key = "replace-me"
secret_key = "replace-me"
state_dir = "/var/lib/peekbox"

[[users]]
name = "ada"
password_hash = "marker-hash-value"
accounts = ["ada"]
```

