//! Peekbox IMAP. Help stops the process. A config path serves until Ctrl-C.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use peekbox::{serve, Config, Error, SharedStore};
use peekbox_store::S3Store;
use zeroize::Zeroize;

const USAGE: &str = "usage: peekbox <config>\n\nThe one argument is the TOML config path.";

/// The first argument, before the process opens a file.
enum Answer<'a> {
    Stop { code: u8, text: &'static str },
    Open(&'a str),
}

fn answer(arg: Option<&str>) -> Result<Answer<'_>, Error> {
    match arg {
        None => Err(Error::config()),
        Some("--help" | "-h") => Ok(Answer::Stop {
            code: 0,
            text: USAGE,
        }),
        Some(path) => Ok(Answer::Open(path)),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    match answer(arg.as_deref()) {
        Ok(Answer::Stop { code, text }) => {
            println!("{text}");
            ExitCode::from(code)
        }
        Ok(Answer::Open(path)) => match serve_config(path).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => fail(err),
        },
        Err(err) => fail(err),
    }
}

fn fail(err: Error) -> ExitCode {
    eprintln!("peekbox: {err}");
    ExitCode::from(1)
}

async fn serve_config(path: &str) -> Result<(), Error> {
    let meta = std::fs::metadata(path).map_err(|_| Error::config())?;
    if meta.len() > 1_048_576 {
        return Err(Error::config());
    }
    let mut text = std::fs::read_to_string(path).map_err(|_| Error::config())?;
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
    let poll = settings.idle_poll();
    let bound = serve(settings, tls, SharedStore::new(opened, poll)).await?;
    tokio::signal::ctrl_c().await.map_err(|_| Error::signal())?;
    drop(bound);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{answer, Answer, Error};

    #[test]
    fn help_flags_return_usage_and_success() {
        for flag in ["--help", "-h"] {
            let Answer::Stop { code, text } = answer(Some(flag)).expect(flag) else {
                panic!("{flag} is not help");
            };
            assert_eq!(code, 0, "{flag}");
            assert!(
                text.to_ascii_lowercase().contains("usage"),
                "{flag} text: {text}"
            );
            assert!(
                text.contains("The one argument is the TOML config path."),
                "{flag} text: {text}"
            );
        }
    }

    #[test]
    fn missing_argument_is_still_an_error() {
        let Err(err) = answer(None) else {
            panic!("missing argument is not an error");
        };
        assert_eq!(err, Error::config());
    }

    #[test]
    fn other_argument_is_the_config_path() {
        for arg in ["app.toml", "--help.txt", "--helper", "-help"] {
            match answer(Some(arg)).expect(arg) {
                Answer::Open(path) => assert_eq!(path, arg),
                Answer::Stop { .. } => panic!("{arg} is help"),
            }
        }
    }
}
