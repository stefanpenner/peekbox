#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use peekbox_auth::{login_username, Directory};

fuzz_target!(|data: &[u8]| {
    let directory = directory();
    let _ = login_username(data);
    let _ = directory.login_password(data, data);
    let mid = data.len() / 2;
    let _ = directory.login_password(&data[..mid], &data[mid..]);
    let _ = directory.plain(data);
    let _ = directory.oauthbearer(data);
    let _ = directory.xoauth2(data);
});

fn directory() -> &'static Directory {
    static DIRECTORY: OnceLock<Directory> = OnceLock::new();
    DIRECTORY.get_or_init(|| {
        Directory::from_toml(
            "introspection_url = \"http://127.0.0.1:9/introspect\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/peekbox-fuzz-no-secret\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"x\"\n\
             accounts = [\"ada\"]\n",
        )
        .expect("directory")
    })
}
