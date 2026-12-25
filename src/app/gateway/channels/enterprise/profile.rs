//! One local, Windows-user-protected bot per channel and app data directory.
//! Never persist message content, access tokens, Agent routes or CLI secrets.
use super::{Channel, Credentials, Error, Guard, Result};
use ai_terminal::user_protection::protect;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Serialize, Deserialize)]
struct Record<C = Credentials> {
    channel: Channel,
    credentials: C,
}
#[derive(Default, Clone)]
pub(in crate::app::gateway) struct Profile(Option<Arc<Store>>);
struct Store {
    channel: Channel,
    path: PathBuf,
    // Serializes explicit removal with the last commit from a closing worker.
    saved: Mutex<Option<String>>,
}

impl Profile {
    pub fn open(root: &Path, channel: Channel) -> Self {
        let file = match channel {
            Channel::Wechat => return Self::default(),
            Channel::Feishu => "feishu.dpapi",
            Channel::DingTalk => "dingtalk.dpapi",
            Channel::WeCom => "wecom.dpapi",
        };
        let path = root.join("private").join(file);
        let saved = match read(&path, channel) {
            Ok(record) => Some(record.credentials.id),
            Err(_) if path.exists() => Some(String::new()), // unreadable, allow explicit removal
            Err(_) => None,
        };
        Self(Some(Arc::new(Store {
            path,
            channel,
            saved: Mutex::new(saved),
        })))
    }
    #[cfg(test)]
    pub fn seed_test(&self) {
        self.save(
            &Guard::default(),
            &Credentials {
                id: "demo-bot".into(),
                secret: "private-secret".into(),
            },
        )
        .unwrap();
    }
    pub fn id(&self) -> Option<String> {
        self.0.as_ref()?.saved.lock().ok()?.clone()
    }
    pub fn clear(&self) -> Result<()> {
        let store = self.0.as_ref().ok_or(Error::Storage)?;
        let mut saved = store.saved.lock().map_err(|_| Error::Storage)?;
        if let Err(e) = fs::remove_file(&store.path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Error::Storage);
        }
        *saved = None;
        Ok(())
    }

    // A blank password can only reuse this channel's exact saved identifier.
    pub(super) fn resolve(&self, credentials: &mut Credentials) -> Result<()> {
        if !credentials.secret.is_empty() {
            return credentials.valid().then_some(()).ok_or(Error::Bot);
        }
        let store = self.0.as_ref().ok_or(Error::Storage)?;
        let record = read(&store.path, store.channel)?;
        if record.credentials.id != credentials.id {
            return Err(Error::Storage);
        }
        *credentials = record.credentials;
        Ok(())
    }

    pub(super) fn save(&self, guard: &Guard, credentials: &Credentials) -> Result<()> {
        let Some(store) = self.0.as_ref() else {
            return Ok(());
        };
        guard.check()?;
        let bytes = serde_json::to_vec(&Record {
            channel: store.channel,
            credentials,
        })
        .map_err(|_| Error::Storage)?;
        let sealed = protect(&bytes, true).map_err(|_| Error::Storage)?;
        let dir = store.path.parent().ok_or(Error::Storage)?;
        fs::create_dir_all(dir).map_err(|_| Error::Storage)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| Error::Storage)?;
        tmp.write_all(&sealed).map_err(|_| Error::Storage)?;
        tmp.as_file().sync_all().map_err(|_| Error::Storage)?;
        let mut saved = store.saved.lock().map_err(|_| Error::Storage)?;
        guard.check()?;
        tmp.persist(&store.path).map_err(|_| Error::Storage)?;
        *saved = Some(credentials.id.clone());
        Ok(())
    }
}

fn read(path: &Path, channel: Channel) -> Result<Record> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(16385).read_to_end(&mut bytes))
        .map_err(|_| Error::Storage)?;
    if bytes.is_empty() || bytes.len() > 16384 {
        return Err(Error::Storage);
    }
    let plain = protect(&bytes, false).map_err(|_| Error::Storage)?;
    let record: Record = serde_json::from_slice(&plain).map_err(|_| Error::Storage)?;
    if record.channel != channel || !record.credentials.valid() {
        return Err(Error::Storage);
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_isolated_and_reconnect_requires_an_exact_bot_id() {
        let root = tempfile::tempdir().unwrap();
        let guard = Guard::default();
        for channel in [Channel::DingTalk, Channel::Feishu, Channel::WeCom] {
            let store = Profile::open(root.path(), channel);
            assert!(store.id().is_none());
            let c = Credentials::sample();
            store.save(&guard, &c).unwrap();
            let mut blank = Credentials {
                id: c.id.clone(),
                secret: String::new(),
            };
            store.resolve(&mut blank).unwrap();
            assert_eq!(blank.secret, c.secret);
            let path = &store.0.as_ref().unwrap().path;
            let data = fs::read(path).unwrap();
            assert!(
                !data
                    .windows(c.secret.len())
                    .any(|w| w == c.secret.as_bytes())
            );
            assert!(read(path, Channel::Wechat).is_err());
            let again = Profile::open(root.path(), channel);
            again.resolve(&mut blank).unwrap();
            blank.secret.clear();
            again.resolve(&mut blank).unwrap();
            assert_eq!(blank.secret, c.secret);
            blank.id.push('2');
            blank.secret.clear();
            assert!(again.resolve(&mut blank).is_err());
            let canceled = Guard::default();
            canceled.cancel();
            assert!(again.save(&canceled, &c).is_err());
            assert_eq!(read(path, channel).unwrap().credentials.id, c.id);
            fs::write(path, b"corrupt").unwrap();
            assert!(again.resolve(&mut blank).is_err());
            again.clear().unwrap();
            assert!(!path.exists() && again.id().is_none());
        }
        assert!(Profile::open(root.path(), Channel::Wechat).0.is_none());
    }
}
