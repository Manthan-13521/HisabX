//! Bound blocking work at the IPC boundary, before any SQLite or file operation.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

thread_local! {
    static READ_CANCELLATION: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

pub(crate) fn read_cancellation() -> Option<Arc<AtomicBool>> {
    READ_CANCELLATION.with(|slot| slot.borrow().clone())
}

fn superseded() -> String {
    crate::AppError::Conflict("Search replaced by a newer request.".into()).to_ipc_string()
}

type Job = Box<dyn FnOnce() + Send + 'static>;

pub(crate) struct Worker {
    tx: SyncSender<Job>,
    thread: JoinHandle<()>,
}

impl Worker {
    pub(crate) fn new(name: &str, queue_capacity: usize) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Job>(queue_capacity);
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            while let Ok(job) = rx.recv() {
                job();
            }
        })?;
        Ok(Self { tx, thread })
    }

    pub(crate) fn try_submit(&self, job: Job) -> bool {
        match self.tx.try_send(job) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => false,
        }
    }

    pub(crate) fn drain(self) {
        drop(self.tx);
        if self.thread.join().is_err() {
            tracing::error!("Blocking command worker terminated unexpectedly");
        }
    }
}

struct ActiveTransfer(Arc<AtomicBool>);

impl Drop for ActiveTransfer {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) struct CommandDispatch {
    transfer_active: Arc<AtomicBool>,
    lanes: Mutex<Option<[Worker; 8]>>,
    latest_searches: Mutex<[Option<Arc<AtomicBool>>; 4]>,
}

impl CommandDispatch {
    pub(crate) fn new() -> std::io::Result<Self> {
        Ok(Self {
            transfer_active: Arc::new(AtomicBool::new(false)),
            latest_searches: Mutex::new([None, None, None, None]),
            lanes: Mutex::new(Some([
                Worker::new("hisab-commands", 16)?,
                Worker::new("hisab-workspace-reads", 8)?,
                Worker::new("hisab-maintenance", 2)?,
                Worker::new("hisab-payment-reads", 6)?,
                Worker::new("hisab-reports", 2)?,
                Worker::new("hisab-sale-reads", 6)?,
                Worker::new("hisab-ledger-filters", 4)?,
                Worker::new("hisab-cleanup", 1)?,
            ])),
        })
    }

