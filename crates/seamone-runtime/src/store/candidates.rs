//! Only a completed queue row makes a file visible. All final names and orphan
//! collection are serialized by the same SQLite immediate transaction.
use rusqlite::Transaction;
use std::{collections::HashSet, fs, path::Path};

pub(super) fn valid_id(value: &str) -> bool {
    value.strip_prefix("speech-").is_some_and(|hash| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

pub(super) fn ensure_directory(root: &Path) -> Result<(), String> {
    if !root.exists() {
        fs::create_dir(root).map_err(|e| e.to_string())?;
    }
    if root.canonicalize().map_err(|e| e.to_string())? != root || !root.is_dir() {
        return Err("학습 결과 폴더가 바뀌었습니다.".into());
    }
    Ok(())
}

pub(super) fn recover(root: &Path, tx: &Transaction<'_>) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }
    ensure_directory(root)?;
    let mut query = tx.prepare(
        "SELECT adapter_id FROM training_queue WHERE status='complete' AND adapter_id IS NOT NULL"
    ).map_err(|e| e.to_string())?;
    let live = query
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(|e| e.to_string())?;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(key) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if valid_id(&key)
            && !live.contains(&key)
            && entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
