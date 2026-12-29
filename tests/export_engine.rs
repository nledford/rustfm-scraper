use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;

use anyhow::Result;
use async_trait::async_trait;

use rustfm_scraper::application::export::{
    ExportCursor, ExportFilter, ExportHistory, ExportItem, ExportPage, ExportRequest,
    PortableListen,
};
use rustfm_scraper::application::ports::{
    BatchReceipt, Clock, Destination, DestinationDescriptor, DestinationError,
    DestinationRunContext, ExportHistorySource, ExportItemFailure, ExportLedger, ExportRunFinish,
    ExportRunStart, ExportStatus,
};
use rustfm_scraper::cli::presentation::ConsoleReporter;

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now_unix(&self) -> i64 {
        self.0
    }

    fn today_start_unix(&self) -> i64 {
        self.0 - self.0.rem_euclid(86_400)
    }
}

struct FakeSource {
    pages: Mutex<VecDeque<Vec<ExportItem>>>,
    calls: Mutex<Vec<Option<ExportCursor>>>,
    fail: bool,
}

impl FakeSource {
    fn new(pages: Vec<Vec<ExportItem>>) -> Self {
        Self {
            pages: Mutex::new(pages.into()),
            calls: Mutex::new(Vec::new()),
            fail: false,
        }
    }

    fn failing() -> Self {
        Self {
            pages: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
            fail: true,
        }
    }
}

#[async_trait(?Send)]
impl ExportHistorySource for FakeSource {
    async fn ensure_ready(&self) -> Result<()> {
        Ok(())
    }

    async fn account_name(&self) -> Result<Option<String>> {
        Ok(Some("tester".into()))
    }

    async fn page(
        &self,
        after: Option<&ExportCursor>,
        _filter: &ExportFilter,
        _limit: usize,
    ) -> Result<ExportPage> {
        self.calls.lock().unwrap().push(after.cloned());
        if self.fail {
            anyhow::bail!("source failed");
        }
        let items = self.pages.lock().unwrap().pop_front().unwrap_or_default();
        let next_cursor = if items.is_empty() || self.pages.lock().unwrap().is_empty() {
            None
        } else {
            let last = items.last().unwrap();
            Some(ExportCursor {
                timestamp_utc: last.listen.timestamp_utc,
                source_id: last.source_id,
            })
        };
        Ok(ExportPage { items, next_cursor })
    }
}

#[derive(Default)]
struct LedgerState {
    runs: Vec<(ExportRunStart, Option<ExportRunFinish>)>,
    completed: HashSet<i64>,
    sent: Vec<(i64, Option<String>)>,
    failed: Vec<(i64, String)>,
    reset_calls: usize,
}

struct FakeLedger {
    state: Mutex<LedgerState>,
    fail_begin: bool,
    fail_reset: bool,
    fail_finish: bool,
}

impl FakeLedger {
    fn new(completed: impl IntoIterator<Item = i64>) -> Self {
        Self {
            state: Mutex::new(LedgerState {
                completed: completed.into_iter().collect(),
                ..LedgerState::default()
            }),
            fail_begin: false,
            fail_reset: false,
            fail_finish: false,
        }
    }

    fn failing_begin() -> Self {
        let mut ledger = Self::new([]);
        ledger.fail_begin = true;
        ledger
    }

    fn failing_reset() -> Self {
        let mut ledger = Self::new([]);
        ledger.fail_reset = true;
        ledger
    }
}

#[async_trait(?Send)]
impl ExportLedger for FakeLedger {
    async fn begin_run(&self, start: &ExportRunStart) -> Result<i64> {
        if self.fail_begin {
            anyhow::bail!("begin failed");
        }
        let mut state = self.state.lock().unwrap();
        state.runs.push((start.clone(), None));
        Ok(state.runs.len() as i64)
    }

    async fn finish_run(&self, run_id: i64, finish: &ExportRunFinish) -> Result<()> {
        if self.fail_finish {
            anyhow::bail!("finish failed");
        }
        let mut state = self.state.lock().unwrap();
        let index = (run_id as usize).saturating_sub(1);
        state.runs[index].1 = Some(finish.clone());
        Ok(())
    }

    async fn reset_destination(&self, _destination: &str, _account: &str) -> Result<()> {
        if self.fail_reset {
            anyhow::bail!("reset failed");
        }
        let mut state = self.state.lock().unwrap();
        state.reset_calls += 1;
        state.completed.clear();
        Ok(())
    }

    async fn completed_source_ids(
        &self,
        _destination: &str,
        _account: &str,
    ) -> Result<HashSet<i64>> {
        Ok(self.state.lock().unwrap().completed.clone())
    }

    async fn record_sent(
        &self,
        _run_id: i64,
        _destination: &str,
        _account: &str,
        source_id: i64,
        remote_key: Option<&str>,
        _updated_at: i64,
    ) -> Result<()> {
        self.state
            .lock()
            .unwrap()
            .sent
            .push((source_id, remote_key.map(str::to_string)));
        Ok(())
    }

