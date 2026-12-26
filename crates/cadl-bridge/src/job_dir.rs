//! Atomic NTFS-safe job-directory lifecycle, disposable working-copy isolation, and receipt checks.
//!
//! State transitions (single-owner mutex via exclusive `CREATE_NEW` transition gate, zero `unsafe`):
//! - `job.tmp.json` -> `job.ready.json`
//! - `job.ready.json` -> `job.claimed.json`   (worker claim)
//! - `job.ready.json` -> `job.cancelled.json` (caller cancellation — only if unclaimed)
//! - `receipt.tmp.json` -> `receipt.done.json` or `receipt.failed.json`

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::{BridgeError, HeadlessJobDto, JobReceiptDto, ReceiptStatus};

const MAX_PROTOCOL_JSON_BYTES: u64 = 16 * 1024 * 1024;
const LOCK_RETRY_BUDGET: Duration = Duration::from_millis(500);

const JOB_TMP: &str = "job.tmp.json";
const JOB_READY: &str = "job.ready.json";
const JOB_CLAIMED: &str = "job.claimed.json";
const JOB_CANCELLED: &str = "job.cancelled.json";
const TRANSITION_LOCK: &str = "job.transition.lock";
const RECEIPT_TMP: &str = "receipt.tmp.json";
const RECEIPT_DONE: &str = "receipt.done.json";
const RECEIPT_FAILED: &str = "receipt.failed.json";
const BOOTSTRAP_SCR: &str = "bootstrap.scr";

/// Handle to one isolated per-job directory under `workspace_root/<job_id>/`.
#[derive(Debug, Clone)]
pub struct JobDirectory {
    root: PathBuf,
}

struct TransitionGuard {
    lock_path: PathBuf,
}

impl Drop for TransitionGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

impl JobDirectory {
    /// Creates a brand-new isolated job directory, refusing to reuse a pre-existing directory
    /// so stale claims or receipts can never contaminate a new job.
    pub fn create_fresh(workspace_root: &Path, job_id: &str) -> Result<Self, BridgeError> {
        crate::protocol::validate_safe_segment(job_id, "job_id")?;
        fs::create_dir_all(workspace_root).map_err(|err| BridgeError::Io {
            path: workspace_root.display().to_string(),
            message: err.to_string(),
        })?;
        let root = workspace_root.join(job_id);
        if root.exists() {
            return Err(BridgeError::JobDirectoryExists {
                path: root.display().to_string(),
            });
        }
        fs::create_dir(&root).map_err(|err| BridgeError::Io {
            path: root.display().to_string(),
            message: err.to_string(),
        })?;
        Ok(Self { root })
    }

    /// Opens an existing job directory (used by workers or post-run auditors).
    #[must_use]
    pub fn open_existing(root: PathBuf) -> Self {
        Self { root }
    }

    /// Returns the absolute directory path for this job.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Returns the path of `bootstrap.scr`.
    #[must_use]
    pub fn bootstrap_script_path(&self) -> PathBuf {
        self.root.join(BOOTSTRAP_SCR)
    }

