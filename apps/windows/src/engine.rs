//! Loads Hirari's offline core engines with instant startup (<200ms).
//! SQLite dictionary & adblock cache open synchronously (~15ms), while UniDic loads
//! asynchronously on a background thread so the window appears immediately.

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
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Hirari").join("data");
    }
    PathBuf::from("data")
}

pub fn profile_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Hirari").join("webview_profile");
    }
    PathBuf::from("webview_profile")
}

impl HirariCore {
    pub fn load_fast() -> Rc<Self> {
        let dir = data_dir();
        let unidic_path = dir.join("unidic.dic.zst");
        let dict_path = dir.join("hirari_dict.db");
        let filters_path = dir.join("hirari_filters.dat");

        // Load UniDic asynchronously so the browser window renders immediately (<200ms).
        let tokenizer = Arc::new(OnceLock::new());
        if unidic_path.exists() {
            let tok_slot = Arc::clone(&tokenizer);
            std::thread::spawn(move || {
                match HirariTokenizer::from_zst_path(&unidic_path) {
                    Ok(tok) => {
                        let _ = tok_slot.set(tok);
                    }
                    Err(e) => eprintln!("[hirari] failed to load unidic.dic.zst: {e}"),
                }
            });
        } else {
            eprintln!("[hirari] unidic.dic.zst not found at {}", unidic_path.display());
        }

        let dict = if dict_path.exists() {
            DictEngine::open(&dict_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_dict.db: {e}"))
                .ok()
        } else {
            eprintln!("[hirari] hirari_dict.db not found at {}", dict_path.display());
            None
        };

        let adblock = if filters_path.exists() {
            AdblockEngine::from_dat_path(&filters_path)
                .map_err(|e| eprintln!("[hirari] failed to load hirari_filters.dat: {e}"))
                .ok()
        } else {
            eprintln!("[hirari] hirari_filters.dat not found at {}", filters_path.display());
            None
        };

        Rc::new(Self {
            tokenizer,
            dict,
            adblock,
        })
    }

    /// Returns the loaded UniDic tokenizer if background initialization has finished.
    #[inline]
    pub fn tokenizer(&self) -> Option<&HirariTokenizer> {
        self.tokenizer.get()
    }
}
