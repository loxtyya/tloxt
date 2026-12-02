use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

use grammers_session::types::PeerId;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    AppResult, Telegram,
    chats::{ChatHistory, DialogRow},
};

pub(crate) struct Cache {
    directory: PathBuf,
    pub(crate) dialogs_dirty: bool,
    pub(crate) dirty_histories: HashSet<PeerId>,
}

#[derive(Default)]
pub(crate) struct CachedData {
    pub(crate) dialogs: Vec<DialogRow>,
    pub(crate) histories: HashMap<PeerId, ChatHistory>,
}

#[derive(Serialize)]
struct HistoryRef<'a> {
    peer: PeerId,
    history: &'a ChatHistory,
}

#[derive(Deserialize)]
struct HistoryFile {
    peer: PeerId,
    history: ChatHistory,
}

impl Cache {
    pub(crate) fn new(root: &Path, account: i64) -> Self {
        Self {
            directory: root.join(format!("v1-account-{account}")),
            dialogs_dirty: false,
            dirty_histories: HashSet::new(),
        }
    }

    pub(crate) async fn load(&self) -> AppResult<CachedData> {
        let directory = self.directory.clone();
        tokio::task::spawn_blocking(move || {
            fs::create_dir_all(&directory)?;
            let mut data = CachedData {
                dialogs: read_file(&directory.join("dialogs.json"))?.unwrap_or_default(),
                ..CachedData::default()
            };
            for entry in fs::read_dir(&directory)? {
                let path = entry?.path();
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("chat-") && name.ends_with(".json"))
                    && let Some(saved) = read_file::<HistoryFile>(&path)?
                {
                    data.histories.insert(saved.peer, saved.history);
                }
            }
            Ok(data)
        })
        .await?
    }
}

impl Telegram {
    pub async fn flush_cache(&mut self) -> AppResult<()> {
        if !self.cache.dialogs_dirty && self.cache.dirty_histories.is_empty() {
            return Ok(());
        }

        let directory = self.cache.directory.clone();
        let dialogs = self.cache.dialogs_dirty.then(|| self.dialogs.clone());
        let histories = self
            .cache
            .dirty_histories
            .iter()
            .filter_map(|peer| {
                self.histories
                    .get(peer)
                    .map(|history| (*peer, history.clone()))
            })
            .collect::<Vec<_>>();
        tokio::task::spawn_blocking(move || -> AppResult<()> {
            fs::create_dir_all(&directory)?;
            for (peer, history) in &histories {
                let path =
                    directory.join(format!("chat-{}.json", peer.bot_api_dialog_id_unchecked()));
                write_file(
                    &path,
                    &HistoryRef {
                        peer: *peer,
                        history,
                    },
                )?;
            }
            if let Some(dialogs) = dialogs {
                write_file(&directory.join("dialogs.json"), &dialogs)?;
            }
            Ok(())
        })
        .await??;
        self.cache.dialogs_dirty = false;
        self.cache.dirty_histories.clear();
        Ok(())
    }
}

fn read_file<T: DeserializeOwned>(path: &Path) -> AppResult<Option<T>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    match serde_json::from_reader(BufReader::new(file)) {
        Ok(data) => Ok(Some(data)),
        Err(error) if !error.is_io() => {
            eprintln!(
                "Ignoring invalid Telegram cache file {}: {error}",
                path.display()
            );
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn write_file(path: &Path, data: &impl Serialize) -> AppResult<()> {
    let directory = path.parent().expect("cache path has a parent");
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut output = BufWriter::new(temp.as_file_mut());
        serde_json::to_writer(&mut output, data)?;
        output.flush()?;
    }
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub(crate) mod audio_bytes {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let value = String::deserialize(deserializer)?;
        STANDARD.decode(value).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chats::MessageRow;
    use grammers_session::types::{PeerAuth, PeerRef};

    #[tokio::test]
    async fn restores_history_and_pagination_for_the_same_account() -> AppResult<()> {
        let root = tempfile::tempdir()?;
        let writer = Cache::new(root.path(), 10);
        assert!(writer.load().await?.histories.is_empty());
        let peer = PeerId::channel(42).unwrap();
        let history = ChatHistory {
            next_offset: Some(15),
            messages: vec![MessageRow {
                id: 15,
                peer_id: PeerRef {
                    id: peer,
                    auth: PeerAuth::from_hash(17),
                },
                sender_name: "Alice".into(),
                text: "Voice message".into(),
                date: String::new(),
                edited: false,
                listened: false,
                outgoing: false,
                voice_message: true,
                file_name: None,
                duration: 1.5,
                buf: vec![0, 128, 255],
                reply_to_id: None,
                post: false,
                comments: 0,
            }],
        };
        let path = writer.directory.join("chat-voice.json");
        write_file(
            &path,
            &HistoryRef {
                peer,
                history: &history,
            },
        )?;
        fs::write(writer.directory.join("chat-invalid.json"), b"{")?;

        let saved = Cache::new(root.path(), 10).load().await?;
        let restored = &saved.histories[&peer];
        assert_eq!(saved.histories.len(), 1);
        assert_eq!(restored.next_offset, Some(15));
        assert_eq!(restored.messages[0].peer_id, history.messages[0].peer_id);
        assert_eq!(restored.messages[0].buf, [0, 128, 255]);
        assert!(
            Cache::new(root.path(), 11)
                .load()
                .await?
                .histories
                .is_empty()
        );

        let empty = ChatHistory {
            next_offset: None,
            messages: vec![],
        };
        write_file(
            &path,
            &HistoryRef {
                peer,
                history: &empty,
            },
        )?;
        let saved = Cache::new(root.path(), 10).load().await?;
        assert!(saved.histories[&peer].messages.is_empty());
        assert_eq!(saved.histories[&peer].next_offset, None);
        Ok(())
    }
}
