use flate2::read::GzDecoder;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

#[cfg(any(target_os = "android", target_os = "windows"))]
const EMBEDDED_VAULT_GZ: &[u8] = include_bytes!("../resources/bible_vault.db.gz");
#[cfg(any(target_os = "android", target_os = "windows"))]
const EMBEDDED_STUDY_GZ: &[u8] = include_bytes!("../resources/study_vault.db.gz");

struct AppState {
    vault: Mutex<Option<Connection>>,
    study: Mutex<Option<Connection>>,
    custom: Mutex<Option<Connection>>,
    prefs: Mutex<Option<Connection>>,
    data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
}

#[derive(Serialize)]
struct TranslationInfo {
    code: String,
    name: String,
}

#[derive(Serialize, Clone)]
struct DictInfo {
    code: String,
    name: String,
    lens: String,
    is_custom: bool,
}

#[derive(Serialize)]
struct BookInfo {
    id: i64,
    usfm_code: String,
    name: String,
    testament: String,
    chapters: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct NoteItem {
    book_id: i64,
    book_name: String,
    chapter: i64,
    verse: i64,
    text: String,
    #[serde(default)]
    tint: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct PrayerItem {
    id: String,
    text: String,
    scripture_ref: Option<String>,
    answered: bool,
    created_at: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct HistoryEntry {
    book_id: i64,
    book_name: String,
    chapter: i64,
    verse: Option<i64>,
}

fn default_pin_folder() -> String {
    "General".to_string()
}

#[derive(Serialize, Deserialize, Clone)]
struct PinnedVerse {
    book_id: i64,
    book_name: String,
    chapter: i64,
    verse: i64,
    #[serde(default)]
    end_verse: Option<i64>,
    snippet: String,
    #[serde(default = "default_pin_folder")]
    folder: String,
}

fn default_font_style() -> String { "editorial".to_string() }
fn default_line_height() -> String { "balanced".to_string() }
fn default_color_code() -> bool { true }
fn default_scroll_style() -> String { "ribbon".to_string() }
fn default_scroll_density() -> String { "5".to_string() }
fn default_color_strands() -> bool { true }
fn default_wasd_step() -> i64 { 220 }
fn default_dict_slots() -> Vec<String> { vec!["WEBSTER".to_string(), "WORDSET".to_string(), "STRONGS".to_string()] }
fn default_dict_hotkey() -> String { "ctrl+d".to_string() }

#[derive(Serialize, Deserialize, Clone)]
struct UserPrefs {
    slots: Vec<String>,
    book_id: i64,
    chapter: i64,
    view_mode: String,
    #[serde(default = "default_scroll_style")]
    scroll_style: String,
    #[serde(default = "default_scroll_density")]
    scroll_density: String,
    #[serde(default)]
    ribbon_height: i64,
    theme: String,
    font_size: i64,
    #[serde(default = "default_font_style")]
    font_style: String,
    #[serde(default = "default_line_height")]
    line_height: String,
    clean_pilcrow: bool,
    #[serde(default = "default_color_code")]
    color_code: bool,
    active_plan: String,
    completed_days: HashMap<String, Vec<i64>>,
    #[serde(default)]
    pins: Vec<PinnedVerse>,
    #[serde(default)]
    slot_fonts: HashMap<String, String>,
    #[serde(default)]
    daily_dismissed_date: Option<String>,
    #[serde(default = "default_pin_folder")]
    last_pin_folder: String,
    #[serde(default)]
    history: Vec<HistoryEntry>,
    #[serde(default)]
    prayers: Vec<PrayerItem>,
    #[serde(default = "default_wasd_step")]
    wasd_step: i64,
    #[serde(default = "default_color_strands")]
    color_strands: bool,
    #[serde(default)]
    notes: Vec<NoteItem>,
    #[serde(default)]
    highlights: HashMap<String, String>,
    #[serde(default)]
    reading_days: Vec<String>,
    #[serde(default = "default_dict_slots")]
    dict_slots: Vec<String>,
    #[serde(default = "default_dict_hotkey")]
    dict_hotkey: String,
}

#[derive(Serialize)]
struct BootstrapData {
    translations: Vec<TranslationInfo>,
    dicts: Vec<DictInfo>,
    books: Vec<BookInfo>,
    prefs: UserPrefs,
    last_read_date: Option<String>,
}

#[derive(Serialize, Clone)]
struct VerseCell {
    text: String,
    formatted_text: String,
    heading: Option<String>,
    para_start: i64,
    poetry_level: i64,
}

#[derive(Serialize)]
struct AlignedVerseRow {
    verse: i64,
    cells: HashMap<String, VerseCell>,
}

#[derive(Serialize)]
struct DailyVersePayload {
    book_id: i64,
    book_name: String,
    chapter: i64,
    verse: i64,
    cells: HashMap<String, String>,
}

#[derive(Serialize)]
struct SearchHit {
    book_id: i64,
    book_name: String,
    chapter: i64,
    verse: i64,
    text: String,
}

#[derive(Serialize)]
struct ImportReport {
    code: String,
    name: String,
    books_count: i64,
    verses_count: i64,
    gen1_1: String,
    john3_16: String,
}

const DAILY_VERSES: &[(i64, i64, i64)] = &[
    (43, 3, 16), (19, 23, 1), (20, 3, 5), (23, 40, 31), (45, 8, 28),
    (50, 4, 13), (6, 1, 9), (19, 46, 1), (24, 29, 11), (40, 11, 28),
    (19, 119, 105), (45, 12, 2), (48, 5, 22), (58, 11, 1), (59, 1, 5),
    (19, 27, 1), (23, 41, 10), (40, 6, 33), (47, 5, 17), (49, 2, 8),
    (50, 4, 6), (55, 1, 7), (60, 5, 7), (19, 91, 1), (19, 121, 1),
    (20, 18, 10), (43, 14, 6), (43, 16, 33), (45, 5, 8), (62, 1, 9),
    (66, 21, 4),
];

fn mybible_to_canon(bn: i64) -> Option<i64> {
    match bn {
        10..=160 if bn % 10 == 0 => Some(bn / 10),
        190 => Some(17),
        220..=260 if bn % 10 == 0 => Some(18 + (bn - 220) / 10),
        290..=310 if bn % 10 == 0 => Some(23 + (bn - 290) / 10),
        330..=460 if bn % 10 == 0 => Some(26 + (bn - 330) / 10),
        470..=730 if bn % 10 == 0 => Some(40 + (bn - 470) / 10),
        _ => None,
    }
}

fn prepare_db_paths(data_dir: &Path, resource_dir: Option<&Path>) -> (PathBuf, PathBuf, PathBuf) {
    #[cfg(not(any(target_os = "android", target_os = "windows")))]
    {
        let mint_vault = PathBuf::from("/home/kaslorin/Desktop/Letah stuff/BIBLE/bible_vault.db");
        if mint_vault.exists() {
            let dir = mint_vault.parent().unwrap();
            return (mint_vault.clone(), dir.join("custom_vault.db"), dir.join("kairos_prefs.db"));
        }
    }

    let _ = std::fs::create_dir_all(data_dir);
    let custom_path = data_dir.join("custom_vault.db");
    let prefs_path = data_dir.join("kairos_prefs.db");

    #[cfg(not(target_os = "android"))]
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("bible_vault.db");
            if beside.exists() {
                return (beside, custom_path, prefs_path);
            }
        }
    }

    let unpacked = data_dir.join("bible_vault.db");
    if !unpacked.exists() {
        let mut _done = false;
        #[cfg(not(target_os = "android"))]
        if let Some(res_dir) = resource_dir {
            for gz in [res_dir.join("resources/bible_vault.db.gz"), res_dir.join("bible_vault.db.gz")] {
                if gz.exists() {
                    if let Ok(f) = std::fs::File::open(&gz) {
                        let mut dec = GzDecoder::new(f);
                        let tmp = data_dir.join("bible_vault.tmp");
                        if let Ok(mut out) = std::fs::File::create(&tmp) {
                            if io::copy(&mut dec, &mut out).is_ok() {
                                let _ = std::fs::rename(&tmp, &unpacked);
                                _done = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
        #[cfg(any(target_os = "android", target_os = "windows"))]
        if !_done {
            let mut dec = GzDecoder::new(&EMBEDDED_VAULT_GZ[..]);
            let tmp = data_dir.join("bible_vault.tmp");
            if let Ok(mut out) = std::fs::File::create(&tmp) {
                if io::copy(&mut dec, &mut out).is_ok() {
                    let _ = std::fs::rename(&tmp, &unpacked);
                }
            }
        }
    }
    (unpacked, custom_path, prefs_path)
}

#[tauri::command]
async fn ensure_ready(state: State<'_, AppState>) -> Result<bool, String> {
    {
        let g = state.vault.lock().map_err(|e| e.to_string())?;
        if g.is_some() {
            return Ok(true);
        }
    }
    let data_dir = state.data_dir.clone();
    let res_dir = state.resource_dir.clone();
    let (vault_p, custom_p, prefs_p) = tauri::async_runtime::spawn_blocking(move || {
        prepare_db_paths(&data_dir, res_dir.as_deref())
    })
    .await
    .map_err(|e| e.to_string())?;

    let v_conn = Connection::open_with_flags(&vault_p, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Vault open error: {e}"))?;
    let c_conn = Connection::open(&custom_p).map_err(|e| format!("Custom vault error: {e}"))?;
    c_conn
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS translations (id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT UNIQUE NOT NULL, name TEXT NOT NULL, source_format TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS verses (id INTEGER PRIMARY KEY AUTOINCREMENT, translation_id INTEGER NOT NULL, book_id INTEGER NOT NULL, chapter INTEGER NOT NULL, verse INTEGER NOT NULL, text TEXT NOT NULL, formatted_text TEXT NOT NULL, heading TEXT, para_start INTEGER NOT NULL DEFAULT 0, poetry_level INTEGER NOT NULL DEFAULT 0, UNIQUE(translation_id, book_id, chapter, verse));
             CREATE INDEX IF NOT EXISTS idx_custom_lookup ON verses(translation_id, book_id, chapter, verse);
             CREATE TABLE IF NOT EXISTS custom_dicts (id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT UNIQUE NOT NULL, name TEXT NOT NULL, lens TEXT NOT NULL DEFAULT 'Custom Dictionary');
             CREATE TABLE IF NOT EXISTS custom_dict_entries (dict_code TEXT NOT NULL, word TEXT NOT NULL, pos TEXT NOT NULL DEFAULT '', definition TEXT NOT NULL, synonyms TEXT NOT NULL DEFAULT '', examples TEXT NOT NULL DEFAULT '');
             CREATE INDEX IF NOT EXISTS idx_custom_dict_lookup ON custom_dict_entries(dict_code, word COLLATE NOCASE);",
        )
        .map_err(|e| e.to_string())?;

    let p_conn = Connection::open(&prefs_p).map_err(|e| format!("Prefs open error: {e}"))?;
    p_conn
        .execute_batch("CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, val TEXT NOT NULL);")
        .map_err(|e| e.to_string())?;

    *state.vault.lock().map_err(|e| e.to_string())? = Some(v_conn);
    let study_unpacked = state.data_dir.join("study_vault.db");
    let mut study_path = PathBuf::from("/home/kaslorin/Desktop/Letah stuff/BIBLE/study_vault.db");
    if !study_path.exists() {
        let needs_study_unpack = if !study_unpacked.exists() {
            true
        } else {
            Connection::open_with_flags(&study_unpacked, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .ok()
                .and_then(|c| c.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name='dicts'", [], |_| Ok(true)).ok())
                .is_none()
        };
        if needs_study_unpack {
            let mut sdone = false;
            #[cfg(not(target_os = "android"))]
            if let Some(res_dir) = state.resource_dir.as_deref() {
                for gz in [res_dir.join("resources/study_vault.db.gz"), res_dir.join("study_vault.db.gz")] {
                    if gz.exists() {
                        if let Ok(f) = std::fs::File::open(&gz) {
                            let mut dec = GzDecoder::new(f);
                            let tmp = state.data_dir.join("study_vault.tmp");
                            if let Ok(mut out) = std::fs::File::create(&tmp) {
                                if io::copy(&mut dec, &mut out).is_ok() {
                                    let _ = std::fs::rename(&tmp, &study_unpacked);
                                    sdone = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            #[cfg(any(target_os = "android", target_os = "windows"))]
            if !sdone {
                let mut dec = GzDecoder::new(&EMBEDDED_STUDY_GZ[..]);
                let tmp = state.data_dir.join("study_vault.tmp");
                if let Ok(mut out) = std::fs::File::create(&tmp) {
                    if io::copy(&mut dec, &mut out).is_ok() {
                        let _ = std::fs::rename(&tmp, &study_unpacked);
                    }
                }
            }
        }
        study_path = study_unpacked;
    }
    if study_path.exists() {
        if let Ok(sc) = Connection::open_with_flags(&study_path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
            *state.study.lock().map_err(|e| e.to_string())? = Some(sc);
        }
    }
    *state.custom.lock().map_err(|e| e.to_string())? = Some(c_conn);
    *state.prefs.lock().map_err(|e| e.to_string())? = Some(p_conn);
    Ok(true)
}

fn default_prefs(available: &[TranslationInfo]) -> UserPrefs {
    let preferred = ["BSB", "NKJV", "NIV84"];
    let mut slots: Vec<String> = preferred
        .iter()
        .filter(|c| available.iter().any(|t| t.code == **c))
        .map(|c| c.to_string())
        .collect();
    for t in available {
        if slots.len() >= 3 { break; }
        if !slots.contains(&t.code) { slots.push(t.code.clone()); }
    }
    UserPrefs {
        slots, book_id: 43, chapter: 3, view_mode: "cols".to_string(),
        scroll_style: default_scroll_style(), theme: "wood".to_string(),
        scroll_density: default_scroll_density(),
        ribbon_height: 0,
        font_size: 18, font_style: default_font_style(), line_height: default_line_height(),
        clean_pilcrow: true, color_code: default_color_code(),
        active_plan: "gospels_psalms".to_string(), notes: vec![], highlights: HashMap::new(), reading_days: vec![], color_strands: true, completed_days: HashMap::new(),
        pins: vec![], slot_fonts: HashMap::new(), daily_dismissed_date: None,
        last_pin_folder: default_pin_folder(), history: vec![], prayers: vec![], wasd_step: default_wasd_step(),
        dict_slots: default_dict_slots(), dict_hotkey: default_dict_hotkey(),
    }
}

#[tauri::command]
fn get_bootstrap(state: State<AppState>) -> Result<BootstrapData, String> {
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let p_guard = state.prefs.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;
    let prefs_conn = p_guard.as_ref().ok_or("Prefs not initialized")?;

    let mut translations = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for conn in [vault, custom] {
        let mut st = conn.prepare("SELECT code, name FROM translations ORDER BY id").map_err(|e| e.to_string())?;
        let items = st.query_map([], |r| Ok(TranslationInfo { code: r.get(0)?, name: r.get(1)? })).map_err(|e| e.to_string())?;
        for it in items {
            let ti = it.map_err(|e| e.to_string())?;
            if seen.insert(ti.code.clone()) { translations.push(ti); }
        }
    }

    let mut b_stmt = vault
        .prepare("SELECT b.id, b.usfm_code, b.name, b.testament, COALESCE(MAX(v.chapter), 1) FROM books b LEFT JOIN verses v ON v.book_id = b.id GROUP BY b.id ORDER BY b.id")
        .map_err(|e| e.to_string())?;
    let mut dicts = Vec::new();
    let mut d_seen = std::collections::HashSet::new();
    if let Ok(s_guard) = state.study.lock() {
        if let Some(study) = s_guard.as_ref() {
            if let Ok(mut st) = study.prepare("SELECT code, name, lens FROM dicts ORDER BY sort_order") {
                if let Ok(rows) = st.query_map([], |r| Ok(DictInfo { code: r.get(0)?, name: r.get(1)?, lens: r.get(2)?, is_custom: false })) {
                    for it in rows.flatten() {
                        if d_seen.insert(it.code.clone()) { dicts.push(it); }
                    }
                }
            }
        }
    }
    if dicts.is_empty() {
        dicts.push(DictInfo { code: "STRONGS".into(), name: "Strong's Lexicon".into(), lens: "Greek & Hebrew Roots".into(), is_custom: false });
    }
    if let Ok(mut st) = custom.prepare("SELECT code, name, lens FROM custom_dicts ORDER BY id") {
        if let Ok(rows) = st.query_map([], |r| Ok(DictInfo { code: r.get(0)?, name: r.get(1)?, lens: r.get(2)?, is_custom: true })) {
            for it in rows.flatten() {
                if d_seen.insert(it.code.clone()) { dicts.push(it); }
            }
        }
    }

    let books: Vec<BookInfo> = b_stmt
        .query_map([], |r| Ok(BookInfo { id: r.get(0)?, usfm_code: r.get(1)?, name: r.get(2)?, testament: r.get(3)?, chapters: r.get(4)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let saved: Option<String> = prefs_conn.query_row("SELECT val FROM kv WHERE k = 'prefs'", [], |r| r.get(0)).ok();
    let prefs = saved.and_then(|s| serde_json::from_str::<UserPrefs>(&s).ok()).unwrap_or_else(|| default_prefs(&translations));
    let last_read_date: Option<String> = prefs_conn.query_row("SELECT val FROM kv WHERE k = 'last_read_date'", [], |r| r.get(0)).ok();

    Ok(BootstrapData { translations, dicts, books, prefs, last_read_date })
}

#[tauri::command]
fn get_verse_count(state: State<AppState>, book_id: i64, chapter: i64) -> Result<i64, String> {
    let g = state.vault.lock().map_err(|e| e.to_string())?;
    let vault = g.as_ref().ok_or("Vault not initialized")?;
    vault.query_row("SELECT COALESCE(MAX(verse), 1) FROM verses WHERE book_id = ?1 AND chapter = ?2", (book_id, chapter), |r| r.get(0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_chapter(state: State<AppState>, book_id: i64, chapter: i64, translations: Vec<String>) -> Result<Vec<AlignedVerseRow>, String> {
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;
    let mut rows_map: BTreeMap<i64, HashMap<String, VerseCell>> = BTreeMap::new();

    let sql = "SELECT v.verse, v.text, v.formatted_text, v.heading, v.para_start, v.poetry_level FROM verses v JOIN translations t ON t.id = v.translation_id WHERE v.book_id = ?1 AND v.chapter = ?2 AND t.code = ?3 ORDER BY v.verse ASC";
    for code in translations {
        let mut found_any = false;
        for conn in [vault, custom] {
            if found_any { break; }
            let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
            let mut iter = stmt.query_map((book_id, chapter, &code), |r| {
                Ok((r.get::<_, i64>(0)?, VerseCell { text: r.get(1)?, formatted_text: r.get(2)?, heading: r.get(3)?, para_start: r.get(4)?, poetry_level: r.get(5)? }))
            }).map_err(|e| e.to_string())?;
            while let Some(item) = iter.next() {
                found_any = true;
                let (v_num, cell) = item.map_err(|e| e.to_string())?;
                rows_map.entry(v_num).or_default().insert(code.clone(), cell);
            }
        }
    }
    Ok(rows_map.into_iter().map(|(verse, cells)| AlignedVerseRow { verse, cells }).collect())
}

#[tauri::command]
fn get_daily_verse(state: State<AppState>, day_index: i64, translations: Vec<String>) -> Result<DailyVersePayload, String> {
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;
    let idx = (day_index.abs() as usize) % DAILY_VERSES.len();
    let (book_id, chapter, verse) = DAILY_VERSES[idx];

    let book_name: String = vault.query_row("SELECT name FROM books WHERE id = ?1", (book_id,), |r| r.get(0)).map_err(|e| e.to_string())?;
    let mut cells = HashMap::new();
    let sql = "SELECT v.text FROM verses v JOIN translations t ON t.id = v.translation_id WHERE v.book_id = ?1 AND v.chapter = ?2 AND v.verse = ?3 AND t.code = ?4";
    for code in translations {
        for conn in [vault, custom] {
            if let Ok(txt) = conn.query_row(sql, (book_id, chapter, verse, &code), |r| r.get::<_, String>(0)) {
                cells.insert(code.clone(), txt);
                break;
            }
        }
    }
    Ok(DailyVersePayload { book_id, book_name, chapter, verse, cells })
}

#[tauri::command]
fn mark_read_today(state: State<AppState>, date_str: String) -> Result<(), String> {
    let g = state.prefs.lock().map_err(|e| e.to_string())?;
    let prefs_conn = g.as_ref().ok_or("Prefs not initialized")?;
    prefs_conn.execute("INSERT INTO kv (k, val) VALUES ('last_read_date', ?1) ON CONFLICT(k) DO UPDATE SET val = excluded.val", (&date_str,))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn build_concept_groups(q: &str) -> Vec<(String, Vec<String>)> {
    const STOP: &[&str] = &[
        "i", "me", "my", "we", "our", "you", "your", "ye", "thee", "thou", "thy",
        "he", "she", "it", "they", "them", "a", "an", "the", "and", "or", "but",
        "in", "on", "at", "to", "for", "of", "with", "by", "from", "about", "what",
        "when", "where", "how", "who", "why", "is", "are", "was", "were", "be",
        "been", "being", "am", "do", "does", "did", "have", "has", "had", "will",
        "would", "can", "could", "should", "shall", "if", "so", "that", "this",
        "also", "verse", "verses", "bible", "says", "say", "getting", "someone", "not", "near",
    ];
    const CLUSTERS: &[(&[&str], &[&str])] = &[
        (&["7", "77", "seven", "seventy", "seventyseven"], &["seven", "seventy", "sevenfold"]),
        (&["1", "one", "first"], &["one", "first"]),
        (&["3", "three", "third"], &["three", "third"]),
        (&["12", "twelve"], &["twelve"]),
        (&["40", "forty"], &["forty"]),
        (&["deny", "denies", "denied", "disown", "disowns", "reject"], &["deny", "denies", "denied", "disown", "disowns", "confess", "acknowledge"]),
        (&["judgement", "judgment", "judge", "judged"], &["judgment", "judgement", "judge", "father", "heaven", "throne"]),
        (&["fall", "falls", "falleth", "fallen", "stumble", "slip"], &["fall", "falls", "falleth", "fallen", "stumble", "rise", "riseth"]),
        (&["righteous", "just", "godly", "upright", "blameless"], &["righteous", "righteousness", "just", "upright"]),
        (&["money", "cash", "pay", "debt", "poor", "wealth", "rich", "riches", "greed", "tithe", "generous"], &["money", "wealth", "riches", "treasure", "poor", "needy", "greed", "covet", "mammon", "generous", "silver", "gold"]),
        (&["afraid", "fear", "scared", "anxious", "anxiety", "worry", "worried", "night", "dark", "terror", "protect", "safe"], &["fear", "afraid", "terror", "anxious", "worry", "trouble", "refuge", "fortress", "shelter", "shield", "peace", "trust", "shadow", "night"]),
        (&["forgive", "forgiving", "forgiveness", "hurt", "betray", "enemy", "enemies", "anger", "angry", "bitter", "mercy"], &["forgive", "forgiven", "mercy", "compassion", "pardon", "grace", "enemy", "anger", "reconcile", "love"]),
        (&["tired", "weary", "weak", "heavy", "burden", "sad", "depressed", "lonely", "grief", "cry", "pain", "sick", "heal"], &["weary", "heavy", "burden", "rest", "weak", "strength", "renew", "heal", "comfort", "brokenhearted", "sorrow", "tears", "hope"]),
        (&["lost", "confused", "direction", "purpose", "path", "future", "guide", "wisdom", "wise", "plan", "plans"], &["path", "way", "light", "lamp", "guide", "wisdom", "understanding", "counsel", "trust", "plans", "steps"]),
        (&["tempt", "tempted", "temptation", "sin", "sins", "lust", "clean", "pure", "guilt", "shame", "repent"], &["temptation", "tempted", "sin", "iniquity", "clean", "pure", "cleanse", "wash", "repent", "confess", "holy", "spirit", "overcome"]),
        (&["pray", "prayer", "praying", "fast", "ask", "faith", "believe", "doubt", "wait"], &["pray", "prayer", "supplication", "ask", "seek", "knock", "faith", "believe", "trust", "wait", "fervent"]),
        (&["saviour", "savior"], &["savior", "saviour"]),
        (&["honour", "honor"], &["honor", "honour"]),
        (&["favour", "favor"], &["favor", "favour"]),
    ];

    let mut groups = Vec::new();
    let mut seen_base = std::collections::HashSet::new();
    for raw_w in q.split(|c: char| !c.is_alphanumeric()) {
        let w = raw_w.to_lowercase();
        if w.is_empty() || (w.len() < 2 && !w.chars().all(|c| c.is_ascii_digit())) || STOP.contains(&w.as_str()) {
            continue;
        }
        if !seen_base.insert(w.clone()) { continue; }
        let mut terms = vec![w.clone()];
        for suf in ["ing", "eth", "ed", "es", "s", "ness", "ly", "ful"] {
            if w.len() > suf.len() + 3 && w.ends_with(suf) {
                terms.push(w[..w.len() - suf.len()].to_string());
            }
        }
        for (triggers, syns) in CLUSTERS {
            if triggers.contains(&w.as_str()) {
                for &s in *syns {
                    if !terms.contains(&s.to_string()) { terms.push(s.to_string()); }
                }
            }
        }
        groups.push((w, terms));
    }
    groups
}

#[tauri::command]
async fn search_verses(state: State<'_, AppState>, query: String, translation_code: String, limit: Option<i64>) -> Result<Vec<SearchHit>, String> {
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;
    let q = query.trim();
    if q.is_empty() { return Ok(vec![]); }
    let lim = limit.unwrap_or(50).min(120);

    let exact_mode = q.starts_with('"') && q.ends_with('"') && q.len() > 2;
    let groups = build_concept_groups(q);

    let in_vault = translation_code == "ALL" || vault.query_row("SELECT EXISTS(SELECT 1 FROM translations WHERE code = ?1)", (&translation_code,), |r| r.get::<_, bool>(0)).unwrap_or(false);
    if in_vault {
        if exact_mode || groups.is_empty() {
            let fts = q.split_whitespace().filter_map(|w| { let c = w.replace('"', ""); if c.is_empty() { None } else { Some(format!(r#""{}""#, c)) } }).collect::<Vec<_>>().join(" ");
            if fts.is_empty() { return Ok(vec![]); }
            let sql = if translation_code == "ALL" {
                "SELECT v.book_id, b.name, v.chapter, v.verse, '[' || t.code || '] ' || v.text FROM verses_fts JOIN verses v ON v.id = verses_fts.rowid JOIN translations t ON t.id = v.translation_id JOIN books b ON b.id = v.book_id WHERE verses_fts.text MATCH ?1 ORDER BY bm25(verses_fts) LIMIT ?2"
            } else {
                "SELECT v.book_id, b.name, v.chapter, v.verse, v.text FROM verses_fts JOIN verses v ON v.id = verses_fts.rowid JOIN translations t ON t.id = v.translation_id JOIN books b ON b.id = v.book_id WHERE verses_fts.text MATCH ?1 AND t.code = ?3 ORDER BY bm25(verses_fts) LIMIT ?2"
            };
            let mut st = vault.prepare_cached(sql).map_err(|e| e.to_string())?;
            let hits = if translation_code == "ALL" {
                st.query_map((&fts, lim), |r| Ok(SearchHit { book_id: r.get(0)?, book_name: r.get(1)?, chapter: r.get(2)?, verse: r.get(3)?, text: r.get(4)? }))
                    .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
            } else {
                st.query_map((&fts, lim, &translation_code), |r| Ok(SearchHit { book_id: r.get(0)?, book_name: r.get(1)?, chapter: r.get(2)?, verse: r.get(3)?, text: r.get(4)? }))
                    .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
            };
            return Ok(hits);
        }

        // Query each concept group independently so common words never drown rare words
        let sql = if translation_code == "ALL" {
            "SELECT v.id, v.book_id, b.name, v.chapter, v.verse, '[' || t.code || '] ' || v.text, bm25(verses_fts)
             FROM verses_fts JOIN verses v ON v.id = verses_fts.rowid JOIN translations t ON t.id = v.translation_id JOIN books b ON b.id = v.book_id
             WHERE verses_fts.text MATCH ?1 ORDER BY bm25(verses_fts) LIMIT 65"
        } else {
            "SELECT v.id, v.book_id, b.name, v.chapter, v.verse, v.text, bm25(verses_fts)
             FROM verses_fts JOIN verses v ON v.id = verses_fts.rowid JOIN translations t ON t.id = v.translation_id JOIN books b ON b.id = v.book_id
             WHERE verses_fts.text MATCH ?1 AND t.code = ?2 ORDER BY bm25(verses_fts) LIMIT 65"
        };
        let mut st = vault.prepare_cached(sql).map_err(|e| e.to_string())?;
        let mut acc: HashMap<i64, (f64, usize, SearchHit)> = HashMap::new();

        for (base_w, terms) in groups.iter().take(7) {
            let fts = terms.iter().take(12).map(|w| if w.len() >= 4 { format!("{}*", w) } else { format!(r#""{}""#, w) }).collect::<Vec<_>>().join(" OR ");
            let rows: Vec<(i64, SearchHit, f64)> = if translation_code == "ALL" {
                st.query_map((&fts,), |r| Ok((r.get(0)?, SearchHit { book_id: r.get(1)?, book_name: r.get(2)?, chapter: r.get(3)?, verse: r.get(4)?, text: r.get(5)? }, r.get::<_, f64>(6)?)))
                    .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
            } else {
                st.query_map((&fts, &translation_code), |r| Ok((r.get(0)?, SearchHit { book_id: r.get(1)?, book_name: r.get(2)?, chapter: r.get(3)?, verse: r.get(4)?, text: r.get(5)? }, r.get::<_, f64>(6)?)))
                    .map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
            };
            let common_bonus = if matches!(base_w.as_str(), "man" | "men" | "god" | "lord" | "before" | "after" | "day" | "people") { 4.0 } else { 14.0 };
            for (vid, hit, bm) in rows {
                let exact_bonus = if hit.text.to_lowercase().contains(base_w.as_str()) { 6.0 } else { 0.0 };
                let score = (-bm).min(15.0) + common_bonus + exact_bonus;
                acc.entry(vid).and_modify(|e| { e.0 += score; e.1 += 1; }).or_insert((score, 1, hit));
            }
        }

        let mut ranked: Vec<(f64, SearchHit)> = acc.into_values().map(|(sc, gcnt, h)| (sc + (gcnt as f64) * 24.0, h)).collect();
        ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        ranked.truncate(lim as usize);
        return Ok(ranked.into_iter().map(|(_, h)| h).collect());
    }

    let books_map: HashMap<i64, String> = vault.prepare_cached("SELECT id, name FROM books").map_err(|e| e.to_string())?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<HashMap<_, _>, _>>().map_err(|e| e.to_string())?;
    let pattern = format!("%{}%", q);
    let mut stmt = custom.prepare_cached("SELECT v.book_id, v.chapter, v.verse, v.text FROM verses v JOIN translations t ON t.id = v.translation_id WHERE t.code = ?1 AND v.text LIKE ?2 ORDER BY v.book_id, v.chapter, v.verse LIMIT ?3").map_err(|e| e.to_string())?;
    let res = stmt.query_map((&translation_code, &pattern, lim), |r| {
        let bid: i64 = r.get(0)?;
        Ok(SearchHit { book_id: bid, book_name: books_map.get(&bid).cloned().unwrap_or_default(), chapter: r.get(1)?, verse: r.get(2)?, text: r.get(3)? })
    }).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string());
    res
}

#[tauri::command]
fn save_prefs(state: State<AppState>, prefs: UserPrefs) -> Result<(), String> {
    let g = state.prefs.lock().map_err(|e| e.to_string())?;
    let prefs_conn = g.as_ref().ok_or("Prefs not initialized")?;
    let json = serde_json::to_string(&prefs).map_err(|e| e.to_string())?;
    prefs_conn.execute("INSERT INTO kv (k, val) VALUES ('prefs', ?1) ON CONFLICT(k) DO UPDATE SET val = excluded.val", (&json,))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn strip_tags_simple(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    let mut skip_buf = String::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' {
            in_tag = true;
            skip_buf.clear();
            i += 1;
            continue;
        }
        if in_tag {
            if c == '>' {
                in_tag = false;
                let low = skip_buf.to_lowercase();
                if low.starts_with("s") && !low.starts_with("/s") && !low.starts_with("span") {
                    // skip <S>1234</S> Strong's tag content until </S>
                    if let Some(end_rel) = raw[chars[..=i].iter().map(|ch| ch.len_utf8()).sum::<usize>()..].to_lowercase().find("</s") {
                        let skip_bytes = end_rel;
                        let mut skipped = 0;
                        while i + 1 < chars.len() && skipped < skip_bytes {
                            i += 1;
                            skipped += chars[i].len_utf8();
                        }
                    }
                }
                out.push(' ');
            } else {
                skip_buf.push(c);
            }
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn derive_code(filename: &str) -> String {
    let stem = filename.split('.').next().unwrap_or("CUSTOM");
    let cleaned: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let up = cleaned.to_uppercase();
    if up.is_empty() { "CUSTOM".to_string() } else { up.chars().take(10).collect() }
}

fn import_sqlite_file(custom: &mut Connection, path: &Path, filename: &str) -> Result<ImportReport, String> {
    let src = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
    let mut tables = Vec::new();
    {
        let mut st = src.prepare("SELECT LOWER(name) FROM sqlite_master WHERE type='table'").map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())? {
            tables.push(r.map_err(|e| e.to_string())?);
        }
    }

    let mut code = derive_code(filename);
    let mut full_name = code.clone();
    let mut rows: Vec<(i64, i64, i64, String)> = Vec::new();

    if tables.contains(&"verses".to_string()) && tables.contains(&"translations".to_string()) {
        if let Ok((c, n)) = src.query_row("SELECT code, name FROM translations LIMIT 1", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            code = c; full_name = n;
        }
        let mut st = src.prepare("SELECT book_id, chapter, verse, text FROM verses").map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?))).map_err(|e| e.to_string())? {
            let (b, c, v, t) = r.map_err(|e| e.to_string())?;
            if (1..=66).contains(&b) && !t.is_empty() { rows.push((b, c, v, t)); }
        }
    } else if tables.contains(&"verses".to_string()) {
        if tables.contains(&"info".to_string()) {
            if let Ok(desc) = src.query_row("SELECT value FROM info WHERE name='description'", [], |r| r.get::<_, String>(0)) {
                full_name = desc.trim().to_string();
            }
        }
        let mut st = src.prepare("SELECT book_number, chapter, verse, text FROM verses").map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?))).map_err(|e| e.to_string())? {
            let (bn, c, v, raw) = r.map_err(|e| e.to_string())?;
            if let Some(b) = mybible_to_canon(bn) {
                let clean = strip_tags_simple(&raw);
                if !clean.is_empty() { rows.push((b, c, v, clean)); }
            }
        }
    } else if tables.contains(&"bible".to_string()) {
        if tables.contains(&"details".to_string()) {
            if let Ok(abbr) = src.query_row("SELECT Abbreviation FROM Details LIMIT 1", [], |r| r.get::<_, String>(0)) {
                let c = derive_code(&abbr);
                if !c.is_empty() { code = c; }
            }
            if let Ok(desc) = src.query_row("SELECT Description FROM Details LIMIT 1", [], |r| r.get::<_, String>(0)) {
                full_name = desc.trim().to_string();
            }
        }
        let mut st = src.prepare("SELECT Book, Chapter, Verse, Scripture FROM Bible").map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?))).map_err(|e| e.to_string())? {
            let (b, c, v, raw) = r.map_err(|e| e.to_string())?;
            if (1..=66).contains(&b) {
                let clean = strip_tags_simple(&raw);
                if !clean.is_empty() { rows.push((b, c, v, clean)); }
            }
        }
    } else {
        return Err("Unrecognized SQLite Bible schema (expected MyBible or e-Sword)".to_string());
    }

    if rows.is_empty() { return Err("No canonical verses found in file".to_string()); }

    let tx = custom.transaction().map_err(|e| e.to_string())?;
    let existing: Option<i64> = tx.query_row("SELECT id FROM translations WHERE code = ?1", (&code,), |r| r.get(0)).ok();
    let t_id = if let Some(id) = existing {
        tx.execute("DELETE FROM verses WHERE translation_id = ?1", (id,)).map_err(|e| e.to_string())?;
        tx.execute("UPDATE translations SET name = ?1, source_format = 'DropIn' WHERE id = ?2", (&full_name, id)).map_err(|e| e.to_string())?;
        id
    } else {
        tx.execute("INSERT INTO translations (code, name, source_format) VALUES (?1, ?2, 'DropIn')", (&code, &full_name)).map_err(|e| e.to_string())?;
        tx.last_insert_rowid()
    };

    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO verses (translation_id, book_id, chapter, verse, text, formatted_text, heading, para_start, poetry_level) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 0, 0)").map_err(|e| e.to_string())?;
        for (b, c, v, t) in &rows {
            ins.execute((t_id, b, c, v, t, t)).map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;

    let books_count: i64 = custom.query_row("SELECT COUNT(DISTINCT book_id) FROM verses WHERE translation_id = ?1", (t_id,), |r| r.get(0)).unwrap_or(0);
    let verses_count: i64 = custom.query_row("SELECT COUNT(*) FROM verses WHERE translation_id = ?1", (t_id,), |r| r.get(0)).unwrap_or(0);
    let gen1_1: String = custom.query_row("SELECT text FROM verses WHERE translation_id = ?1 AND book_id = 1 AND chapter = 1 AND verse = 1", (t_id,), |r| r.get(0)).unwrap_or_else(|_| "Not found".into());
    let john3_16: String = custom.query_row("SELECT text FROM verses WHERE translation_id = ?1 AND book_id = 43 AND chapter = 3 AND verse = 16", (t_id,), |r| r.get(0)).unwrap_or_else(|_| "Not found".into());

    Ok(ImportReport { code, name: full_name, books_count, verses_count, gen1_1, john3_16 })
}

#[tauri::command]
fn import_bible_bytes(state: State<AppState>, filename: String, bytes: Vec<u8>) -> Result<ImportReport, String> {
    let tmp = state.data_dir.join("import_upload.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    let mut c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let custom = c_guard.as_mut().ok_or("Custom vault not initialized")?;
    let res = import_sqlite_file(custom, &tmp, &filename);
    let _ = std::fs::remove_file(&tmp);
    res
}

#[tauri::command]
fn scan_drop_in(state: State<AppState>) -> Result<(String, Vec<ImportReport>), String> {
    let drop_dir = {
        let mint_drop = PathBuf::from("/home/kaslorin/Desktop/Letah stuff/BIBLE/drop_in");
        if mint_drop.exists() { mint_drop } else { state.data_dir.join("drop_in") }
    };
    let _ = std::fs::create_dir_all(&drop_dir);
    let mut c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let custom = c_guard.as_mut().ok_or("Custom vault not initialized")?;
    let mut reports = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&drop_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() { continue; }
            let low = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if low.ends_with(".sqlite3") || low.ends_with(".sqlite") || low.ends_with(".bblx") || low.ends_with(".bbli") || low.ends_with(".mybible") || low.ends_with(".db") {
                if let Ok(rep) = import_sqlite_file(custom, &p, p.file_name().unwrap().to_str().unwrap()) {
                    reports.push(rep);
                }
            }
        }
    }
    Ok((drop_dir.display().to_string(), reports))
}




#[derive(Serialize)]
struct XrefHit { to_b: i64, to_c: i64, to_vs: i64, to_ve: i64, to_book_name: String, votes: i64, previews: HashMap<String, String> }

#[derive(Serialize)]
struct VerseWordItem { pos: i64, word_orig: String, translit: String, gloss: String, strong_id: String, meaning: String }

#[derive(Serialize)]
struct StudyPayload { available: bool, xrefs: Vec<XrefHit>, words: Vec<VerseWordItem> }


#[derive(Serialize)]
struct DictEntryItem {
    word: String,
    pos: String,
    definition: String,
    synonyms: String,
    examples: String,
    strong_id: String,
    orig_word: String,
    translit: String,
    matched_in_verse: bool,
}

#[derive(Serialize)]
struct DictSlotResult {
    code: String,
    name: String,
    lens: String,
    matched_word: String,
    entries: Vec<DictEntryItem>,
    suggestions: Vec<String>,
}

#[derive(Serialize)]
struct DictLookupPayload {
    query: String,
    clean_word: String,
    slots: Vec<DictSlotResult>,
}

#[derive(Serialize)]
struct DictImportReport {
    code: String,
    name: String,
    lens: String,
    entries_count: i64,
    sample_word: String,
}

fn clean_dict_word(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-');
    let no_poss = trimmed.strip_suffix("'s").or_else(|| trimmed.strip_suffix("’s")).unwrap_or(trimmed);
    no_poss.trim_matches(|c: char| !c.is_alphanumeric() && c != '-').to_string()
}

fn dict_stem_candidates(word: &str) -> Vec<String> {
    let low = word.to_lowercase();
    let mut out = Vec::new();
    let mut push_u = |s: String| {
        if s.len() >= 2 && !out.contains(&s) { out.push(s); }
    };
    push_u(low.clone());
    if let Some(stem) = low.strip_suffix("ies") { push_u(format!("{stem}y")); }
    if let Some(stem) = low.strip_suffix("ied") { push_u(format!("{stem}y")); }
    if let Some(stem) = low.strip_suffix("es") { push_u(stem.to_string()); }
    if let Some(stem) = low.strip_suffix('s') { push_u(stem.to_string()); }
    if let Some(stem) = low.strip_suffix("ed") {
        push_u(stem.to_string());
        push_u(format!("{stem}e"));
    }
    if let Some(stem) = low.strip_suffix("ing") {
        push_u(stem.to_string());
        push_u(format!("{stem}e"));
    }
    if let Some(stem) = low.strip_suffix("ly") { push_u(stem.to_string()); }
    if let Some(stem) = low.strip_suffix("ers") { push_u(stem.to_string()); }
    if let Some(stem) = low.strip_suffix("er") {
        push_u(stem.to_string());
        push_u(format!("{stem}e"));
    }
    if let Some(stem) = low.strip_suffix("eth") { push_u(stem.to_string()); }
    if let Some(stem) = low.strip_suffix("est") { push_u(stem.to_string()); }
    out
}

#[tauri::command]
async fn lookup_dictionary(
    state: State<'_, AppState>,
    word: String,
    dict_slots: Vec<String>,
    book_id: Option<i64>,
    chapter: Option<i64>,
    verse: Option<i64>,
) -> Result<DictLookupPayload, String> {
    let clean = clean_dict_word(&word);
    let cands = dict_stem_candidates(&clean);

    let s_guard = state.study.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let study_opt = s_guard.as_ref();
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;

    let mut meta: HashMap<String, (String, String, bool)> = HashMap::new();
    if let Some(study) = study_opt {
        if let Ok(mut st) = study.prepare("SELECT code, name, lens FROM dicts") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
                for (c, n, l) in rows.flatten() { meta.insert(c, (n, l, false)); }
            }
        }
    }
    if let Ok(mut st) = custom.prepare("SELECT code, name, lens FROM custom_dicts") {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))) {
            for (c, n, l) in rows.flatten() { meta.insert(c, (n, l, true)); }
        }
    }

    let mut out_slots = Vec::with_capacity(dict_slots.len());
    for code in dict_slots {
        let (d_name, d_lens, is_custom) = meta
            .get(&code)
            .cloned()
            .unwrap_or_else(|| (code.clone(), "Dictionary".to_string(), false));

        if code == "STRONGS" {
            let mut entries = Vec::new();
            let mut matched_word = clean.clone();
            if let Some(study) = study_opt {
                if let (Some(b), Some(c), Some(v)) = (book_id, chapter, verse) {
                    if let Ok(mut st) = study.prepare_cached(
                        "SELECT w.pos, w.word_orig, w.translit, w.gloss, w.strong_id, COALESCE(l.meaning, w.gloss)
                         FROM verse_words w LEFT JOIN lexicon l ON l.strong_id = w.strong_id
                         WHERE w.book_id = ?1 AND w.chapter = ?2 AND w.verse = ?3 ORDER BY w.pos ASC",
                    ) {
                        if let Ok(rows) = st.query_map((b, c, v), |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, String>(5)?,
                            ))
                        }) {
                            let mut scored: Vec<(i32, i64, DictEntryItem)> = Vec::new();
                            for (pos_i, orig, tr, gloss, sid, mean) in rows.flatten() {
                                let gl_low = gloss.to_lowercase();
                                let mn_low = mean.to_lowercase();
                                let mut score = 0;
                                for cand in &cands {
                                    if gl_low.split(|ch: char| !ch.is_alphanumeric()).any(|t| t == cand) { score += 100; break; }
                                    if gl_low.contains(cand) { score += 60; break; }
                                }
                                if score == 0 {
                                    for cand in &cands {
                                        if mn_low.split(|ch: char| !ch.is_alphanumeric()).any(|t| t == cand) { score += 35; break; }
                                    }
                                }
                                scored.push((score, pos_i, DictEntryItem {
                                    word: gloss,
                                    pos: sid.clone(),
                                    definition: mean,
                                    synonyms: String::new(),
                                    examples: String::new(),
                                    strong_id: sid,
                                    orig_word: orig,
                                    translit: tr,
                                    matched_in_verse: score > 0,
                                }));
                            }
                            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                            entries = scored.into_iter().map(|x| x.2).collect();
                        }
                    }
                }
                if entries.is_empty() && !clean.is_empty() {
                    let pat = format!("%{}%", clean.to_lowercase());
                    if let Ok(mut st) = study.prepare_cached(
                        "SELECT strong_id, orig_word, translit, gloss, meaning FROM lexicon
                         WHERE lower(strong_id) = ?1 OR lower(gloss) LIKE ?2 OR lower(meaning) LIKE ?2 LIMIT 10",
                    ) {
                        if let Ok(rows) = st.query_map((&clean.to_lowercase(), &pat), |r| {
                            Ok(DictEntryItem {
                                word: r.get(3)?,
                                pos: r.get(0)?,
                                definition: r.get(4)?,
                                synonyms: String::new(),
                                examples: String::new(),
                                strong_id: r.get(0)?,
                                orig_word: r.get(1)?,
                                translit: r.get(2)?,
                                matched_in_verse: true,
                            })
                        }) {
                            entries = rows.flatten().collect();
                        }
                    }
                } else if let Some(first) = entries.iter().find(|e| e.matched_in_verse) {
                    matched_word = format!("{} ({})", first.translit, first.strong_id);
                }
            }
            out_slots.push(DictSlotResult {
                code,
                name: d_name,
                lens: d_lens,
                matched_word,
                entries,
                suggestions: vec![],
            });
            continue;
        }

        let mut entries = Vec::new();
        let mut matched_word = clean.clone();
        let mut suggestions = Vec::new();

        let (conn_opt, tbl) = if is_custom {
            (Some(custom), "custom_dict_entries")
        } else {
            (study_opt, "dict_entries")
        };

        if let Some(conn) = conn_opt {
            let sql = format!("SELECT word, pos, definition, synonyms, examples FROM {tbl} WHERE dict_code = ?1 AND word = ?2 COLLATE NOCASE LIMIT 16");
            if let Ok(mut st) = conn.prepare(&sql) {
                for cand in &cands {
                    if let Ok(rows) = st.query_map((&code, cand), |r| {
                        Ok(DictEntryItem {
                            word: r.get(0)?,
                            pos: r.get(1)?,
                            definition: r.get(2)?,
                            synonyms: r.get(3)?,
                            examples: r.get(4)?,
                            strong_id: String::new(),
                            orig_word: String::new(),
                            translit: String::new(),
                            matched_in_verse: false,
                        })
                    }) {
                        let got: Vec<DictEntryItem> = rows.flatten().collect();
                        if !got.is_empty() {
                            matched_word = got[0].word.clone();
                            entries = got;
                            break;
                        }
                    }
                }
            }
            if entries.is_empty() && clean.len() >= 2 {
                let prefix = format!("{}%", &clean.chars().take(4).collect::<String>());
                let sug_sql = format!("SELECT DISTINCT word FROM {tbl} WHERE dict_code = ?1 AND word LIKE ?2 COLLATE NOCASE ORDER BY length(word), word LIMIT 8");
                if let Ok(mut st) = conn.prepare(&sug_sql) {
                    if let Ok(rows) = st.query_map((&code, &prefix), |r| r.get::<_, String>(0)) {
                        suggestions = rows.flatten().collect();
                    }
                }
            }
        }

        out_slots.push(DictSlotResult {
            code,
            name: d_name,
            lens: d_lens,
            matched_word,
            entries,
            suggestions,
        });
    }

    Ok(DictLookupPayload { query: word, clean_word: clean, slots: out_slots })
}

fn parse_csv_pair(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with("//") { return None; }
    for sep in ["\t", "::", " | ", "|"] {
        if let Some((a, b)) = t.split_once(sep) {
            let w = a.trim().trim_matches('"').to_string();
            let d = b.trim().trim_matches('"').to_string();
            if !w.is_empty() && !d.is_empty() { return Some((w, d)); }
        }
    }
    if t.starts_with('"') {
        if let Some(end_q) = t[1..].find("\",") {
            let w = t[1..1 + end_q].trim().to_string();
            let d = t[2 + end_q..].trim().trim_matches('"').to_string();
            if !w.is_empty() && !d.is_empty() { return Some((w, d)); }
        }
    }
    if let Some((a, b)) = t.split_once(',') {
        let w = a.trim().trim_matches('"').to_string();
        let d = b.trim().trim_matches('"').to_string();
        if !w.is_empty() && !d.is_empty() { return Some((w, d)); }
    }
    None
}

#[tauri::command]
fn import_dictionary_bytes(
    state: State<AppState>,
    filename: String,
    bytes: Vec<u8>,
    custom_code: Option<String>,
    custom_name: Option<String>,
) -> Result<DictImportReport, String> {
    let raw_code = custom_code.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| derive_code(&filename));
    let code: String = raw_code.chars().filter(|c| c.is_ascii_alphanumeric()).take(10).collect::<String>().to_uppercase();
    let code = if code.is_empty() { "DICT".to_string() } else { code };
    let stem_name = Path::new(&filename).file_stem().and_then(|s| s.to_str()).unwrap_or("Custom Dictionary").replace(['_', '-'], " ");
    let name = custom_name.filter(|s| !s.trim().is_empty()).unwrap_or(stem_name);
    let low_fn = filename.to_lowercase();

    let mut rows: Vec<(String, String, String, String, String)> = Vec::new();

    if low_fn.ends_with(".sqlite") || low_fn.ends_with(".sqlite3") || low_fn.ends_with(".db") || low_fn.ends_with(".dct") || low_fn.ends_with(".dctx") || low_fn.ends_with(".mybible") {
        let tmp = state.data_dir.join("dict_upload.tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        let src = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| format!("Invalid SQLite dictionary: {e}"))?;
        let tables: Vec<String> = src.prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .map_err(|e| e.to_string())?
            .query_map([], |r| r.get(0)).map_err(|e| e.to_string())?
            .flatten().collect();
        for tbl in tables {
            let mut cols = Vec::new();
            if let Ok(mut pst) = src.prepare(&format!("PRAGMA table_info(\"{tbl}\")")) {
                if let Ok(crows) = pst.query_map([], |r| r.get::<_, String>(1)) {
                    cols = crows.flatten().collect();
                }
            }
            let pick = |names: &[&str]| -> Option<String> {
                names.iter().find_map(|cand| cols.iter().find(|c| c.eq_ignore_ascii_case(cand)).cloned())
            };
            let Some(w_col) = pick(&["word", "term", "topic", "headword", "entry", "title", "strong_id"]) else { continue; };
            let Some(d_col) = pick(&["definition", "meaning", "def", "data", "content", "text", "description"]) else { continue; };
            let p_col = pick(&["pos", "speech_part", "part_of_speech"]);
            let s_col = pick(&["synonyms", "synonym"]);
            let e_col = pick(&["examples", "example"]);
            let sql = format!(
                "SELECT \"{w_col}\", {}, \"{d_col}\", {}, {} FROM \"{tbl}\"",
                p_col.as_ref().map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into()),
                s_col.as_ref().map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into()),
                e_col.as_ref().map(|c| format!("\"{c}\"")).unwrap_or_else(|| "''".into()),
            );
            if let Ok(mut st) = src.prepare(&sql) {
                if let Ok(qrows) = st.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0).unwrap_or_default(),
                        r.get::<_, String>(1).unwrap_or_default(),
                        r.get::<_, String>(2).unwrap_or_default(),
                        r.get::<_, String>(3).unwrap_or_default(),
                        r.get::<_, String>(4).unwrap_or_default(),
                    ))
                }) {
                    for (w, p, d, s, ex) in qrows.flatten() {
                        let cw = strip_tags_simple(&w).trim().to_string();
                        let cd = strip_tags_simple(&d).trim().to_string();
                        if !cw.is_empty() && !cd.is_empty() {
                            rows.push((cw, p.trim().to_string(), cd, s.trim().to_string(), ex.trim().to_string()));
                        }
                    }
                }
            }
            if !rows.is_empty() { break; }
        }
        let _ = std::fs::remove_file(&tmp);
    } else if low_fn.ends_with(".json") {
        let text = String::from_utf8(bytes).map_err(|_| "JSON must be UTF-8".to_string())?;
        let val: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Invalid JSON: {e}"))?;
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    if !k.trim().is_empty() && !s.trim().is_empty() {
                        rows.push((k.trim().into(), String::new(), s.trim().into(), String::new(), String::new()));
                    }
                } else if let Some(m_arr) = v.get("meanings").and_then(|m| m.as_array()) {
                    let w = v.get("word").and_then(|x| x.as_str()).unwrap_or(k).trim().to_string();
                    for m in m_arr {
                        if let Some(d) = m.get("def").or_else(|| m.get("definition")).and_then(|x| x.as_str()) {
                            let pos = m.get("speech_part").or_else(|| m.get("pos")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                            let syns = m.get("synonyms").and_then(|x| x.as_array()).map(|arr| arr.iter().filter_map(|z| z.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                            let ex = m.get("example").and_then(|x| x.as_str()).unwrap_or("").to_string();
                            rows.push((w.clone(), pos, d.trim().into(), syns, ex));
                        }
                    }
                } else if let Some(d) = v.get("definition").or_else(|| v.get("meaning")).and_then(|x| x.as_str()) {
                    let pos = v.get("pos").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let syns = v.get("synonyms").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    rows.push((k.trim().into(), pos, d.trim().into(), syns, String::new()));
                }
            }
        } else if let Some(arr) = val.as_array() {
            for item in arr {
                let w = item.get("word").or_else(|| item.get("term")).and_then(|x| x.as_str()).unwrap_or("").trim();
                let d = item.get("definition").or_else(|| item.get("meaning")).or_else(|| item.get("def")).and_then(|x| x.as_str()).unwrap_or("").trim();
                if !w.is_empty() && !d.is_empty() {
                    let pos = item.get("pos").or_else(|| item.get("speech_part")).and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let syns = item.get("synonyms").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let ex = item.get("example").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    rows.push((w.into(), pos, d.into(), syns, ex));
                }
            }
        }
    } else {
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines() {
            if let Some((w, d)) = parse_csv_pair(line) {
                rows.push((w, String::new(), d, String::new(), String::new()));
            }
        }
    }

    if rows.is_empty() {
        return Err("No valid word/definition entries found in file.".into());
    }

    let mut c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let custom = c_guard.as_mut().ok_or("Custom vault not initialized")?;
    let sample_word = rows[0].0.clone();
    let lens = "Custom Dictionary".to_string();

    let tx = custom.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("INSERT OR REPLACE INTO custom_dicts (code, name, lens) VALUES (?1, ?2, ?3)", (&code, &name, &lens)).map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM custom_dict_entries WHERE dict_code = ?1", (&code,)).map_err(|e| e.to_string())?;
    {
        let mut ins = tx.prepare("INSERT INTO custom_dict_entries (dict_code, word, pos, definition, synonyms, examples) VALUES (?1, ?2, ?3, ?4, ?5, ?6)").map_err(|e| e.to_string())?;
        for (w, p, d, s, ex) in &rows {
            ins.execute((&code, w, p, d, s, ex)).map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;

    Ok(DictImportReport {
        code,
        name,
        lens,
        entries_count: rows.len() as i64,
        sample_word,
    })
}

#[tauri::command]
async fn get_verse_study(state: State<'_, AppState>, book_id: i64, chapter: i64, verse: i64, translations: Vec<String>, min_votes: i64) -> Result<StudyPayload, String> {
    let s_guard = state.study.lock().map_err(|e| e.to_string())?;
    let Some(study) = s_guard.as_ref() else {
        return Ok(StudyPayload { available: false, xrefs: vec![], words: vec![] });
    };
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;

    let books_map: HashMap<i64, String> = vault.prepare_cached("SELECT id, name FROM books").map_err(|e| e.to_string())?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?
        .collect::<Result<HashMap<_, _>, _>>().map_err(|e| e.to_string())?;

    let mut x_stmt = study.prepare_cached("SELECT to_b, to_c, to_v_start, to_v_end, votes FROM xrefs WHERE from_b = ?1 AND from_c = ?2 AND from_v = ?3 AND votes >= ?4 ORDER BY votes DESC LIMIT 45").map_err(|e| e.to_string())?;
    let raw_xrefs: Vec<(i64, i64, i64, i64, i64)> = x_stmt.query_map((book_id, chapter, verse, min_votes), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;

    let prev_sql = "SELECT v.text FROM verses v JOIN translations t ON t.id = v.translation_id WHERE v.book_id = ?1 AND v.chapter = ?2 AND v.verse = ?3 AND t.code = ?4";
    let mut v_prev = vault.prepare_cached(prev_sql).map_err(|e| e.to_string())?;
    let mut c_prev = custom.prepare_cached(prev_sql).map_err(|e| e.to_string())?;

    let mut xrefs = Vec::with_capacity(raw_xrefs.len());
    for (tb, tc, tvs, tve, votes) in raw_xrefs {
        let mut previews = HashMap::new();
        for code in &translations {
            if let Ok(txt) = v_prev.query_row((tb, tc, tvs, code), |r| r.get::<_, String>(0)) { previews.insert(code.clone(), txt); }
            else if let Ok(txt) = c_prev.query_row((tb, tc, tvs, code), |r| r.get::<_, String>(0)) { previews.insert(code.clone(), txt); }
        }
        xrefs.push(XrefHit { to_b: tb, to_c: tc, to_vs: tvs, to_ve: tve, to_book_name: books_map.get(&tb).cloned().unwrap_or_default(), votes, previews });
    }

    let mut w_stmt = study.prepare_cached("SELECT w.pos, w.word_orig, w.translit, w.gloss, w.strong_id, COALESCE(l.meaning, w.gloss) FROM verse_words w LEFT JOIN lexicon l ON l.strong_id = w.strong_id WHERE w.book_id = ?1 AND w.chapter = ?2 AND w.verse = ?3 ORDER BY w.pos ASC").map_err(|e| e.to_string())?;
    let words: Vec<VerseWordItem> = w_stmt.query_map((book_id, chapter, verse), |r| Ok(VerseWordItem { pos: r.get(0)?, word_orig: r.get(1)?, translit: r.get(2)?, gloss: r.get(3)?, strong_id: r.get(4)?, meaning: r.get(5)? })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;

    Ok(StudyPayload { available: true, xrefs, words })
}

#[tauri::command]
async fn get_strongs_occurrences(state: State<'_, AppState>, strong_id: String, translation_code: String, limit: Option<i64>) -> Result<Vec<SearchHit>, String> {
    let s_guard = state.study.lock().map_err(|e| e.to_string())?;
    let Some(study) = s_guard.as_ref() else { return Ok(vec![]); };
    let v_guard = state.vault.lock().map_err(|e| e.to_string())?;
    let c_guard = state.custom.lock().map_err(|e| e.to_string())?;
    let vault = v_guard.as_ref().ok_or("Vault not initialized")?;
    let custom = c_guard.as_ref().ok_or("Custom vault not initialized")?;
    let lim = limit.unwrap_or(35).min(80);

    let books_map: HashMap<i64, String> = vault.prepare_cached("SELECT id, name FROM books").map_err(|e| e.to_string())?.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?.collect::<Result<HashMap<_, _>, _>>().map_err(|e| e.to_string())?;
    let mut st = study.prepare_cached("SELECT DISTINCT book_id, chapter, verse FROM verse_words WHERE strong_id = ?1 ORDER BY book_id, chapter, verse LIMIT ?2").map_err(|e| e.to_string())?;
    let refs: Vec<(i64, i64, i64)> = st.query_map((&strong_id, lim), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;

    let sql = "SELECT v.text FROM verses v JOIN translations t ON t.id = v.translation_id WHERE v.book_id = ?1 AND v.chapter = ?2 AND v.verse = ?3 AND t.code = ?4";
    let mut v_st = vault.prepare_cached(sql).map_err(|e| e.to_string())?;
    let mut c_st = custom.prepare_cached(sql).map_err(|e| e.to_string())?;
    let mut hits = Vec::with_capacity(refs.len());
    for (b, c, v) in refs {
        let txt = v_st.query_row((b, c, v, &translation_code), |r| r.get::<_, String>(0)).or_else(|_| c_st.query_row((b, c, v, &translation_code), |r| r.get::<_, String>(0))).unwrap_or_default();
        hits.push(SearchHit { book_id: b, book_name: books_map.get(&b).cloned().unwrap_or_default(), chapter: c, verse: v, text: txt });
    }
    Ok(hits)
}

#[tauri::command]
async fn pick_android_backup_dir(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_android_fs::AndroidFsExt;
        let api = app.android_fs_async();
        let picked = api.file_picker().pick_dir(None).await.map_err(|e| e.to_string())?;
        let Some(dir_uri) = picked else { return Ok(None); };
        let _ = api.take_persistable_uri_permission(&dir_uri).await;
        let uri_json = serde_json::to_string(&dir_uri).map_err(|e| e.to_string())?;
        let name = api.get_name(&dir_uri).await.unwrap_or_else(|_| "Selected Folder".into());
        let g = state.prefs.lock().map_err(|e| e.to_string())?;
        if let Some(p_conn) = g.as_ref() {
            let _ = p_conn.execute(
                "INSERT INTO kv (k, val) VALUES ('android_backup_dir', ?1) ON CONFLICT(k) DO UPDATE SET val = excluded.val",
                (&uri_json,),
            );
        }
        return Ok(Some(name));
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        let picked: Option<String> = tauri::async_runtime::spawn_blocking(|| {
            #[cfg(target_os = "windows")]
            {
                let out = std::process::Command::new("powershell")
                    .args([
                        "-NoProfile", "-WindowStyle", "Hidden", "-Command",
                        "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.FolderBrowserDialog; $f.Description = 'Choose Kairos Backup Folder'; if ($f.ShowDialog() -eq 'OK') { $f.SelectedPath }"
                    ])
                    .output()
                    .ok()?;
                if !out.status.success() { return None; }
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return if s.is_empty() { None } else { Some(s) };
            }
            #[cfg(target_os = "macos")]
            {
                let out = std::process::Command::new("osascript")
                    .args(["-e", r#"POSIX path of (choose folder with prompt "Choose Kairos Backup Folder")"#])
                    .output()
                    .ok()?;
                if !out.status.success() { return None; }
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return if s.is_empty() { None } else { Some(s) };
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                if let Ok(out) = std::process::Command::new("zenity")
                    .args(["--file-selection", "--directory", "--title=Choose Kairos Backup Folder"])
                    .output()
                {
                    if !out.status.success() { return None; }
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    return if s.is_empty() { None } else { Some(s) };
                }
                if let Ok(out) = std::process::Command::new("kdialog")
                    .args(["--getexistingdirectory", ".", "--title", "Choose Kairos Backup Folder"])
                    .output()
                {
                    if !out.status.success() { return None; }
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    return if s.is_empty() { None } else { Some(s) };
                }
                if let Ok(out) = std::process::Command::new("python3")
                    .args(["-c", "import tkinter as tk, tkinter.filedialog as fd; r=tk.Tk(); r.withdraw(); print(fd.askdirectory(title='Choose Kairos Backup Folder') or '')"])
                    .output()
                {
                    if !out.status.success() { return None; }
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    return if s.is_empty() { None } else { Some(s) };
                }
                None
            }
        })
        .await
        .map_err(|e| e.to_string())?;

        let Some(dir_str) = picked else { return Ok(None); };
        let g = state.prefs.lock().map_err(|e| e.to_string())?;
        if let Some(p_conn) = g.as_ref() {
            let _ = p_conn.execute(
                "INSERT INTO kv (k, val) VALUES ('desktop_backup_dir', ?1) ON CONFLICT(k) DO UPDATE SET val = excluded.val",
                (&dir_str,),
            );
        }
        Ok(Some(dir_str))
    }
}

#[cfg(not(target_os = "android"))]
fn resolve_desktop_backup_dir(app: &AppHandle, state: &State<'_, AppState>) -> PathBuf {
    if let Ok(g) = state.prefs.lock() {
        if let Some(p_conn) = g.as_ref() {
            if let Ok(saved) = p_conn.query_row(
                "SELECT val FROM kv WHERE k = 'desktop_backup_dir'",
                [],
                |r| r.get::<_, String>(0),
            ) {
                let p = PathBuf::from(saved.trim());
                if !p.as_os_str().is_empty() && (p.is_dir() || std::fs::create_dir_all(&p).is_ok()) {
                    return p;
                }
            }
        }
    }
    app.path().download_dir().unwrap_or_else(|_| state.data_dir.clone())
}

#[cfg(target_os = "android")]
async fn write_to_android_dir(app: &AppHandle, state: &State<'_, AppState>, safe_name: &str, bytes: &[u8], mime: &str) -> Result<String, String> {
    use std::io::Write;
    use tauri_plugin_android_fs::{AndroidFsExt, FileUri};

    let uri_json: Option<String> = {
        let g = state.prefs.lock().map_err(|e| e.to_string())?;
        g.as_ref().and_then(|c| c.query_row("SELECT val FROM kv WHERE k = 'android_backup_dir'", [], |r| r.get(0)).ok())
    };
    let Some(uj) = uri_json else {
        return Err("NO_ANDROID_DIR".to_string());
    };
    let dir_uri: FileUri = serde_json::from_str(&uj).map_err(|e| e.to_string())?;
    let api = app.android_fs_async();
    let file_uri = api.create_new_file(&dir_uri, safe_name, Some(mime)).await.map_err(|e| e.to_string())?;
    let mut file = api.open_file_writable(&file_uri).await.map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    let dir_name = api.get_name(&dir_uri).await.unwrap_or_else(|_| "Backup Folder".into());
    Ok(format!("{dir_name}/{safe_name}"))
}

#[tauri::command]
async fn export_text_file(app: AppHandle, state: State<'_, AppState>, filename: String, contents: String) -> Result<String, String> {
    let safe_name: String = filename.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect();
    #[cfg(target_os = "android")]
    {
        return write_to_android_dir(&app, &state, &safe_name, contents.as_bytes(), "text/plain").await;
    }
    #[cfg(not(target_os = "android"))]
    {
        let dir = resolve_desktop_backup_dir(&app, &state);
        let _ = std::fs::create_dir_all(&dir);
        let target = dir.join(&safe_name);
        std::fs::write(&target, contents.as_bytes()).map_err(|e| e.to_string())?;
        Ok(target.display().to_string())
    }
}

#[tauri::command]
async fn export_binary_file(app: AppHandle, state: State<'_, AppState>, filename: String, bytes: Vec<u8>) -> Result<String, String> {
    let safe_name: String = filename.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' }).collect();
    #[cfg(target_os = "android")]
    {
        return write_to_android_dir(&app, &state, &safe_name, &bytes, "image/png").await;
    }
    #[cfg(not(target_os = "android"))]
    {
        let dir = resolve_desktop_backup_dir(&app, &state);
        let _ = std::fs::create_dir_all(&dir);
        let target = dir.join(&safe_name);
        std::fs::write(&target, &bytes).map_err(|e| e.to_string())?;
        Ok(target.display().to_string())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_android_fs::init());
    builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("."));
            let resource_dir = app.path().resource_dir().ok();
            app.manage(AppState {
                vault: Mutex::new(None),
                study: Mutex::new(None),
                custom: Mutex::new(None),
                prefs: Mutex::new(None),
                data_dir,
                resource_dir,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ensure_ready,
            get_bootstrap,
            get_verse_count,
            get_chapter,
            get_daily_verse,
            mark_read_today,
            search_verses,
            save_prefs,
            import_bible_bytes,
            scan_drop_in,
            export_text_file,
            get_verse_study,
            get_strongs_occurrences,
            export_binary_file,
            pick_android_backup_dir,
            lookup_dictionary,
            import_dictionary_bytes
        ])
        .run(tauri::generate_context!())
        .expect("error while running Bible: Kairos Collection");
}
