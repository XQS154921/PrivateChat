use super::*;
use std::{fs, io::Write, sync::Arc};

#[derive(Serialize)]
pub struct ProfileInfo {
    id: String,
    name: String,
    relay: String,
    mailbox: String,
    active: bool,
}

pub struct Profiles {
    root: PathBuf,
    current: Mutex<Arc<Client>>,
    pub operation: tokio::sync::Mutex<()>,
}

impl Profiles {
    pub fn active_dir(root: &Path) -> Result<PathBuf> {
        match fs::read_to_string(root.join("active-profile")) {
            Ok(id) => Self::resolve(root, &id),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(root.to_owned()),
            Err(e) => Err(e.into()),
        }
    }

    fn resolve(root: &Path, id: &str) -> Result<PathBuf> {
        let dir = if id == "default" {
            root.to_owned()
        } else {
            let id = Uuid::parse_str(id).map_err(|_| Error::Input("无效的本机资料"))?;
            root.join("profiles").join(id.to_string())
        };
        if !dir.join("private-chat.sqlite").is_file() {
            return Err(Error::Input("找不到本机资料"));
        }
        Ok(dir)
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        let client = Arc::new(Client::open(Self::active_dir(&root)?)?);
        Ok(Self {
            root,
            current: Mutex::new(client),
            operation: Default::default(),
        })
    }

    pub fn current(&self) -> Arc<Client> {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn list(&self) -> Result<Vec<ProfileInfo>> {
        let mut ids = vec!["default".to_owned()];
        let base = self.root.join("profiles");
        if base.exists() {
            for entry in fs::read_dir(base)? {
                let id = entry?.file_name().to_string_lossy().into_owned();
                if Uuid::parse_str(&id).is_ok() {
                    ids.push(id);
                }
            }
        }
        let current = self.current();
        let mut result = vec![];
        for id in ids {
            let Ok(dir) = Self::resolve(&self.root, &id) else {
                continue;
            };
            let active = dir == current.dir;
            let client = if active {
                current.clone()
            } else {
                let Ok(client) = Client::open(dir) else {
                    continue;
                };
                Arc::new(client)
            };
            if let Ok(session) = client.session() {
                result.push(ProfileInfo {
                    id,
                    active,
                    name: session.display_name()?,
                    relay: session.account.origin.clone(),
                    mailbox: session.account.mailbox.mailbox_id.clone(),
                });
            }
        }
        Ok(result)
    }

    fn activate(&self, id: &str, client: Client) -> Result<()> {
        client.session()?;
        let mut state = self.current.lock().map_err(|_| Error::Interrupted)?;
        if !state
            .transfers
            .lock()
            .map_err(|_| Error::Interrupted)?
            .is_empty()
        {
            return Err(Error::Input("请先暂停文件传输"));
        }
        let mut marker = tempfile::NamedTempFile::new_in(&self.root)?;
        marker.write_all(id.as_bytes())?;
        marker.as_file().sync_all()?;
        marker
            .persist(self.root.join("active-profile"))
            .map_err(|e| e.error)?;
        *state = Arc::new(client);
        Ok(())
    }

    pub fn switch(&self, id: &str) -> Result<()> {
        self.activate(id, Client::open(Self::resolve(&self.root, id)?)?)
    }

    pub async fn enroll_new(&self, url: &str, name: &str, token: &str) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        let dir = self.root.join("profiles").join(&id);
        let client = Client::open(&dir)?;
        client.enroll(url, name, token).await?;
        self.activate(&id, client)
    }

    pub fn restore(&self, reader: impl std::io::Read, password: &str) -> Result<String> {
        let base = self.root.join("profiles");
        fs::create_dir_all(&base)?;
        let staging = tempfile::tempdir_in(&base)?;
        let settings = Client::unpack(staging.path(), reader, password)?;
        let test = Client::open(staging.path())?;
        test.session()?;
        test.snapshot()?;
        drop(test);
        let id = Uuid::new_v4().to_string();
        fs::rename(staging.path(), base.join(&id))?;
        self.switch(&id)?;
        Ok(settings)
    }
}
