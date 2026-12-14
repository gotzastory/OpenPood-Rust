use std::path::PathBuf;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppCategory {
    Email,
    Chat,
    Code,
    Docs,
    #[default]
    General,
}

impl AppCategory {
    pub fn prompt_context(self) -> &'static str {
        match self {
            Self::Email => "อีเมล (ชัดเจน แบ่งย่อหน้าให้เหมาะกับการส่งอีเมล)",
            Self::Chat => "แชต/ข้อความสนทนา (ข้อความสั้น อ่านง่าย ไม่ต้องขึ้นต้นหรือลงท้ายแบบจดหมาย)",
            Self::Code => "โค้ดหรือเทอร์มินัล (คงชื่อตัวแปร คำสั่ง และศัพท์เทคนิคภาษาอังกฤษตามเดิมอย่างแม่นยำ)",
            Self::Docs => "เอกสารหรืองานเขียน (จัดรูปประโยคและวรรคตอนให้สละสลวยและอ่านต่อเนื่อง)",
            Self::General => "ข้อความทั่วไป",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PolishTone {
    #[default]
    Default,
    Formal,
    Casual,
    Concise,
}

impl PolishTone {
    pub fn prompt_guidance(self) -> &'static str {
        match self {
            Self::Default => "โทนภาษา: ปกติ คงระดับภาษาตามผู้พูด",
            Self::Formal => "โทนภาษา: ทางการ — เปลี่ยนภาษาพูดเป็นภาษาเขียนสุภาพทั้งข้อความ: เปลี่ยนคำภาษาปากเป็นคำมาตรฐาน (เดี๋ยว→จะ, นิดนึง→เล็กน้อย, เยอะ→มาก, พอดี→เนื่องจาก) ตัดคำลงท้ายภาษาพูด (นะ, อ่ะ, จ้า, เนอะ, ล่ะ) เปลี่ยนสรรพนามกันเอง (เรา, เค้า, แก) เป็นสรรพนามสุภาพหรือละประธาน ใช้ ผม/ดิฉัน/ครับ/ค่ะ เฉพาะเมื่อต้นฉบับบอกเพศผู้พูดไว้ ห้ามเติม ครับ/ค่ะ เอง (ตัวอย่าง: \"เดี๋ยวเราส่งไฟล์ให้พรุ่งนี้นะ\" → \"จะส่งไฟล์ให้ในวันพรุ่งนี้\")",
            Self::Concise => "โทนภาษา: กระชับ — เรียบเรียงใหม่ให้สั้นที่สุด ตัดคำเกริ่น คำเชื่อมฟุ่มเฟือย คำซ้ำ และคำลงท้ายที่ไม่มีความหมาย (นะ, อ่ะ, คือว่า) ใช้ประโยคสั้นหรือวลีได้ แต่ต้องคงข้อเท็จจริงครบทุกข้อ ใช้ระดับภาษากลางๆ (ตัวอย่าง: \"คือว่าตอนนี้เรายังไม่ได้เช็กไฟล์นั้นเลยอ่ะ\" → \"ยังไม่ได้เช็กไฟล์นั้น\")",
            Self::Casual => "โทนภาษา: เป็นกันเอง — ใช้ภาษาพูดสุภาพแบบคุยกับเพื่อนร่วมงาน คงคำภาษาพูดและคำลงท้ายของผู้พูดไว้ (ห้ามแก้ นิดนึง→นิดหนึ่ง) เปลี่ยนคำเขียนแข็งๆ เป็นคำพูดทั่วไป (เนื่องจาก→เพราะ, ดำเนินการ→ทำ, ล่าช้า→ช้า) ห้ามใช้คำหยาบหรือสแลงที่ผู้พูดไม่ได้ใช้ (ตัวอย่าง: \"ขออภัยในความล่าช้า จะดำเนินการส่งเอกสารภายในวันนี้\" → \"ขอโทษที่ช้า เดี๋ยวส่งเอกสารให้วันนี้\")",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppProfile {
    pub process_name: String,
    pub display_name: String,
    #[serde(default)]
    pub category: AppCategory,
    #[serde(default = "default_true")]
    pub polish_enabled: bool,
    #[serde(default)]
    pub tone: PolishTone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAppContext {
    pub category: AppCategory,
    pub polish_enabled: bool,
    pub tone: PolishTone,
}

impl Default for ResolvedAppContext {
    fn default() -> Self {
        Self {
            category: AppCategory::General,
            polish_enabled: true,
            tone: PolishTone::Default,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppProfilesFile {
    #[serde(default)]
    profiles: Vec<AppProfile>,
}

pub fn normalize_process_name(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed.as_str());
    base.strip_suffix(".exe").unwrap_or(base).trim().to_string()
}

pub fn default_profiles() -> Vec<AppProfile> {
    vec![
        AppProfile {
            process_name: "outlook".into(),
            display_name: "Outlook".into(),
            category: AppCategory::Email,
            polish_enabled: true,
            tone: PolishTone::Formal,
        },
        AppProfile {
            process_name: "olk".into(),
            display_name: "Outlook (New)".into(),
            category: AppCategory::Email,
            polish_enabled: true,
            tone: PolishTone::Formal,
        },
        AppProfile {
            process_name: "line".into(),
            display_name: "LINE".into(),
            category: AppCategory::Chat,
            polish_enabled: true,
            tone: PolishTone::Casual,
        },
        AppProfile {
            process_name: "discord".into(),
            display_name: "Discord".into(),
            category: AppCategory::Chat,
            polish_enabled: true,
            tone: PolishTone::Casual,
        },
        AppProfile {
            process_name: "slack".into(),
            display_name: "Slack".into(),
            category: AppCategory::Chat,
            polish_enabled: true,
            tone: PolishTone::Default,
        },
        AppProfile {
            process_name: "code".into(),
            display_name: "VS Code".into(),
            category: AppCategory::Code,
            polish_enabled: true,
            tone: PolishTone::Concise,
        },
        AppProfile {
            process_name: "windowsterminal".into(),
            display_name: "Windows Terminal".into(),
            category: AppCategory::Code,
            polish_enabled: false,
            tone: PolishTone::Concise,
        },
        AppProfile {
            process_name: "winword".into(),
            display_name: "Microsoft Word".into(),
            category: AppCategory::Docs,
            polish_enabled: true,
            tone: PolishTone::Formal,
        },
        AppProfile {
            process_name: "notion".into(),
            display_name: "Notion".into(),
            category: AppCategory::Docs,
            polish_enabled: true,
            tone: PolishTone::Default,
        },
    ]
}

fn infer_category(process_name: &str) -> AppCategory {
    match process_name {
        "outlook" | "olk" | "thunderbird" | "hxmail" => AppCategory::Email,
        "line" | "discord" | "slack" | "ms-teams" | "teams" | "telegram" | "whatsapp"
        | "messenger" => AppCategory::Chat,
        "code" | "cursor" | "windsurf" | "idea64" | "devenv" | "windowsterminal" | "wt"
        | "powershell" | "pwsh" | "cmd" => AppCategory::Code,
        "winword" | "notion" | "obsidian" | "notepad" | "notepad++" => AppCategory::Docs,
        _ => AppCategory::General,
    }
}

fn app_profiles_path() -> PathBuf {
    super::store_directory().join("app-profiles.json")
}

pub struct AppProfilesStore {
    path: PathBuf,
    data: RwLock<AppProfilesFile>,
    load_warning: parking_lot::Mutex<Option<String>>,
    persist_blocked: bool,
}

impl AppProfilesStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        Self::load_from(app_profiles_path())
    }

    fn load_from(path: PathBuf) -> Self {
        let (data, load_warning, persist_blocked) =
            match super::load_json_or_backup::<AppProfilesFile>(&path, "app-profiles.json") {
                super::LoadOutcome::Loaded(d) => (d, None, false),
                super::LoadOutcome::Missing => (
                    AppProfilesFile {
                        profiles: default_profiles(),
                    },
                    None,
                    false,
                ),
                super::LoadOutcome::CorruptBackup { backup_path } => (
                    AppProfilesFile {
                        profiles: default_profiles(),
                    },
                    Some(backup_path),
                    false,
                ),
                super::LoadOutcome::Failed => (
                    AppProfilesFile {
                        profiles: default_profiles(),
                    },
                    None,
                    true,
                ),
            };
        Self {
            path,
            data: RwLock::new(data),
            load_warning: parking_lot::Mutex::new(load_warning),
            persist_blocked,
        }
    }

    pub fn take_load_warning(&self) -> Option<String> {
        self.load_warning.lock().take()
    }

    fn persist(&self, data: &AppProfilesFile) -> Result<(), String> {
        if self.persist_blocked {
            return Err("โปรไฟล์แอปเดิมอ่านไม่ได้ จึงไม่บันทึกทับ กรุณาตรวจสิทธิ์ไฟล์".to_string());
        }
        let json = serde_json::to_string_pretty(data)
            .map_err(|_| "บันทึกโปรไฟล์แอปไม่สำเร็จ".to_string())?;
        super::write_atomic(&self.path, json.as_bytes())
            .map_err(|_| "บันทึกโปรไฟล์แอปไม่สำเร็จ".to_string())
    }

    pub fn list(&self) -> Vec<AppProfile> {
        self.data.read().profiles.clone()
    }

    pub fn upsert(&self, profile: AppProfile) -> Result<Vec<AppProfile>, String> {
        let process_name = normalize_process_name(&profile.process_name);
        if process_name.is_empty() {
            return Err("กรุณาระบุชื่อโปรเซสของแอป เช่น code หรือ line".into());
        }
        let display_name = {
            let trimmed = profile.display_name.trim();
            if trimmed.is_empty() {
                process_name.clone()
            } else {
                trimmed.to_string()
            }
        };
        let cleaned = AppProfile {
            process_name: process_name.clone(),
            display_name,
            category: profile.category,
            polish_enabled: profile.polish_enabled,
            tone: profile.tone,
        };
        let mut data = self.data.write();
        if let Some(existing) = data
            .profiles
            .iter_mut()
            .find(|item| item.process_name == process_name)
        {
            *existing = cleaned;
        } else {
            data.profiles.push(cleaned);
        }
        self.persist(&data)?;
        Ok(data.profiles.clone())
    }

    pub fn remove(&self, process_name: &str) -> Result<Vec<AppProfile>, String> {
        let key = normalize_process_name(process_name);
        let mut data = self.data.write();
        data.profiles.retain(|item| item.process_name != key);
        self.persist(&data)?;
        Ok(data.profiles.clone())
    }

    pub fn resolve_for_process(&self, process_name: Option<&str>) -> ResolvedAppContext {
        let Some(raw) = process_name else {
            return ResolvedAppContext::default();
        };
        let key = normalize_process_name(raw);
        if key.is_empty() {
            return ResolvedAppContext::default();
        }
        if let Some(profile) = self
            .data
            .read()
            .profiles
            .iter()
            .find(|item| item.process_name == key)
        {
            return ResolvedAppContext {
                category: profile.category,
                polish_enabled: profile.polish_enabled,
                tone: profile.tone,
            };
        }
        ResolvedAppContext {
            category: infer_category(&key),
            polish_enabled: true,
            tone: PolishTone::Default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_store_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "openpood-app-profiles-{name}-{}.json",
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn normalizes_exe_paths_and_case() {
        assert_eq!(normalize_process_name(r"C:\Program Files\VS Code\Code.EXE"), "code");
        assert_eq!(normalize_process_name("  LINE.exe "), "line");
        assert_eq!(normalize_process_name("slack"), "slack");
        assert_eq!(normalize_process_name("   "), "");
    }

    #[test]
    fn persists_upsert_and_remove_and_resolves_profiles() {
        let path = temp_store_path("roundtrip");
        let store = AppProfilesStore::load_from(path.clone());
        assert!(!store.list().is_empty());

        let updated = store
            .upsert(AppProfile {
                process_name: "Cursor.exe".into(),
                display_name: "Cursor".into(),
                category: AppCategory::Code,
                polish_enabled: false,
                tone: PolishTone::Concise,
            })
            .expect("upsert succeeds");
        assert!(updated.iter().any(|p| p.process_name == "cursor"));

        let reloaded = AppProfilesStore::load_from(path.clone());
        let resolved = reloaded.resolve_for_process(Some("Cursor.exe"));
        assert_eq!(
            resolved,
            ResolvedAppContext {
                category: AppCategory::Code,
                polish_enabled: false,
                tone: PolishTone::Concise,
            }
        );

        let after_remove = reloaded.remove("cursor").expect("remove succeeds");
        assert!(!after_remove.iter().any(|p| p.process_name == "cursor"));
        // Falls back to inferred category when removed
        assert_eq!(
            reloaded.resolve_for_process(Some("cursor")).category,
            AppCategory::Code
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn unknown_process_falls_back_to_general_default() {
        let path = temp_store_path("unknown");
        let store = AppProfilesStore::load_from(path);
        assert_eq!(
            store.resolve_for_process(Some("some-random-app.exe")),
            ResolvedAppContext::default()
        );
        assert_eq!(store.resolve_for_process(None), ResolvedAppContext::default());
    }

    #[test]
    fn corrupt_app_profiles_creates_backup_and_warns() {
        let dir = temp_store_path("corrupt");
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("app-profiles.json");
        fs::write(&path, b"{broken").expect("write broken");

        let store = AppProfilesStore::load_from(path.clone());
        let warning = store.take_load_warning().expect("warning expected");
        assert!(warning.contains("app-profiles.json.corrupt-"));
        assert_eq!(fs::read(&warning).expect("read backup"), b"{broken");
        assert!(!path.exists());

        store.remove("nonexistent").expect("persist after backup");
        assert!(path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_blocked_when_app_profiles_unreadable() {
        let dir = temp_store_path("blocked");
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("app-profiles.json");
        fs::create_dir_all(&path).expect("dir sentinel");

        let store = AppProfilesStore::load_from(path);
        let err = store.remove("code").expect_err("persist should be blocked");
        assert!(err.contains("อ่านไม่ได้"));

        let _ = fs::remove_dir_all(&dir);
    }
}