    /// Verifies that no AutoCAD lock file (`.dwl` / `.dwl2`) sits beside `source`, copies it
    /// into this isolated directory as `working_copy.<ext>`, and returns its SHA-256 hex digest.
    pub fn copy_disposable_input(
        &self,
        source: &Path,
        working_copy_file: &str,
    ) -> Result<String, BridgeError> {
        crate::protocol::validate_safe_segment(working_copy_file, "working_copy_file")?;
        let canonical_source = fs::canonicalize(source).map_err(|err| BridgeError::Io {
            path: source.display().to_string(),
            message: err.to_string(),
        })?;
        if !canonical_source.is_file() {
            return Err(BridgeError::Io {
                path: source.display().to_string(),
                message: "source drawing does not exist or is not a file".to_owned(),
            });
        }
        assert_not_locked_by_autocad(source)?;
        if canonical_source != source {
            assert_not_locked_by_autocad(&canonical_source)?;
        }

        let canonical_root = fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let dest = canonical_root.join(working_copy_file);
        if dest == canonical_source {
            return Err(BridgeError::InvalidField {
                detail: "working copy path must differ from original source drawing".to_owned(),
            });
        }

        let (_, src_sha) =
            cadl_ingest::copy_and_sha256(&canonical_source, &dest).map_err(|err| {
                BridgeError::Io {
                    path: dest.display().to_string(),
                    message: err.to_string(),
                }
            })?;

        // Re-hash written copy in streaming mode to confirm exact bit preservation.
        let copy_sha = cadl_ingest::sha256_file(&dest).map_err(|err| BridgeError::Io {
            path: dest.display().to_string(),
            message: err.to_string(),
        })?;
        if copy_sha != src_sha {
            return Err(BridgeError::HashMismatch {
                label: working_copy_file.to_owned(),
                expected: src_sha,
                actual: copy_sha,
            });
        }
        Ok(src_sha)
    }

    /// Atomically publishes `job.tmp.json` -> `job.ready.json`.
    pub fn stage_job(&self, job: &HeadlessJobDto) -> Result<PathBuf, BridgeError> {
        job.validate()?;
        let _guard = self.acquire_transition_lock()?;
        if self.root.join(JOB_READY).exists()
            || self.root.join(JOB_CLAIMED).exists()
            || self.root.join(JOB_CANCELLED).exists()
        {
            return Err(BridgeError::InvalidTransition {
                detail: "job already staged, claimed, or cancelled".to_owned(),
            });
        }
        let json = serde_json::to_vec_pretty(job).map_err(|err| BridgeError::Serialization {
            message: err.to_string(),
        })?;
        let tmp = self.root.join(JOB_TMP);
        let ready = self.root.join(JOB_READY);
        write_synced_bytes(&tmp, &json)?;
        fs::rename(&tmp, &ready).map_err(|err| BridgeError::Io {
            path: ready.display().to_string(),
            message: err.to_string(),
        })?;
        Ok(ready)
    }

    /// Atomically claims `job.ready.json` -> `job.claimed.json` and returns the job payload.
    pub fn claim_job(&self) -> Result<HeadlessJobDto, BridgeError> {
        let _guard = self.acquire_transition_lock()?;
        let ready = self.root.join(JOB_READY);
        let claimed = self.root.join(JOB_CLAIMED);
        if claimed.exists() {
            return Err(BridgeError::AlreadyClaimed {
                job_dir: self.root.display().to_string(),
            });
        }
        if self.root.join(JOB_CANCELLED).exists() {
            return Err(BridgeError::AlreadyCancelled {
                job_dir: self.root.display().to_string(),
            });
        }
        if !ready.exists() {
            return Err(BridgeError::InvalidTransition {
                detail: "job.ready.json is not present to claim".to_owned(),
            });
        }
        fs::rename(&ready, &claimed).map_err(|err| BridgeError::Io {
            path: claimed.display().to_string(),
            message: err.to_string(),
        })?;
        read_json(&claimed)
    }

    /// Atomically cancels an unclaimed `job.ready.json` -> `job.cancelled.json`.
    /// Fails with [`BridgeError::AlreadyClaimed`] if a worker already won the claim.
    pub fn cancel_unclaimed_job(&self) -> Result<(), BridgeError> {
        let _guard = self.acquire_transition_lock()?;
        let ready = self.root.join(JOB_READY);
        let cancelled = self.root.join(JOB_CANCELLED);
        if self.root.join(JOB_CLAIMED).exists() {
            return Err(BridgeError::AlreadyClaimed {
                job_dir: self.root.display().to_string(),
            });
        }
        if cancelled.exists() {
            return Err(BridgeError::AlreadyCancelled {
                job_dir: self.root.display().to_string(),
            });
        }
        if !ready.exists() {
            return Err(BridgeError::InvalidTransition {
                detail: "job.ready.json is not present to cancel".to_owned(),
            });
        }
        fs::rename(&ready, &cancelled).map_err(|err| BridgeError::Io {
            path: cancelled.display().to_string(),
            message: err.to_string(),
        })
    }

