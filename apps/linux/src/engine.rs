//! Loads Hirari's offline core engines on Linux using XDG directories.
//! SQLite dictionary & adblock cache open synchronously (~15ms), while UniDic loads
//! asynchronously on a background thread so the GTK4 window appears immediately.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use hirari_adblock::AdblockEngine;
use hirari_dict::DictEngine;
use hirari_nlp::HirariTokenizer;

pub struct HirariCore {
    tokenizer: Arc<OnceLock<HirariTokenizer>>,
    pub dict: Option<DictEngine>,
    pub adblock: Option<AdblockEngine>,
}

pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable = dir.join("data");
        if portable.exists() {
            return portable;
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("hirari").join("data");
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("hirari")
            .join("data");
    }
    PathBuf::from("data")
}

pub fn profile_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("hirari").join("webkit_profile");
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("hirari")
            .join("webkit_profile");
    }
    PathBuf::from("webkit_profile")
}

pub fn cache_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("hirari").join("webkit_cache");
    }
    if let Some(home) = std::env::var_os("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home)
            .join(".cache")
            .join("hirari")
            .join("webkit_cache");
    }
    PathBuf::from("webkit_cache")
}

impl HirariCore {
    pub fn load_fast() -> Rc<Self> {
        let dir = data_dir();
        let unidic_path = dir.join("unidic.dic.zst");
        let dict_path = dir.join("hirari_dict.db");
        let filters_path = dir.join("hirari_filters.dat");

        let tokenizer = Arc::new(OnceLock::new());
        if unidic_path.exists() {
            let tok_slot = Arc::clone(&tokenizer);
            std::thread::spawn(move || match HirariTokenizer::from_zst_path(&unidic_path) {
                Ok(tok) => {
                    let _ = tok_slot.set(tok);
                }
                Err(e) => eprintln!("[hirari] failed to load unidic.dic.zst: {e}"),
            });
        } else {
            eprintln!(
                "[hirari] unidic.dic.zst not found at {}",
                unidic_path.display()
            );
        }

        let dict = if dict_path.exists() {
            DictEngine::open(&dict_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_dict.db: {e}"))
                .ok()
        } else {
            eprintln!(
                "[hirari] hirari_dict.db not found at {}",
                dict_path.display()
            );
            None
        };

        let adblock = if filters_path.exists() {
            AdblockEngine::from_dat_path(&filters_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_filters.dat: {e}"))
                .ok()
        } else {
            eprintln!(
                "[hirari] hirari_filters.dat not found at {}",
                filters_path.display()
            );
            None
        };

        Rc::new(Self {
            tokenizer,
            dict,
            adblock,
        })
    }

    #[inline]
    pub fn tokenizer(&self) -> Option<&HirariTokenizer> {
        self.tokenizer.get()
    }
}
