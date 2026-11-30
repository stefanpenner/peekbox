//! Garage mail store for the v1 contract.
//! A reader uses [`ReadStore`]. A writer uses [`CommitStore`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bucket;
mod cache;
mod read;

pub mod catalog;
pub mod commit;
pub mod error;
pub mod key;
pub mod keywords;
pub mod manifest;
pub mod memory;
pub mod merge;
pub mod policy;
pub mod prune;
pub mod resume;
pub mod s3;
pub mod seqmap;
pub mod store;
pub mod uid;
pub mod view;

pub use cache::Cached;
pub use catalog::{ContactIn, MailboxList, MailboxRole, MailboxRow};
pub use commit::{CommitAck, MailIn};
pub use error::{Error, ErrorKind};
pub use manifest::{Entry, JmapState, Kind, Manifest};
pub use memory::MemoryStore;
pub use policy::Policy;
pub use resume::Resume;
pub use s3::{S3Config, S3Store};
pub use store::{read_mailbox, CommitStore, ListedManifest, ReadStore};

#[cfg(test)]
mod test_state;