    /// Atomically writes `receipt.tmp.json` -> `receipt.done.json` or `receipt.failed.json`.
    /// Requires `job.claimed.json` to exist so unclaimed execution receipts are forbidden.
    pub fn write_receipt(&self, receipt: &JobReceiptDto) -> Result<PathBuf, BridgeError> {
        receipt.validate()?;
        let _guard = self.acquire_transition_lock()?;
        if !self.root.join(JOB_CLAIMED).exists() {
            return Err(BridgeError::InvalidTransition {
                detail: "refusing to record receipt without matching job.claimed.json".to_owned(),
            });
        }
        if self.root.join(RECEIPT_DONE).exists() || self.root.join(RECEIPT_FAILED).exists() {
            return Err(BridgeError::InvalidTransition {
                detail: "terminal receipt already exists for this job".to_owned(),
            });
        }
        let target_name = match receipt.status {
            ReceiptStatus::Done => RECEIPT_DONE,
            ReceiptStatus::Failed => RECEIPT_FAILED,
            ReceiptStatus::Cancelled => {
                return Err(BridgeError::InvalidTransition {
                    detail: "use cancel_unclaimed_job for cancelled state".to_owned(),
                });
            }
        };
        let json =
            serde_json::to_vec_pretty(receipt).map_err(|err| BridgeError::Serialization {
                message: err.to_string(),
            })?;
        let tmp = self.root.join(RECEIPT_TMP);
        let target = self.root.join(target_name);
        write_synced_bytes(&tmp, &json)?;
        fs::rename(&tmp, &target).map_err(|err| BridgeError::Io {
            path: target.display().to_string(),
            message: err.to_string(),
        })?;
        Ok(target)
    }

    /// Strictly verifies that `job.claimed.json` and a matching terminal receipt exist, and
    /// checks `job_id`, `host_clr`, `worker_dll_sha256`, `input_drawing_sha256`, and `output_sha256`.
    pub fn verify_receipt(&self, expected: &HeadlessJobDto) -> Result<JobReceiptDto, BridgeError> {
        if !self.root.join(JOB_CLAIMED).exists() {
            return Err(BridgeError::MissingClaim {
                job_dir: self.root.display().to_string(),
            });
        }
        let done_path = self.root.join(RECEIPT_DONE);
        let failed_path = self.root.join(RECEIPT_FAILED);
        let done_exists = done_path.exists();
        let failed_exists = failed_path.exists();
        if done_exists && failed_exists {
            return Err(BridgeError::InvalidTransition {
                detail: "both receipt.done.json and receipt.failed.json exist in job directory"
                    .to_owned(),
            });
        }
        let (receipt_path, expected_status) = if done_exists {
            (done_path, ReceiptStatus::Done)
        } else if failed_exists {
            (failed_path, ReceiptStatus::Failed)
        } else {
            return Err(BridgeError::MissingReceipt {
                job_dir: self.root.display().to_string(),
            });
        };

        let receipt: JobReceiptDto = read_json(&receipt_path)?;
        receipt.validate()?;
        if receipt.status != expected_status {
            return Err(BridgeError::InvalidTransition {
                detail: format!(
                    "receipt status {:?} mismatches filename status {:?}",
                    receipt.status, expected_status
                ),
            });
        }

        if receipt.job_id != expected.job_id {
            return Err(BridgeError::InvalidField {
                detail: format!(
                    "receipt job_id '{}' != expected '{}'",
                    receipt.job_id, expected.job_id
                ),
            });
        }
        if receipt.host_clr != expected.expected_host_clr {
            return Err(BridgeError::ClrMismatch {
                host: receipt.host_clr.clone(),
                worker: expected.expected_host_clr.clone(),
                detail: "receipt reported different host CLR than requested".to_owned(),
            });
        }
        if receipt.worker_dll_sha256 != expected.worker_dll_sha256 {
            return Err(BridgeError::HashMismatch {
                label: "worker_dll_sha256".to_owned(),
                expected: expected.worker_dll_sha256.clone(),
                actual: receipt.worker_dll_sha256,
            });
        }
        if receipt.input_drawing_sha256 != expected.input_drawing_sha256 {
            return Err(BridgeError::HashMismatch {
                label: "input_drawing_sha256".to_owned(),
                expected: expected.input_drawing_sha256.clone(),
                actual: receipt.input_drawing_sha256,
            });
        }
        if receipt.status == ReceiptStatus::Done {
            let out_name =
                receipt
                    .output_file_name
                    .as_deref()
                    .ok_or_else(|| BridgeError::InvalidField {
                        detail: "done receipt missing output_file_name".to_owned(),
                    })?;
            let expected_out_sha =
                receipt
                    .output_sha256
                    .as_deref()
                    .ok_or_else(|| BridgeError::InvalidField {
                        detail: "done receipt missing output_sha256".to_owned(),
                    })?;
            let out_path = self.root.join(out_name);
            let actual_out_sha =
                cadl_ingest::sha256_file(&out_path).map_err(|err| BridgeError::Io {
                    path: out_path.display().to_string(),
                    message: err.to_string(),
                })?;
            if actual_out_sha != expected_out_sha {
                return Err(BridgeError::HashMismatch {
                    label: out_name.to_owned(),
                    expected: expected_out_sha.to_owned(),
                    actual: actual_out_sha,
                });
            }
        }
        Ok(receipt)
    }

