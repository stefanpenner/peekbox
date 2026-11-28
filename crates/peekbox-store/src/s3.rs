//! S3 backend. Path-style URLs. The region string is `garage`. No conditional put.

use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use fs4::fs_std::FileExt;
use futures::TryStreamExt;
use object_store::aws::AmazonS3Builder;
use object_store::path::Path;
use object_store::{ObjectStore, PutPayload};

use crate::bucket::{Bucket, Meta};
use crate::catalog::{self, ContactIn, MailboxList, MailboxRow};
use crate::commit::{self, CommitAck, MailIn};
use crate::error::Error;
use crate::key::{self, may_prune};
use crate::manifest::JmapState;
use crate::policy::Policy;
use crate::store::{CommitStore, ListedManifest, ReadStore};

/// Connection settings. The secret stays in this value and is not written to a manifest.
pub struct S3Config {
    /// Bucket name.
    pub bucket: String,
    /// Endpoint URL.
    pub endpoint: String,
    /// Region. Use `garage` for Garage.
    pub region: String,
    /// Access key.
    pub access_key: String,
    /// Secret key.
    pub secret_key: String,
    /// Key prefix. Empty means the bucket root.
    pub prefix: String,
    /// Directory for `{state_dir}/peekbox-{account}.lock`.
    pub state_dir: PathBuf,
}

/// S3 store. Puts are plain puts. Garage ignores conditional headers, so this client does not send them.
pub struct S3Store {
    client: Arc<dyn ObjectStore>,
    runtime: tokio::runtime::Runtime,
    prefix: String,
    state_dir: PathBuf,
    policy: Policy,
}

struct FileGuard {
    file: std::fs::File,
}

impl Drop for FileGuard {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl S3Store {
    /// Connect. `region` defaults to `garage` when empty.
    ///
    /// # Errors
    ///
    /// Returns invalid for a bad endpoint and io when the runtime or client cannot start.
    pub fn open(config: S3Config) -> Result<Self, Error> {
        let region = if config.region.is_empty() {
            "garage".to_string()
        } else {
            config.region
        };
        let client = AmazonS3Builder::new()
            .with_bucket_name(config.bucket)
            .with_region(region)
            .with_endpoint(config.endpoint)
            .with_access_key_id(config.access_key)
            .with_secret_access_key(config.secret_key)
            .with_virtual_hosted_style_request(false)
            .with_allow_http(true)
            .build()
            .map_err(|err| Error::io(err.to_string()))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|err| Error::io(err.to_string()))?;
        Ok(Self {
            client: Arc::new(client),
            runtime,
            prefix: config.prefix.trim_matches('/').to_string(),
            state_dir: config.state_dir,
            policy: Policy::standard(),
        })
    }

    fn lock_account(&self, account: &str) -> Result<FileGuard, Error> {
        std::fs::create_dir_all(&self.state_dir).map_err(|err| Error::io(err.to_string()))?;
        let path = self
            .state_dir
            .join(format!("peekbox-{}.lock", key::path_id(account)));
        let file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|err| Error::io(err.to_string()))?;
        file.try_lock_exclusive()
            .map_err(|_| Error::lock_busy(account))?;
        Ok(FileGuard { file })
    }

    fn block<T>(&self, fut: impl std::future::Future<Output = T>) -> T {
        self.runtime.block_on(fut)
    }
}

impl ReadStore for S3Store {
    fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
        Ok(self
            .list_manifest_meta(account, mailbox)?
            .into_iter()
            .map(|row| row.key)
            .collect())
    }

    fn list_manifest_meta(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<ListedManifest>, Error> {
        let prefix = key::manifest_prefix(&self.prefix, account, mailbox);
        Ok(self
            .list_meta(&prefix)?
            .into_iter()
            .map(|meta| ListedManifest {
                key: meta.key,
                written_unix: listed_secs(meta.written_unix),
            })
            .collect())
    }

    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.get(key)?.map(|body| body.to_vec()))
    }

    fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
        self.head(&key::blob_key(&self.prefix, hash))
    }

    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .get(&key::blob_key(&self.prefix, hash))?
            .map(|body| body.to_vec()))
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
        catalog::load_mailbox_list(self, account)
    }
}