    async fn record_failed(
        &self,
        _run_id: i64,
        _destination: &str,
        _account: &str,
        source_id: i64,
        error_code: &str,
        _updated_at: i64,
    ) -> Result<()> {
        self.state
            .lock()
            .unwrap()
            .failed
            .push((source_id, error_code.to_string()));
        Ok(())
    }
}

struct FakeDestination {
    descriptor: DestinationDescriptor,
    begin_error: Option<String>,
    finish_error: Option<String>,
    write_error: Option<DestinationError>,
    receipts: Mutex<VecDeque<BatchReceipt>>,
    batches: Mutex<Vec<Vec<i64>>>,
    begin_calls: Mutex<usize>,
    finish_calls: Mutex<Vec<ExportStatus>>,
}

impl FakeDestination {
    fn new(batch_size: usize) -> Self {
        Self {
            descriptor: DestinationDescriptor {
                id: "fake".into(),
                display_name: "Fake destination".into(),
                account_key: "fake-account".into(),
                batch_size,
                public: false,
            },
            begin_error: None,
            finish_error: None,
            write_error: None,
            receipts: Mutex::new(VecDeque::new()),
            batches: Mutex::new(Vec::new()),
            begin_calls: Mutex::new(0),
            finish_calls: Mutex::new(Vec::new()),
        }
    }

    fn with_begin_error(mut self) -> Self {
        self.begin_error = Some("begin failed".into());
        self
    }

    fn with_finish_error(mut self) -> Self {
        self.finish_error = Some("finish failed".into());
        self
    }

    fn with_write_error(mut self) -> Self {
        self.write_error = Some(DestinationError::new("write_failed", "write failed", false));
        self
    }

    fn with_receipt(self, receipt: BatchReceipt) -> Self {
        self.receipts.lock().unwrap().push_back(receipt);
        self
    }
}

#[async_trait(?Send)]
impl Destination for FakeDestination {
    fn descriptor(&self) -> DestinationDescriptor {
        self.descriptor.clone()
    }

    async fn begin(&self, _context: &DestinationRunContext) -> Result<()> {
        *self.begin_calls.lock().unwrap() += 1;
        if let Some(message) = &self.begin_error {
            anyhow::bail!("{message}");
        }
        Ok(())
    }

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError> {
        self.batches
            .lock()
            .unwrap()
            .push(items.iter().map(|item| item.source_id).collect());
        if let Some(error) = &self.write_error {
            return Err(error.clone());
        }
        if let Some(receipt) = self.receipts.lock().unwrap().pop_front() {
            return Ok(receipt);
        }
        Ok(BatchReceipt {
            accepted: items.iter().map(|item| item.source_id).collect(),
            remote_keys: Default::default(),
            failures: Vec::new(),
        })
    }

    async fn finish(&self, _context: &DestinationRunContext, status: ExportStatus) -> Result<()> {
        self.finish_calls.lock().unwrap().push(status);
        if let Some(message) = &self.finish_error {
            anyhow::bail!("{message}");
        }
        Ok(())
    }
}

fn item(source_id: i64, title: &str) -> ExportItem {
    ExportItem {
        source_id,
        listen: PortableListen {
            title: title.into(),
            artist: "Artist".into(),
            album: Some("Album".into()),
            track_mbid: None,
            artist_mbid: None,
            album_mbid: None,
            track_url: None,
            artist_url: None,
            album_url: None,
            timestamp_utc: source_id * 10,
            source: "lastfm".into(),
            fetched_at_utc: 1,
        },
    }
}

#[tokio::test]
async fn export_rejects_invalid_requests_without_ledger_or_destination_calls() {
    let source = FakeSource::new(Vec::new());
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(2);
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    for request in [
        ExportRequest {
            from: Some(200),
            to: Some(100),
            ..Default::default()
        },
        ExportRequest {
            from: Some(-1),
            ..Default::default()
        },
    ] {
        let error = ExportHistory::new(&source, &ledger, &destination, &clock)
            .execute(request, &mut reporter)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timestamp"));
    }
    assert!(ledger.state.lock().unwrap().runs.is_empty());
    assert_eq!(*destination.begin_calls.lock().unwrap(), 0);

    let zero_batch = FakeDestination::new(0);
    let error = ExportHistory::new(&source, &ledger, &zero_batch, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("batch size"));
}