    pub(crate) fn enqueue(
        &self,
        invoke: tauri::ipc::Invoke<tauri::Wry>,
        handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool,
    ) {
        let command = invoke.message.command().to_owned();
        // Reject duplicate transfers before they can queue behind the maintenance worker.
        let transfer = match command.as_str() {
            "cmd_run_cloud_backup_now" | "cmd_restore_from_cloud" | "cmd_login_restore_from_cloud"
            | "cmd_create_backup" | "cmd_validate_and_restore_backup" => {
                if self.transfer_active.swap(true, Ordering::AcqRel) {
                    invoke.resolver.reject(crate::AppError::Conflict(
                        "A backup or restore is already in progress.".into(),
                    ).to_ipc_string());
                    return;
                }
                Some(ActiveTransfer(self.transfer_active.clone()))
            }
            _ => None,
        };
        let lane = command_lane(&command);
        let replace_previous = matches!(
            invoke.message.payload(),
            tauri::ipc::InvokeBody::Json(args) if args.get("replacePrevious").and_then(|v| v.as_bool()) == Some(true)
        );
        let read_slot = match (command.as_str(), replace_previous) {
            ("cmd_list_customers", true) => Some(0),
            ("cmd_list_sales_register", true) => Some(1),
            ("cmd_list_transactions", true) | ("cmd_get_customer_workspace", _) => Some(2),
            ("cmd_list_payments", true) => Some(3),
            _ => None,
        };
        let canceled = read_slot.map(|_| Arc::new(AtomicBool::new(false)));
        let task_cancellation = canceled.clone();
        let busy = invoke.resolver.clone();
        let panic = invoke.resolver.clone();
        #[cfg(feature = "qa-instrumentation")]
        let queued = std::time::Instant::now();

        let submitted = self.lanes.lock().ok().and_then(|lanes| {
            lanes.as_ref().map(|lanes| {
                let accepted = lanes[lane].try_submit(Box::new(move || {
                    #[cfg(feature = "qa-instrumentation")]
                    let started = std::time::Instant::now();
                    let _transfer = transfer;
                    #[cfg(feature = "qa-instrumentation")]
                    crate::qa_trace::event(serde_json::json!({
                        "kind":"ipc_started", "command":command, "queue_us":queued.elapsed().as_micros()
                    }));
                    if task_cancellation.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                        invoke.resolver.reject(superseded());
                        return;
                    }
                    READ_CANCELLATION.with(|slot| slot.replace(task_cancellation));
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(invoke)));
                    READ_CANCELLATION.with(|slot| slot.replace(None));
                    if result.is_err() {
                        tracing::error!(%command, "IPC command panicked");
                        panic.reject(crate::AppError::Internal("Operation failed unexpectedly.".into()).to_ipc_string());
                    }
                    #[cfg(feature = "qa-instrumentation")]
                    crate::qa_trace::event(serde_json::json!({
                        "kind":"ipc_completed", "command":command, "work_us":started.elapsed().as_micros()
                    }));
                }));
                if accepted {
                    if let (Some(index), Some(canceled)) = (read_slot, canceled) {
                        let mut latest = self.latest_searches.lock().unwrap_or_else(|error| error.into_inner());
                        if let Some(previous) = latest[index].replace(canceled) {
                            previous.store(true, Ordering::Relaxed);
                        }
                    }
                }
                accepted
            })
        });

        if submitted != Some(true) {
            busy.reject(crate::AppError::RateLimited.to_ipc_string());
        }
    }

    pub(crate) fn drain(&self) {
        let workers = self
            .lanes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let mut searches = self
            .latest_searches
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for flag in searches.iter_mut().filter_map(Option::take) {
            flag.store(true, Ordering::Relaxed);
        }
        drop(searches);
        if let Some(workers) = workers {
            for worker in workers {
                worker.drain();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn queue_is_bounded_and_accepted_work_drains() {
        let worker = Worker::new("test-worker", 1).unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (observed_tx, observed_rx) = mpsc::channel();

        assert!(worker.try_submit(Box::new(move || {
            ready_tx.send(thread::current().id()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        })));
        assert_ne!(
            ready_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            thread::current().id()
        );
        assert!(worker.try_submit(Box::new(move || observed_tx.send(()).unwrap())));
        assert!(!worker.try_submit(Box::new(|| panic!("overflow must not execute"))));
        release_tx.send(()).unwrap();
        worker.drain();
        assert_eq!(observed_rx.try_recv(), Ok(()));
    }
}

fn command_lane(command: &str) -> usize {
    match command {
        "cmd_invoice_sale" | "cmd_list_customers" | "cmd_get_customer_detail" | "cmd_get_customer_workspace"
        | "cmd_get_entry_activity" | "cmd_get_maintenance_status" => 1,
        "cmd_list_payments" => 3,
        "cmd_list_sales_register" => 5,
        "cmd_list_transactions" => 6,
        "cmd_execute_data_cleanup" => 7,
        "cmd_analysis_section" | "cmd_get_analysis" | "cmd_get_analysis_overview" | "cmd_get_sales_trends" | "cmd_get_trial_balance"
        | "cmd_get_profit_and_loss" | "cmd_get_cash_flow"
        | "cmd_save_and_register_download" | "cmd_preview_data_cleanup"
        | "cmd_open_downloaded_file" | "cmd_show_downloaded_file_in_folder"
        | "cmd_copy_downloaded_file_to_clipboard" => 4,
        // Issuance uses the authenticated writer and export guard. It must
        // not queue behind a long-running snapshot or its inventory refresh.
        "cmd_generate_invoice_pdf" | "cmd_generate_linked_invoice_pdf" | "cmd_get_invoice_pdf" => 4,
        command if command.starts_with("cmd_export_") => 4,
        "cmd_create_backup"
        | "cmd_list_backups"
        | "cmd_list_pre_restores"
        | "cmd_validate_and_restore_backup"
        | "cmd_run_system_integrity_check"
        | "cmd_store_attachment_base64"
        | "cmd_get_cloud_storage_usage"
        | "cmd_connect_google_drive"
        | "cmd_save_and_test_r2"
        | "cmd_run_cloud_backup_now"
        | "cmd_discover_cloud_backups"
        | "cmd_restore_from_cloud"
        | "cmd_login_connect_google_drive"
        | "cmd_login_discover_cloud_backups"
        | "cmd_login_restore_from_cloud"
        | "cmd_retry_maintenance"
        | "cmd_clean_unnecessary_files"
        | "cmd_optimize_database"
        | "cmd_replace_backups_with_sanitized"
        | "cmd_run_maintenance_scheduler" => 2,
        _ => 0,
    }
}

#[test]
fn invoice_work_is_independent_of_backup_maintenance() {
    for cmd in ["cmd_generate_invoice_pdf", "cmd_generate_linked_invoice_pdf", "cmd_get_invoice_pdf"] {
        assert_ne!(command_lane(cmd), command_lane("cmd_create_backup"));
        assert_eq!(command_lane(cmd), command_lane("cmd_save_and_register_download"));
    }
}
