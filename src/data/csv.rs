use anyhow::{Context, Result};
use num_format::ToFormattedString;

use crate::data;
use crate::data::record::ScrobbleRecord;
use crate::domain::{History, Scrobble};
use crate::utils;

pub fn save_to_csv(scrobbles: &[Scrobble], username: &str) -> Result<i32> {
    let file = data::build_file_path(username, "csv")?;
    let history = History::new(scrobbles.to_vec());

    let mut wtr = csv::Writer::from_path(file).context("Error creating csv writer")?;
    write_csv(&history, &mut wtr)?;
    wtr.flush().context("Error flushing csv writer")?;

    Ok(history.total_saved_scrobbles())
}

pub fn append_to_csv(
    scrobbles: &[Scrobble],
    saved_scrobbles: &mut History,
    username: &str,
) -> Result<i32> {
    let file = data::build_file_path(username, "csv")?;

    saved_scrobbles.append(scrobbles.iter().cloned());

    let mut wtr = csv::Writer::from_path(file).context("Error creating csv writer")?;
    write_csv(saved_scrobbles, &mut wtr)?;
    wtr.flush().context("Error flushing csv writer")?;

    Ok(saved_scrobbles.total_saved_scrobbles())
}

fn write_csv(history: &History, wtr: &mut csv::Writer<std::fs::File>) -> Result<()> {
    for scrobble in history {
        let record = ScrobbleRecord::from_scrobble(scrobble)?;
        wtr.serialize(record)?;
    }
    Ok(())
}

pub fn load_from_csv(username: &str) -> Result<History> {
    println!("Loading saved scrobbles from `{}.csv`...", username);

    let file = data::build_file_path(username, "csv")?;

    let mut rdr = csv::Reader::from_path(file).context("Error creating csv reader")?;
    let records = rdr
        .deserialize::<ScrobbleRecord>()
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let scrobbles = records
        .into_iter()
        .map(ScrobbleRecord::into_scrobble)
        .collect::<Result<Vec<_>>>()?;
    let history = History::new(scrobbles);

    println!(
        "{} saved scrobbles retrieved from file\n",
        history
            .total_saved_scrobbles()
            .to_formatted_string(&utils::get_locale())
    );

    Ok(history)
}