#[tokio::test]
async fn export_dry_run_does_not_mutate_ledger_or_destination() {
    let source = FakeSource::new(vec![vec![item(1, "One"), item(2, "Two")]]);
    let ledger = FakeLedger::new([1]);
    let destination = FakeDestination::new(10);
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    let outcome = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(
            ExportRequest {
                dry_run: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap();
    assert_eq!(outcome.seen, 2);
    assert_eq!(outcome.planned, 1);
    assert_eq!(outcome.skipped, 1);
    assert_eq!(outcome.sent, 0);
    {
        let state = ledger.state.lock().unwrap();
        assert!(state.runs.is_empty());
        assert_eq!(state.reset_calls, 0);
        assert!(state.sent.is_empty());
        assert!(state.failed.is_empty());
    }
    assert!(destination.batches.lock().unwrap().is_empty());

    let outcome = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(
            ExportRequest {
                dry_run: true,
                fresh: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap();
    assert_eq!(outcome.skipped, 0);
    assert_eq!(ledger.state.lock().unwrap().reset_calls, 0);
}

#[tokio::test]
async fn export_destination_begin_failure_marks_run_failed_without_reset() {
    let source = FakeSource::new(vec![vec![item(1, "One")]]);
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(10).with_begin_error();
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    let error = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(
            ExportRequest {
                fresh: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("begin failed"));
    let state = ledger.state.lock().unwrap();
    assert_eq!(state.reset_calls, 0);
    assert_eq!(state.runs.len(), 1);
    let finish = state.runs[0].1.as_ref().unwrap();
    assert_eq!(finish.status, ExportStatus::Failed);
    assert_eq!(
        finish.error_code.as_deref(),
        Some("destination_begin_failed")
    );
    assert!(destination.batches.lock().unwrap().is_empty());
}

#[tokio::test]
async fn export_write_error_records_failures_and_failed_run() {
    let source = FakeSource::new(vec![vec![item(1, "One"), item(2, "Two")]]);
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(10).with_write_error();
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    let error = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("write failed"));
    let state = ledger.state.lock().unwrap();
    assert_eq!(state.failed.len(), 2);
    assert!(state.sent.is_empty());
    let finish = state.runs[0].1.as_ref().unwrap();
    assert_eq!(finish.status, ExportStatus::Failed);
    assert_eq!(finish.items_failed, 2);
}

#[tokio::test]
async fn export_partial_receipt_records_remote_key_and_partial_status() {
    let source = FakeSource::new(vec![vec![item(1, "One"), item(2, "Two")]]);
    let ledger = FakeLedger::new([]);
    let mut receipt = BatchReceipt::default();
    receipt.accepted.push(1);
    receipt.remote_keys.insert(1, "rkey-1".into());
    receipt.failures.push(ExportItemFailure {
        source_id: 2,
        code: "rejected".into(),
    });
    let destination = FakeDestination::new(10).with_receipt(receipt);
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    let outcome = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(outcome.sent, 1);
    assert_eq!(outcome.failed, 1);
    let state = ledger.state.lock().unwrap();
    assert_eq!(state.sent, vec![(1, Some("rkey-1".into()))]);
    assert_eq!(state.failed, vec![(2, "rejected".into())]);
    assert_eq!(
        state.runs[0].1.as_ref().unwrap().status,
        ExportStatus::Partial
    );
}

#[tokio::test]
async fn export_multi_page_source_flushes_batches_in_order() {
    let source = FakeSource::new(vec![
        vec![item(1, "One"), item(2, "Two")],
        vec![item(3, "Three")],
    ]);
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(2);
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());

    let outcome = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(outcome.seen, 3);
    assert_eq!(outcome.sent, 3);
    assert_eq!(
        *destination.batches.lock().unwrap(),
        vec![vec![1, 2], vec![3]]
    );
    let calls = source.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].is_none());
    assert_eq!(calls[1].as_ref().unwrap().source_id, 2);
}

#[tokio::test]
async fn export_finish_and_source_failures_finalize_run_failed() {
    let source = FakeSource::new(vec![vec![item(1, "One")]]);
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(10).with_finish_error();
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());
    let error = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("finish failed"));
    assert_eq!(
        ledger.state.lock().unwrap().runs[0]
            .1
            .as_ref()
            .unwrap()
            .status,
        ExportStatus::Failed
    );

    let source = FakeSource::failing();
    let ledger = FakeLedger::new([]);
    let destination = FakeDestination::new(10);
    let error = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("source failed"));
    assert_eq!(
        ledger.state.lock().unwrap().runs[0]
            .1
            .as_ref()
            .unwrap()
            .status,
        ExportStatus::Failed
    );
}

#[tokio::test]
async fn export_begin_and_reset_failures_propagate() {
    let source = FakeSource::new(vec![vec![item(1, "One")]]);
    let ledger = FakeLedger::failing_begin();
    let destination = FakeDestination::new(10);
    let clock = FixedClock(100);
    let mut reporter = ConsoleReporter::new(Vec::new());
    assert!(
        ExportHistory::new(&source, &ledger, &destination, &clock)
            .execute(ExportRequest::default(), &mut reporter)
            .await
            .is_err()
    );

    let ledger = FakeLedger::failing_reset();
    let error = ExportHistory::new(&source, &ledger, &destination, &clock)
        .execute(
            ExportRequest {
                fresh: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("reset failed"));
    assert_eq!(
        ledger.state.lock().unwrap().runs[0]
            .1
            .as_ref()
            .unwrap()
            .error_code
            .as_deref(),
        Some("ledger_reset_failed")
    );
}
