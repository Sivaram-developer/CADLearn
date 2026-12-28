//! Isolated headless `accoreconsole.exe` supervisor with CLR checks, timeouts, and cleanup.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum accepted worker DLL size when hashing during runtime qualification: 64 MiB.
const MAX_WORKER_DLL_BYTES: u64 = 64 * 1024 * 1024;

struct ChildGuard {
    child: Option<Child>,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_and_wait_with_logs(
    cmd: &mut Command,
    stdout_path: &Path,
    stderr_path: &Path,
    timeout: Duration,
    job_id: &str,
    timeout_secs: u64,
    exe_label: &Path,
) -> Result<(), BridgeError> {
    let stdout_file = File::create(stdout_path).map_err(|err| BridgeError::Io {
        path: stdout_path.display().to_string(),
        message: err.to_string(),
    })?;
    let stderr_file = File::create(stderr_path).map_err(|err| BridgeError::Io {
        path: stderr_path.display().to_string(),
        message: err.to_string(),
    })?;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .map_err(|err| BridgeError::Io {
            path: exe_label.display().to_string(),
            message: err.to_string(),
        })?;
    let mut guard = ChildGuard { child: Some(child) };

    let deadline = Instant::now() + timeout;
    loop {
        let Some(ref mut proc_child) = guard.child else {
            return Ok(());
        };
        match proc_child.try_wait() {
            Ok(Some(status)) => {
                guard.child = None;
                if status.success() {
                    return Ok(());
                }
                return Err(BridgeError::ProcessFailed {
                    exit_code: status.code(),
                    message: format!(
                        "accoreconsole.exe exited with status {status} for job '{job_id}'"
                    ),
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    return Err(BridgeError::Timeout {
                        job_id: job_id.to_owned(),
                        timeout_secs,
                    });
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                return Err(BridgeError::Io {
                    path: exe_label.display().to_string(),
                    message: err.to_string(),
                });
            }
        }
    }
}

use cadl_trace::HostClrTarget;

use crate::clr::{
    assert_clr_compatible, detect_clr_from_runtimeconfig, resolve_host_runtimeconfig_path,
    sibling_runtimeconfig_path,
};
use crate::job_dir::{JobDirectory, write_synced_bytes};
use crate::{
    BRIDGE_JOB_SCHEMA_ID, BRIDGE_JOB_SCHEMA_VERSION, BRIDGE_QUALIFICATION_SCHEMA_ID,
    BRIDGE_QUALIFICATION_SCHEMA_VERSION, BridgeError, HeadlessJobDto, HeadlessOperation,
    JobReceiptDto, PlanCommandStepDto, RuntimeQualificationDto,
};

/// Request passed to [`AccoreSupervisor::run_job`].
#[derive(Debug, Clone)]
pub struct RunJobRequest {
    /// Unique single-segment job correlation ID.
    pub job_id: String,
    /// Original drawing path (copied to a disposable working copy; never edited directly).
    pub source_drawing: PathBuf,
    /// Isolated headless operation to perform.
    pub operation: HeadlessOperation,
    /// Single-segment output filename inside the job directory.
    pub output_file_name: String,
    /// Hard wall-clock timeout in seconds.
    pub timeout_secs: u64,
    /// Optional deterministic command steps (`ExecutePlanSteps`).
    pub steps: Vec<PlanCommandStepDto>,
}

/// Replaceable execution backend enabling offline unit/integration testing without AutoCAD.
pub trait JobExecutor {
    /// Executes the already-staged isolated job directory under `timeout`.
    fn execute(
        &self,
        job_dir: &JobDirectory,
        job: &HeadlessJobDto,
        timeout: Duration,
    ) -> Result<(), BridgeError>;
}

/// Real `accoreconsole.exe` process executor with strict timeout and orphan cleanup.
#[derive(Debug, Clone)]
pub struct ProcessAccoreExecutor {
    /// Path to `accoreconsole.exe`.
    pub accore_executable: PathBuf,
}

impl JobExecutor for ProcessAccoreExecutor {
    fn execute(
        &self,
        job_dir: &JobDirectory,
        job: &HeadlessJobDto,
        timeout: Duration,
    ) -> Result<(), BridgeError> {
        let working_copy = job_dir.path().join(&job.working_copy_file);
        let script_path = job_dir.bootstrap_script_path();
        let isolate_dir = job_dir.path().join("isolate");
        fs::create_dir_all(&isolate_dir).map_err(|err| BridgeError::Io {
            path: isolate_dir.display().to_string(),
            message: err.to_string(),
        })?;

        let mut cmd = Command::new(&self.accore_executable);
        cmd.current_dir(job_dir.path())
            .arg("/i")
            .arg(&working_copy)
            .arg("/s")
            .arg(&script_path)
            .arg("/l")
            .arg("en-US")
            .arg("/isolate")
            .arg(format!("CADL_{}", job.job_id))
            .arg(&isolate_dir)
            .env("CADL_JOB_DIR", job_dir.path());
        let res = spawn_and_wait_with_logs(
            &mut cmd,
            &job_dir.path().join("stdout.log"),
            &job_dir.path().join("stderr.log"),
            timeout,
            &job.job_id,
            job.timeout_secs,
            &self.accore_executable,
        );
        if matches!(res, Err(BridgeError::Timeout { .. })) {
            // ChildGuard has already killed and reaped the worker process, so any held lock is stale.
            let _ = fs::remove_file(job_dir.path().join("job.transition.lock"));
        }
        res
    }
}

/// Qualified configuration for supervising isolated `accoreconsole.exe` jobs.
#[derive(Debug, Clone)]
pub struct AccoreSupervisor {
    workspace_root: PathBuf,
    qualification: RuntimeQualificationDto,
}

impl AccoreSupervisor {
    /// Inspects `accoreconsole.exe` and `Cadl.Autocad.Core.dll` `.runtimeconfig.json` files and
    /// computes the worker DLL SHA-256 without launching AutoCAD.
    pub fn qualify_runtime(
        accore_executable: &Path,
        worker_dll_path: &Path,
    ) -> Result<RuntimeQualificationDto, BridgeError> {
        if !accore_executable.is_file() {
            return Ok(RuntimeQualificationDto {
                schema: BRIDGE_QUALIFICATION_SCHEMA_ID.to_owned(),
                schema_version: BRIDGE_QUALIFICATION_SCHEMA_VERSION.to_owned(),
                accore_executable: accore_executable.display().to_string(),
                host_clr: HostClrTarget::Unknown,
                worker_dll_path: worker_dll_path.display().to_string(),
                worker_clr: HostClrTarget::Unknown,
                worker_dll_sha256: String::new(),
                qualified: false,
                reason: Some("accoreconsole.exe not found at configured path".to_owned()),
            });
        }
        if !worker_dll_path.is_file() {
            return Ok(RuntimeQualificationDto {
                schema: BRIDGE_QUALIFICATION_SCHEMA_ID.to_owned(),
                schema_version: BRIDGE_QUALIFICATION_SCHEMA_VERSION.to_owned(),
                accore_executable: accore_executable.display().to_string(),
                host_clr: HostClrTarget::Unknown,
                worker_dll_path: worker_dll_path.display().to_string(),
                worker_clr: HostClrTarget::Unknown,
                worker_dll_sha256: String::new(),
                qualified: false,
                reason: Some("Cadl.Autocad.Core.dll not found at configured path".to_owned()),
            });
        }

        let host_rc = resolve_host_runtimeconfig_path(accore_executable);
        let worker_rc = sibling_runtimeconfig_path(worker_dll_path);
        let host_clr = detect_clr_from_runtimeconfig(&host_rc)?;
        let worker_clr = detect_clr_from_runtimeconfig(&worker_rc)?;
        let dll_bytes = cadl_ingest::read_bytes_limited(worker_dll_path, MAX_WORKER_DLL_BYTES)
            .map_err(|err| BridgeError::Io {
                path: worker_dll_path.display().to_string(),
                message: err.to_string(),
            })?;
        let worker_dll_sha256 = cadl_ingest::sha256_hex(&dll_bytes);

        let abs_worker = std::path::absolute(worker_dll_path).map_err(|err| BridgeError::Io {
            path: worker_dll_path.display().to_string(),
            message: err.to_string(),
        })?;
        let abs_accore = std::path::absolute(accore_executable).map_err(|err| BridgeError::Io {
            path: accore_executable.display().to_string(),
            message: err.to_string(),
        })?;
        let (qualified, reason) = match assert_clr_compatible(&host_clr, &worker_clr) {
            Ok(()) => (true, None),
            Err(err) => (false, Some(err.to_string())),
        };

        Ok(RuntimeQualificationDto {
            schema: BRIDGE_QUALIFICATION_SCHEMA_ID.to_owned(),
            schema_version: BRIDGE_QUALIFICATION_SCHEMA_VERSION.to_owned(),
            accore_executable: abs_accore.display().to_string(),
            host_clr,
            worker_dll_path: abs_worker.display().to_string(),
            worker_clr,
            worker_dll_sha256,
            qualified,
            reason,
        })
    }

    /// Creates a supervisor only from a passing [`RuntimeQualificationDto`].
    pub fn from_qualification(
        workspace_root: PathBuf,
        qualification: RuntimeQualificationDto,
    ) -> Result<Self, BridgeError> {
        if !qualification.qualified {
            return Err(BridgeError::ClrMismatch {
                host: qualification.host_clr,
                worker: qualification.worker_clr,
                detail: qualification
                    .reason
                    .unwrap_or_else(|| "runtime qualification failed".to_owned()),
            });
        }
        assert_clr_compatible(&qualification.host_clr, &qualification.worker_clr)?;
        Ok(Self {
            workspace_root,
            qualification,
        })
    }

    /// Stages a disposable working copy + `job.ready.json` + `bootstrap.scr`, runs `executor`,
    /// and strictly verifies the atomic claim and terminal receipt.
    pub fn run_job(
        &self,
        req: &RunJobRequest,
        executor: &dyn JobExecutor,
    ) -> Result<(JobDirectory, JobReceiptDto), BridgeError> {
        let ext = req
            .source_drawing
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("dwg");
        let working_copy_file = format!("working_copy.{ext}");
        let job_dir = JobDirectory::create_fresh(&self.workspace_root, &req.job_id)?;
        let input_sha = job_dir.copy_disposable_input(&req.source_drawing, &working_copy_file)?;

        let job = HeadlessJobDto {
            schema: BRIDGE_JOB_SCHEMA_ID.to_owned(),
            schema_version: BRIDGE_JOB_SCHEMA_VERSION.to_owned(),
            job_id: req.job_id.clone(),
            operation: req.operation,
            expected_host_clr: self.qualification.host_clr.clone(),
            worker_dll_path: self.qualification.worker_dll_path.clone(),
            worker_dll_sha256: self.qualification.worker_dll_sha256.clone(),
            working_copy_file,
            input_drawing_sha256: input_sha,
            output_file_name: req.output_file_name.clone(),
            timeout_secs: req.timeout_secs,
            steps: req.steps.clone(),
        };
        job_dir.stage_job(&job)?;

        let script = try_generate_bootstrap_script(&self.qualification.worker_dll_path)?;
        write_synced_bytes(&job_dir.bootstrap_script_path(), script.as_bytes())?;

        executor.execute(&job_dir, &job, Duration::from_secs(req.timeout_secs))?;
        let receipt = job_dir.verify_receipt(&job)?;
        Ok((job_dir, receipt))
    }
}

/// Validates `worker_dll_path` and generates a deterministic AutoCAD Core Console bootstrap script.
pub fn try_generate_bootstrap_script(worker_dll_path: &str) -> Result<String, BridgeError> {
    crate::protocol::validate_worker_dll_path(worker_dll_path)?;
    let escaped = worker_dll_path.replace('\\', "/").replace('"', "\\\"");
    let mut s = String::new();
    let _ = writeln!(s, "(command \"_.NETLOAD\" \"{escaped}\")");
    let _ = writeln!(s, "CADL_RUN_JOB");
    let _ = writeln!(s, "_.QUIT");
    let _ = writeln!(s, "_Y");
    Ok(s)
}

/// Generates a minimal deterministic AutoCAD Core Console bootstrap script.
///
/// # Panics
/// Panics if `worker_dll_path` is empty or contains control characters (prefer
/// [`try_generate_bootstrap_script`] when handling untrusted input).
#[must_use]
pub fn generate_bootstrap_script(worker_dll_path: &str) -> String {
    match try_generate_bootstrap_script(worker_dll_path) {
        Ok(script) => script,
        Err(err) => panic!("{err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::spawn_and_wait_with_logs;
    use std::env;
    use std::fs;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn redirects_stdout_and_stderr_logs_and_kills_on_timeout() {
        let dir = env::temp_dir().join(format!("cadl_bridge_logs_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        let stdout_path = dir.join("stdout.log");
        let stderr_path = dir.join("stderr.log");

        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("cmd.exe");
            c.args(["/C", "echo hello_out & echo hello_err 1>&2"]);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", "echo hello_out; echo hello_err 1>&2"]);
            c
        };

        spawn_and_wait_with_logs(
            &mut cmd,
            &stdout_path,
            &stderr_path,
            Duration::from_secs(5),
            "log_ok",
            5,
            std::path::Path::new("shell"),
        )
        .expect("echo succeeds");
        assert!(
            fs::read_to_string(&stdout_path)
                .expect("read stdout")
                .contains("hello_out")
        );
        assert!(
            fs::read_to_string(&stderr_path)
                .expect("read stderr")
                .contains("hello_err")
        );

        #[cfg(windows)]
        let mut slow = {
            let mut c = Command::new("cmd.exe");
            c.args(["/C", "ping -n 6 127.0.0.1 >nul 2>&1"]);
            c
        };
        #[cfg(not(windows))]
        let mut slow = {
            let mut c = Command::new("sh");
            c.args(["-c", "sleep 5"]);
            c
        };

        let err = spawn_and_wait_with_logs(
            &mut slow,
            &stdout_path,
            &stderr_path,
            Duration::from_millis(100),
            "log_timeout",
            1,
            std::path::Path::new("shell"),
        )
        .expect_err("slow child times out");
        assert_eq!(err.code(), "BRIDGE_TIMEOUT");
        let _ = fs::remove_dir_all(&dir);
    }
}