    fn acquire_transition_lock(&self) -> Result<TransitionGuard, BridgeError> {
        let lock_path = self.root.join(TRANSITION_LOCK);
        let deadline = Instant::now() + LOCK_RETRY_BUDGET;
        let mut backoff = Duration::from_millis(5);
        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(_) => return Ok(TransitionGuard { lock_path }),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    let now = Instant::now();
                    if now >= deadline {
                        return Err(BridgeError::TransitionContended {
                            path: lock_path.display().to_string(),
                            message: err.to_string(),
                        });
                    }
                    let sleep_for = backoff.min(deadline.saturating_duration_since(now));
                    thread::sleep(sleep_for);
                    backoff = (backoff * 2).min(Duration::from_millis(50));
                }
                Err(err) => {
                    return Err(BridgeError::TransitionContended {
                        path: lock_path.display().to_string(),
                        message: err.to_string(),
                    });
                }
            }
        }
    }
}

/// Checks whether AutoCAD `.dwl` or `.dwl2` lock files exist next to `drawing_path`.
pub fn assert_not_locked_by_autocad(drawing_path: &Path) -> Result<(), BridgeError> {
    let parent = drawing_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = drawing_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    for ext in ["dwl", "dwl2", "DWL", "DWL2"] {
        let candidate = parent.join(format!("{stem}.{ext}"));
        if candidate.exists() {
            return Err(BridgeError::DrawingLockedOrOpen {
                path: drawing_path.display().to_string(),
                lock_file: candidate.display().to_string(),
            });
        }
    }
    Ok(())
}

/// Writes bytes durably with `sync_all()`.
pub fn write_synced_bytes(path: &Path, bytes: &[u8]) -> Result<(), BridgeError> {
    let mut file = File::create(path).map_err(|err| BridgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    file.write_all(bytes).map_err(|err| BridgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })?;
    file.sync_all().map_err(|err| BridgeError::Io {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, BridgeError> {
    let text =
        cadl_ingest::read_to_string_limited(path, MAX_PROTOCOL_JSON_BYTES).map_err(|err| {
            BridgeError::Io {
                path: path.display().to_string(),
                message: err.to_string(),
            }
        })?;
    serde_json::from_str(&text).map_err(|err| BridgeError::InvalidJson {
        path: path.display().to_string(),
        message: err.to_string(),
    })
}
