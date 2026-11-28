//! Peekbox IMAP. The process reads config, then serves until Ctrl-C.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use peekbox::{serve, Config, Error, SharedStore};
use peekbox_store::S3Store;
use zeroize::Zeroize;

#[tokio::main]
async fn main() -> ExitCode {
    if let Err(err) = run().await {
        eprintln!("peekbox: {err}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

async fn run() -> Result<(), Error> {
    let path = std::env::args().nth(1).ok_or_else(Error::config)?;
    let meta = std::fs::metadata(&path).map_err(|_| Error::config())?;
    if meta.len() > 1_048_576 {
        return Err(Error::config());
    }
    let mut text = std::fs::read_to_string(&path).map_err(|_| Error::config())?;
    let parsed = Config::from_toml(&text);
    text.zeroize();
    let mut config = parsed?;
    tracing_subscriber::fmt()
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();
    let tls = peekbox::load_files(config.cert_file(), config.key_file())?;
    let settings = config.settings();
    let store = config.take_store().ok_or_else(Error::store)?;
    let opened = S3Store::open(store.into_s3()).map_err(|_| Error::store())?;
    let bound = serve(settings, tls, SharedStore::new(opened)).await?;
    tokio::signal::ctrl_c().await.map_err(|_| Error::signal())?;
    drop(bound);
    Ok(())
}
