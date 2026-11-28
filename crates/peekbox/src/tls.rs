//! TLS material. The process installs the ring provider once.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;

use crate::error::Error;

/// Install the ring crypto provider. A second call is a no-op.
pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Build a server config from an already parsed chain and key.
///
/// # Errors
///
/// [`Error::tls`] when rustls rejects the chain or the key.
pub fn server_config(
    certs: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<Arc<ServerConfig>, Error> {
    install_crypto();
    if certs.is_empty() {
        return Err(Error::tls());
    }
    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|_| Error::tls())?;
    Ok(Arc::new(config))
}

/// Load a PEM certificate chain and a PEM private key.
///
/// # Errors
///
/// [`Error::tls`] when a file is missing or the PEM is not a server certificate.
pub fn load_files(cert_file: &Path, key_file: &Path) -> Result<Arc<ServerConfig>, Error> {
    let certs = load_certs(cert_file)?;
    let key = load_key(key_file)?;
    server_config(certs, key)
}

fn load_certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, Error> {
    let file = File::open(path).map_err(|_| Error::tls())?;
    let mut reader = BufReader::new(file);
    let certs = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Error::tls())?;
    if certs.is_empty() {
        return Err(Error::tls());
    }
    Ok(certs)
}

fn load_key(path: &Path) -> Result<PrivateKeyDer<'static>, Error> {
    let file = File::open(path).map_err(|_| Error::tls())?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::private_key(&mut reader)
        .map_err(|_| Error::tls())?
        .ok_or_else(Error::tls)
}
