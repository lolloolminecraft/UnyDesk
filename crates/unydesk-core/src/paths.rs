use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub is_portable: bool,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub secrets_file: PathBuf,
    pub logs_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub backups_dir: PathBuf,
}

impl AppPaths {
    pub fn detect(force_portable: bool) -> Self {
        let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        let exe_dir = exe_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        let flag_exists = exe_dir.join("portable.flag").exists()
            || exe_dir.join("unydesk.portable").exists()
            || std::env::args().any(|a| a == "--portable");

        let is_portable = force_portable || flag_exists;

        let data_dir = if is_portable {
            exe_dir.join("data")
        } else {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| exe_dir.join("data"))
                .join("UnyDesk")
        };

        let logs_dir = data_dir.join("logs");
        let temp_dir = data_dir.join("tmp");
        let bin_dir = data_dir.join("bin");
        let backups_dir = data_dir.join("backups");
        let config_file = data_dir.join("config.json");
        let secrets_file = data_dir.join("secrets.dpapi");

        for dir in [&data_dir, &logs_dir, &temp_dir, &bin_dir, &backups_dir] {
            let _ = std::fs::create_dir_all(dir);
        }

        Self {
            is_portable,
            exe_dir,
            data_dir,
            config_file,
            secrets_file,
            logs_dir,
            temp_dir,
            bin_dir,
            backups_dir,
        }
    }

    pub fn local_tool(&self, name: &str) -> PathBuf {
        let local = self.bin_dir.join(name);
        if local.is_file() { local } else { PathBuf::from(name) }
    }

    pub fn for_custom_root(data_dir: PathBuf, is_portable: bool) -> Self {
        let logs_dir = data_dir.join("logs");
        let temp_dir = data_dir.join("tmp");
        let bin_dir = data_dir.join("bin");
        let backups_dir = data_dir.join("backups");
        let config_file = data_dir.join("config.json");
        let secrets_file = data_dir.join("secrets.dpapi");
        for dir in [&data_dir, &logs_dir, &temp_dir, &bin_dir, &backups_dir] {
            let _ = std::fs::create_dir_all(dir);
        }
        Self {
            is_portable,
            exe_dir: data_dir.clone(),
            data_dir,
            config_file,
            secrets_file,
            logs_dir,
            temp_dir,
            bin_dir,
            backups_dir,
        }
    }
}
