#![no_main]

use libfuzzer_sys::fuzz_target;
use peekbox_store::Manifest;

fuzz_target!(|data: &[u8]| {
    let Ok(manifest) = Manifest::parse(data) else {
        return;
    };
    let _ = manifest.canonical();
});
