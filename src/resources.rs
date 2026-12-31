use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

pub struct Resources {
    pub fonts: HashMap<String, Arc<Vec<u8>>>,
    pub figures: HashMap<String, Arc<usvg::Tree>>,
}

fn files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::read_dir(dir)
        .and_then(|entries| entries.map(|entry| entry.map(|e| e.path())).collect())
        .map_err(|e| format!("{}: {e}", dir.display()))
}
fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

impl Resources {
    pub fn sans_regular(&self) -> Option<&Arc<Vec<u8>>> {
        self.fonts
            .get("sans")
            .or_else(|| self.fonts.get("NotoSansSC-Regular"))
    }

    pub fn sans_bold(&self) -> Option<&Arc<Vec<u8>>> {
        if self.fonts.contains_key("sans") {
            self.fonts.get("sans-bold")
        } else {
            self.fonts.get("NotoSansSC-Bold")
        }
    }

    pub fn load(root: &Path) -> Result<Self, String> {
        let mut fonts = HashMap::new();
        for path in files(&root.join("fonts"))? {
            if !path.is_file()
                || !path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("ttf")
                        || e.eq_ignore_ascii_case("otf")
                        || e.eq_ignore_ascii_case("ttc")
                })
            {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(name) = stem.strip_prefix("KaTeX_").or(match stem {
                "NotoSerifSC-Regular"
                | "NotoSerifSC-Bold"
                | "NotoSansSC-Regular"
                | "NotoSansSC-Bold"
                | "sans-bold" => Some(stem),
                "sans" | "gb" => Some("sans"),
                _ => None,
            }) else {
                continue;
            };
            if fonts.insert(name.into(), Arc::new(read(&path)?)).is_some() {
                return Err(format!("duplicate font {name}"));
            }
        }
        if fonts.contains_key("NotoSerifSC-Regular") != fonts.contains_key("NotoSerifSC-Bold") {
            return Err("provide both NotoSerifSC-Regular.otf and NotoSerifSC-Bold.otf".into());
        }
        if fonts.contains_key("NotoSansSC-Regular") != fonts.contains_key("NotoSansSC-Bold") {
            return Err("provide both NotoSansSC-Regular.otf and NotoSansSC-Bold.otf".into());
        }
        if !fonts.contains_key("sans") && !fonts.contains_key("NotoSansSC-Regular") {
            return Err(
                "missing sans font (provide NotoSansSC-Regular.otf + NotoSansSC-Bold.otf or sans.ttc/gb.ttc)"
                    .into(),
            );
        }
        // Resource keys are logical names. Never join request input onto a disk path.
        let mut figures = HashMap::new();
        for path in files(&root.join("figs"))? {
            if !path.is_file() || !path.extension().is_some_and(|x| x == "svg") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid SVG filename")?;
            let tree = usvg::Tree::from_data(&read(&path)?, &Default::default())
                .map_err(|e| format!("{}: {e}", path.display()))?;
            figures.insert(format!("figs/{name}"), Arc::new(tree));
        }
        Ok(Self { fonts, figures })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("pagex-res-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("fonts")).unwrap();
            fs::create_dir_all(dir.join("figs")).unwrap();
            Self(dir)
        }
        fn font(&self, name: &str, bytes: &[u8]) {
            fs::write(self.0.join("fonts").join(name), bytes).unwrap();
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn validates_sans_slots_and_pairs() {
        let missing = TempDir::new();
        assert!(
            Resources::load(&missing.0)
                .err()
                .unwrap()
                .contains("missing sans font")
        );

        let half_sans = TempDir::new();
        half_sans.font("NotoSansSC-Regular.otf", b"r");
        assert!(
            Resources::load(&half_sans.0)
                .err()
                .unwrap()
                .contains("NotoSansSC-Bold.otf")
        );

        let dup = TempDir::new();
        dup.font("sans.ttc", b"s");
        dup.font("gb.ttc", b"g");
        assert!(
            Resources::load(&dup.0)
                .err()
                .unwrap()
                .contains("duplicate font sans")
        );

        let override_dir = TempDir::new();
        override_dir.font("NotoSansSC-Regular.otf", b"nr");
        override_dir.font("NotoSansSC-Bold.otf", b"nb");
        override_dir.font("gb.ttc", b"custom");
        let res = Resources::load(&override_dir.0).unwrap();
        assert_eq!(res.sans_regular().unwrap().as_slice(), b"custom");
        assert!(res.sans_bold().is_none());

        override_dir.font("sans-bold.otf", b"cb");
        let res = Resources::load(&override_dir.0).unwrap();
        assert_eq!(res.sans_bold().unwrap().as_slice(), b"cb");

        let oss_dir = TempDir::new();
        oss_dir.font("NotoSansSC-Regular.otf", b"nr");
        oss_dir.font("NotoSansSC-Bold.otf", b"nb");
        let res = Resources::load(&oss_dir.0).unwrap();
        assert_eq!(res.sans_regular().unwrap().as_slice(), b"nr");
        assert_eq!(res.sans_bold().unwrap().as_slice(), b"nb");
    }
}