impl CommitStore for S3Store {
    fn put_blob(&self, bytes: &[u8]) -> Result<String, Error> {
        let hash = key::sha256_hex(bytes);
        let object_key = key::blob_key(&self.prefix, &hash);
        let size = u64::try_from(bytes.len()).map_err(|_| Error::invalid("blob size"))?;
        match self.head(&object_key)? {
            Some(found) if found != size => return Err(Error::conflict("blob size differs")),
            Some(_) => {}
            None => self.put(&object_key, bytes, false)?,
        }
        Ok(hash)
    }

    fn commit_mailbox(
        &self,
        account: &str,
        mailbox: &str,
        incoming: &[MailIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.lock_account(account)?;
        commit::mailbox(self, account, mailbox, incoming, state)
    }

    fn commit_mailbox_list(
        &self,
        account: &str,
        rows: &[MailboxRow],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.lock_account(account)?;
        catalog::commit_mailbox_list(self, account, rows, state)
    }

    fn commit_contacts(
        &self,
        account: &str,
        rows: &[ContactIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.lock_account(account)?;
        catalog::commit_contacts(self, account, rows, state)
    }

    fn prune_manifests(&self, account: &str, mailbox: &str) -> Result<u64, Error> {
        let _guard = self.lock_account(account)?;
        commit::prune(self, account, mailbox)
    }
}

impl Bucket for S3Store {
    fn prefix(&self) -> &str {
        &self.prefix
    }

    fn list_meta(&self, prefix: &str) -> Result<Vec<Meta>, Error> {
        let client = Arc::clone(&self.client);
        let prefix_text = prefix.to_string();
        let path = Path::parse(&prefix_text).map_err(|err| Error::invalid(err.to_string()))?;
        let metas = self.block(async move {
            client
                .list(Some(&path))
                .try_collect::<Vec<_>>()
                .await
                .map_err(|err| Error::io(err.to_string()))
        })?;
        let mut out = Vec::new();
        for meta in metas {
            let key = meta.location.to_string();
            if !under(&prefix_text, &key) {
                continue;
            }
            let written = unix_secs(meta.last_modified.timestamp());
            out.push(Meta {
                key,
                written_unix: written,
            });
        }
        out.sort_by(|left, right| left.key.cmp(&right.key));
        Ok(out)
    }

    fn get(&self, key: &str) -> Result<Option<Bytes>, Error> {
        let client = Arc::clone(&self.client);
        let path = Path::parse(key).map_err(|err| Error::invalid(err.to_string()))?;
        self.block(async move {
            match client.get(&path).await {
                Ok(result) => result
                    .bytes()
                    .await
                    .map(Some)
                    .map_err(|err| Error::io(err.to_string())),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(err) => Err(Error::io(err.to_string())),
            }
        })
    }

    fn head(&self, key: &str) -> Result<Option<u64>, Error> {
        let client = Arc::clone(&self.client);
        let path = Path::parse(key).map_err(|err| Error::invalid(err.to_string()))?;
        self.block(async move {
            match client.head(&path).await {
                Ok(meta) => Ok(Some(meta.size)),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(err) => Err(Error::io(err.to_string())),
            }
        })
    }

    fn put(&self, key: &str, body: &[u8], replace: bool) -> Result<(), Error> {
        if key.contains("pull.json") || key.contains("/state/") {
            return Err(Error::invalid("pull state file"));
        }
        if !replace {
            if let Some(old) = self.get(key)? {
                if old.as_ref() != body {
                    return Err(Error::conflict("object body differs"));
                }
                return Ok(());
            }
        }
        let client = Arc::clone(&self.client);
        let path = Path::parse(key).map_err(|err| Error::invalid(err.to_string()))?;
        let payload = PutPayload::from(Bytes::copy_from_slice(body));
        self.block(async move {
            client
                .put(&path, payload)
                .await
                .map(|_| ())
                .map_err(|err| Error::io(err.to_string()))
        })?;
        match self.get(key)? {
            Some(got) if got.as_ref() == body => Ok(()),
            Some(_) => Err(Error::conflict("object body differs")),
            None => Err(Error::missing("put")),
        }
    }

    fn delete_manifest(&self, key: &str) -> Result<(), Error> {
        if !may_prune(key) {
            return Err(Error::invalid("refuse delete"));
        }
        let client = Arc::clone(&self.client);
        let path = Path::parse(key).map_err(|err| Error::invalid(err.to_string()))?;
        self.block(async move {
            client
                .delete(&path)
                .await
                .map_err(|err| Error::io(err.to_string()))
        })
    }

    fn now(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_secs())
    }

    fn policy(&self) -> Policy {
        self.policy.clone()
    }
}

/// Unix seconds for one list stamp.
///
/// A negative stamp is not unix 0. `u64::MAX` has age 0, so prune does not select it.
fn unix_secs(seconds: i64) -> u64 {
    u64::try_from(seconds).unwrap_or(u64::MAX)
}

/// Reader age. `u64::MAX` is a negative stamp, so the age stays absent.
fn listed_secs(written: u64) -> Option<u64> {
    if written == u64::MAX {
        None
    } else {
        Some(written)
    }
}

fn under(prefix: &str, key: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    key.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Optional live check. It does nothing when `PEEKBOX_S3_ENDPOINT` is unset.
#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{listed_secs, unix_secs, S3Config, S3Store};
    use crate::commit::MailIn;
    use crate::manifest::JmapState;
    use crate::prune::{select_prune, PruneRecord};
    use crate::store::{read_mailbox, CommitStore};

    #[test]
    fn a_negative_stamp_is_not_a_prune_age() {
        assert_ne!(unix_secs(-1), 0);
        assert_eq!(listed_secs(unix_secs(-1)), None);
        assert_eq!(unix_secs(0), 0);
        assert_eq!(listed_secs(0), Some(0));
        assert_eq!(listed_secs(15), Some(15));
        let key = "manifests/acct/box/00000000000000000001-0123456789abcdef.json";
        let record = PruneRecord {
            key: key.to_string(),
            seq: 1,
            written_unix: unix_secs(-1),
            jmap_ids: vec!["A".to_string()],
        };
        let ids = BTreeSet::from(["A".to_string()]);
        let now = 1_700_000_000;
        let selected = select_prune(&[record], 9, &ids, now, 10).unwrap();
        assert!(selected.is_empty());
    }

    #[test]
    fn s3_round_trip_when_endpoint_is_set() {
        let Ok(endpoint) = std::env::var("PEEKBOX_S3_ENDPOINT") else {
            return;
        };
        if endpoint.is_empty() {
            return;
        }
        let bucket = std::env::var("PEEKBOX_S3_BUCKET").unwrap_or_else(|_| "peekbox".to_string());
        let access =
            std::env::var("PEEKBOX_S3_ACCESS_KEY").unwrap_or_else(|_| "peekbox".to_string());
        let secret =
            std::env::var("PEEKBOX_S3_SECRET_KEY").unwrap_or_else(|_| "peekbox".to_string());
        let state = std::env::temp_dir().join("peekbox-store-s3-lock");
        let store = S3Store::open(S3Config {
            bucket,
            endpoint,
            region: "garage".to_string(),
            access_key: access,
            secret_key: secret,
            prefix: "peekbox-test".to_string(),
            state_dir: state,
        })
        .expect("s3 open");
        let tokens = JmapState::new("s1", "m1", "c1", "a1").unwrap();
        let mail = MailIn {
            jmap_id: "A".to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            body: b"hello".to_vec(),
        };
        let _ = store
            .commit_mailbox("acct", "box", &[mail], &tokens)
            .expect("commit");
        let view = read_mailbox(&store, "acct", "box", None).expect("read");
        assert_eq!(view.entries.len(), 1);
    }
}
