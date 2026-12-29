use std::collections::HashSet;

use anyhow::{Result, bail};

use crate::application::ports::{
    BatchReceipt, Clock, Destination, DestinationRunContext, ExportHistorySource, ExportLedger,
    ExportRunFinish, ExportRunStart, ExportStatus, Reporter,
};

const PAGE_SIZE: usize = 500;

/// Destination-neutral listening event projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortableListen {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub track_mbid: Option<String>,
    pub artist_mbid: Option<String>,
    pub album_mbid: Option<String>,
    pub track_url: Option<String>,
    pub artist_url: Option<String>,
    pub album_url: Option<String>,
    pub timestamp_utc: i64,
    pub source: String,
    pub fetched_at_utc: i64,
}

/// A portable listen plus its internal source row identifier for ledger tracking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportItem {
    pub source_id: i64,
    pub listen: PortableListen,
}

/// Stable pagination position for an export source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportCursor {
    pub timestamp_utc: i64,
    pub source_id: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportFilter {
    pub from: Option<i64>,
    pub to: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportPage {
    pub items: Vec<ExportItem>,
    pub next_cursor: Option<ExportCursor>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportRequest {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub dry_run: bool,
    pub fresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportOutcome {
    pub run_id: Option<i64>,
    pub seen: usize,
    pub planned: usize,
    pub sent: usize,
    pub skipped: usize,
    pub failed: usize,
    pub dry_run: bool,
}

/// Resumable outbound export from local history to one destination.
pub struct ExportHistory<'a> {
    source: &'a dyn ExportHistorySource,
    ledger: &'a dyn ExportLedger,
    destination: &'a dyn Destination,
    clock: &'a dyn Clock,
}

impl<'a> ExportHistory<'a> {
    pub fn new(
        source: &'a dyn ExportHistorySource,
        ledger: &'a dyn ExportLedger,
        destination: &'a dyn Destination,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            source,
            ledger,
            destination,
            clock,
        }
    }

    pub async fn execute(
        &self,
        request: ExportRequest,
        reporter: &mut dyn Reporter,
    ) -> Result<ExportOutcome> {
        if request.from.is_some_and(|value| value < 0) || request.to.is_some_and(|value| value < 0)
        {
            bail!("export timestamps must be non-negative");
        }
        if let (Some(from), Some(to)) = (request.from, request.to)
            && from > to
        {
            bail!("export `from` timestamp must not be later than `to`");
        }

        let descriptor = self.destination.descriptor();
        if descriptor.batch_size == 0 {
            bail!(
                "destination `{}` reported an invalid batch size",
                descriptor.id
            );
        }

        reporter.export_started(&descriptor.display_name, request.dry_run)?;
        self.source.ensure_ready().await?;
        let account_name = self
            .source
            .account_name()
            .await?
            .unwrap_or_else(|| "local".to_string());
        let account_key = if descriptor.account_key.trim().is_empty() {
            account_name.clone()
        } else {
            descriptor.account_key.clone()
        };

        let now = self.clock.now_unix();
        let run_id = if request.dry_run {
            None
        } else {
            Some(
                self.ledger
                    .begin_run(&ExportRunStart {
                        destination: descriptor.id.clone(),
                        destination_account: account_key.clone(),
                        mode: if request.from.is_none() && request.to.is_none() {
                            "full".to_string()
                        } else {
                            "incremental".to_string()
                        },
                        from: request.from,
                        to: request.to,
                        started_at: now,
                        app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
                    })
                    .await?,
            )
        };
        let context = DestinationRunContext {
            run_id: run_id.unwrap_or(0),
            account_name: account_name.clone(),
            started_at: now,
            dry_run: request.dry_run,
        };

        if let Err(err) = self.destination.begin(&context).await {
            if let Some(run_id) = run_id {
                let _ = self
                    .ledger
                    .finish_run(
                        run_id,
                        &ExportRunFinish {
                            status: ExportStatus::Failed,
                            finished_at: self.clock.now_unix(),
                            items_seen: 0,
                            items_sent: 0,
                            items_skipped: 0,
                            items_failed: 0,
                            error_code: Some("destination_begin_failed".to_string()),
                        },
                    )
                    .await;
            }
            return Err(err);
        }

        if request.fresh
            && !request.dry_run
            && let Err(err) = self
                .ledger
                .reset_destination(&descriptor.id, &account_key)
                .await
        {
            if let Some(run_id) = run_id {
                let _ = self
                    .ledger
                    .finish_run(
                        run_id,
                        &ExportRunFinish {
                            status: ExportStatus::Failed,
                            finished_at: self.clock.now_unix(),
                            items_seen: 0,
                            items_sent: 0,
                            items_skipped: 0,
                            items_failed: 0,
                            error_code: Some("ledger_reset_failed".to_string()),
                        },
                    )
                    .await;
            }
            return Err(err);
        }
        let completed = if request.fresh {
            HashSet::new()
        } else {
            self.ledger
                .completed_source_ids(&descriptor.id, &account_key)
                .await?
        };

        let mut outcome = ExportOutcome {
            run_id,
            seen: 0,
            planned: 0,
            sent: 0,
            skipped: 0,
            failed: 0,
            dry_run: request.dry_run,
        };
        let filter = ExportFilter {
            from: request.from,
            to: request.to,
        };
        let mut after: Option<ExportCursor> = None;
        let mut pending: Vec<ExportItem> = Vec::with_capacity(descriptor.batch_size);
        let mut first_error: Option<anyhow::Error> = None;

        loop {
            let page = match self.source.page(after.as_ref(), &filter, PAGE_SIZE).await {
                Ok(page) => page,
                Err(err) => {
                    first_error = Some(err);
                    break;
                }
            };
            if page.items.is_empty() {
                break;
            }
            for item in page.items {
                outcome.seen += 1;
                if completed.contains(&item.source_id) {
                    outcome.skipped += 1;
                    continue;
                }
                outcome.planned += 1;
                pending.push(item);
                if pending.len() >= descriptor.batch_size {
                    if let Err(err) = flush_batch(
                        self.ledger,
                        self.destination,
                        &descriptor.id,
                        &account_key,
                        context.run_id,
                        request.dry_run,
                        &mut pending,
                        &mut outcome,
                        self.clock.now_unix(),
                    )
                    .await
                    {
                        first_error = Some(err);
                        break;
                    }
                    if let Err(err) = reporter.export_progress(
                        &descriptor.display_name,
                        outcome.sent,
                        outcome.failed,
                    ) {
                        first_error = Some(err.into());
                        break;
                    }
                }
            }
            if first_error.is_some() {
                break;
            }
            after = page.next_cursor;
            if after.is_none() {
                break;
            }
        }

        if first_error.is_none()
            && !pending.is_empty()
            && let Err(err) = flush_batch(
                self.ledger,
                self.destination,
                &descriptor.id,
                &account_key,
                context.run_id,
                request.dry_run,
                &mut pending,
                &mut outcome,
                self.clock.now_unix(),
            )
            .await
        {
            first_error = Some(err);
        }

        let status = if first_error.is_some() {
            ExportStatus::Failed
        } else if outcome.failed > 0 {
            ExportStatus::Partial
        } else {
            ExportStatus::Succeeded
        };

        if let Err(err) = self.destination.finish(&context, status).await
            && first_error.is_none()
        {
            first_error = Some(err);
        }

        if let Some(run_id) = run_id {
            let final_status = if first_error.is_some() {
                ExportStatus::Failed
            } else {
                status
            };
            let error_code = if final_status == ExportStatus::Failed {
                Some("export_failed".to_string())
            } else {
                None
            };
            self.ledger
                .finish_run(
                    run_id,
                    &ExportRunFinish {
                        status: final_status,
                        finished_at: self.clock.now_unix(),
                        items_seen: outcome.seen,
                        items_sent: outcome.sent,
                        items_skipped: outcome.skipped,
                        items_failed: outcome.failed,
                        error_code,
                    },
                )
                .await?;
        }

        reporter.export_finished(
            &descriptor.display_name,
            outcome.seen,
            outcome.planned,
            outcome.sent,
            outcome.skipped,
            outcome.failed,
            outcome.dry_run,
        )?;
        if let Some(err) = first_error {
            return Err(err);
        }
        Ok(outcome)
    }
}

#[allow(clippy::too_many_arguments)]
async fn flush_batch(
    ledger: &dyn ExportLedger,
    destination: &dyn Destination,
    destination_id: &str,
    account_key: &str,
    run_id: i64,
    dry_run: bool,
    pending: &mut Vec<ExportItem>,
    outcome: &mut ExportOutcome,
    now: i64,
) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    if dry_run {
        pending.clear();
        return Ok(());
    }

    match destination.write_batch(pending).await {
        Ok(receipt) => {
            apply_receipt(
                ledger,
                destination_id,
                account_key,
                run_id,
                pending,
                receipt,
                outcome,
                now,
            )
            .await?;
            pending.clear();
            Ok(())
        }
        Err(err) => {
            for item in pending.iter() {
                ledger
                    .record_failed(
                        run_id,
                        destination_id,
                        account_key,
                        item.source_id,
                        &err.code,
                        now,
                    )
                    .await?;
                outcome.failed += 1;
            }
            pending.clear();
            bail!(err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn apply_receipt(
    ledger: &dyn ExportLedger,
    destination_id: &str,
    account_key: &str,
    run_id: i64,
    pending: &[ExportItem],
    receipt: BatchReceipt,
    outcome: &mut ExportOutcome,
    now: i64,
) -> Result<()> {
    let accepted: HashSet<i64> = receipt.accepted.iter().copied().collect();
    let remote_keys = receipt.remote_keys;
    let failures: std::collections::HashMap<i64, String> = receipt
        .failures
        .into_iter()
        .map(|failure| (failure.source_id, failure.code))
        .collect();

    for item in pending {
        if accepted.contains(&item.source_id) {
            ledger
                .record_sent(
                    run_id,
                    destination_id,
                    account_key,
                    item.source_id,
                    remote_keys.get(&item.source_id).map(String::as_str),
                    now,
                )
                .await?;
            outcome.sent += 1;
        } else {
            let code = failures
                .get(&item.source_id)
                .cloned()
                .unwrap_or_else(|| "destination_rejected".to_string());
            ledger
                .record_failed(
                    run_id,
                    destination_id,
                    account_key,
                    item.source_id,
                    &code,
                    now,
                )
                .await?;
            outcome.failed += 1;
        }
    }
    Ok(())
}
