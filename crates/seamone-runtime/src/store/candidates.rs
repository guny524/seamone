//! Only a completed queue row makes a file visible. All final names and orphan
//! collection are serialized by the same SQLite immediate transaction.
use rusqlite::Transaction;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, io::Write, path::Path};

pub(super) fn id(weights: &[u8]) -> String {
    format!("speech-{:x}", Sha256::digest(weights))
}

fn valid_id(value: &str) -> bool {
    value.strip_prefix("speech-").is_some_and(|hash| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

fn ensure_directory(root: &Path) -> Result<(), String> {
    if !root.exists() {
        fs::create_dir(root).map_err(|e| e.to_string())?;
    }
    if root.canonicalize().map_err(|e| e.to_string())? != root || !root.is_dir() {
        return Err("학습 결과 폴더가 바뀌었습니다.".into());
    }
    Ok(())
}

pub(super) fn save(root: &Path, key: &str, weights: &[u8]) -> Result<(), String> {
    if weights.is_empty() || id(weights) != key {
        return Err("학습 결과가 비어 있거나 식별자가 다릅니다.".into());
    }
    ensure_directory(root)?;
    let path = root.join(key);
    if path.exists() {
        if read(root, key)? != weights {
            return Err("기존 학습 결과와 일치하지 않습니다.".into());
        }
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    file.write_all(weights).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    file.persist_noclobber(path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    fs::File::open(root)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) fn read(root: &Path, key: &str) -> Result<Vec<u8>, String> {
    let path = root.join(key);
    if !valid_id(key) || path.canonicalize().map_err(|e| e.to_string())? != path || !path.is_file()
    {
        return Err("학습 결과의 경로가 잘못됐습니다.".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if id(&bytes) != key {
        return Err("학습 결과가 손상됐습니다.".into());
    }
    Ok(bytes)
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
