use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use anyhow::Result;

use crate::data;
use crate::data::record::ScrobbleRecord;
use crate::domain::{History, Scrobble};

pub fn save_to_json(scrobbles: &[Scrobble], username: &str) -> Result<i32> {
    let file = data::build_file_path(username, "json")?;
    let history = History::new(scrobbles.to_vec());
    save_history_as_json(&history, &file)?;
    Ok(history.total_saved_scrobbles())
}

pub fn append_to_json(
    scrobbles: &[Scrobble],
    saved_scrobbles: &mut History,
    username: &str,
) -> Result<i32> {
    let file = data::build_file_path(username, "json")?;
    saved_scrobbles.append(scrobbles.iter().cloned());
    save_history_as_json(saved_scrobbles, &file)?;
    Ok(saved_scrobbles.total_saved_scrobbles())
}

pub fn load_from_json(username: &str) -> Result<History> {
    let file = data::build_file_path(username, "json")?;
    load_history_from_json(&file)
}

fn save_history_as_json(history: &History, file: &Path) -> Result<()> {
    let records = history
        .iter()
        .map(ScrobbleRecord::from_scrobble)
        .collect::<Result<Vec<_>>>()?;
    let f = File::create(file)?;
    let bw = BufWriter::new(f);
    serde_json::to_writer_pretty(bw, &records)?;
    Ok(())
}

fn load_history_from_json(file: &Path) -> Result<History> {
    let f = File::open(file)?;
    let br = BufReader::new(f);
    let records: Vec<ScrobbleRecord> = serde_json::from_reader(br)?;
    let scrobbles = records
        .into_iter()
        .map(ScrobbleRecord::into_scrobble)
        .collect::<Result<Vec<_>>>()?;
    Ok(History::new(scrobbles))
}
