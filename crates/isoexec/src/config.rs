use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_DATA_DIR: &str = r"D:\Programs\isoexec";
pub const PROFILES_FILE: &str = r"D:\Programs\isoexec\profiles.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OwnFolderMode {
    #[default]
    Sandbox,
    DirectWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FolderMode {
    #[default]
    ReadOnly,
    ReadWrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtraFolder {
    pub path: String,
    pub mode: FolderMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub target_path: String,
    pub args: String,
    pub own_folder_mode: OwnFolderMode,
    pub internet_allowed: bool,
    pub auto_delete: bool,
    pub extra_folders: Vec<ExtraFolder>,
}

impl Profile {
    pub fn new_for_target(target: &str) -> Self {
        let p = Path::new(target);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("app")
            .to_string();
        Self {
            id: profile_id_for_path(target),
            name,
            target_path: target.to_string(),
            args: String::new(),
            own_folder_mode: OwnFolderMode::Sandbox,
            internet_allowed: false,
            auto_delete: false,
            extra_folders: Vec::new(),
        }
    }

    pub fn target_dir(&self) -> Option<PathBuf> {
        Path::new(&self.target_path).parent().map(|p| p.to_path_buf())
    }
}

pub fn profile_id_for_path(path: &str) -> String {
    let norm = path.trim().to_lowercase();
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in norm.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("iso_{:012x}", hash & 0xFFFF_FFFF_FFFF)
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ProfileStore {
    pub profiles: HashMap<String, Profile>,
}

impl ProfileStore {
    pub fn load() -> Self {
        let Ok(data) = fs::read_to_string(PROFILES_FILE) else {
            return Self::default();
        };
        serde_json::from_str(&data).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(APP_DATA_DIR).map_err(|e| format!("Не удалось создать папку профиля: {e}"))?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Ошибка сериализации: {e}"))?;
        fs::write(PROFILES_FILE, json).map_err(|e| format!("Не удалось сохранить profiles.json: {e}"))
    }

    pub fn get_by_id(&self, id: &str) -> Option<Profile> {
        self.profiles.get(id).cloned()
    }

    pub fn get_or_default_for_target(&self, target: &str) -> Profile {
        let id = profile_id_for_path(target);
        self.profiles
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Profile::new_for_target(target))
    }

    pub fn upsert(&mut self, profile: Profile) {
        self.profiles.insert(profile.id.clone(), profile);
    }
}
