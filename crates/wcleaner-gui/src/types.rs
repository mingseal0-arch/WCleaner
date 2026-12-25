// Shared GUI types: tabs, filters, worker events, scan state.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveTab {
    Overview,
    Cleaner,
    Duplicates,
    LargeFiles,
    EmptyFolders,
    Uninstall,
    Disk,
    Migration,
    Registry,
    Tweaks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CleanerFilter {
    DefaultClean,
    CustomSelect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DupFilter {
    All,
    SameContent,
    SameName,
    Numbered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UninstallFilter {
    All,
    Apps,
    Updates,
}

/// Leftover items found after uninstalling, awaiting cleanup confirmation.
#[derive(Debug, Clone)]
pub(crate) struct ResidualScan {
    pub(crate) items: Vec<ResidualCleanupItem>,
    /// Indices into `items` that are checked for cleanup.
    pub(crate) selected: HashSet<usize>,
}

/// Orphan leftovers from the system-wide scan, awaiting confirmation.
#[derive(Debug, Clone)]
pub(crate) struct OrphanScanState {
    pub(crate) items: Vec<OrphanItem>,
    /// Indices into `items` that are checked for cleanup.
    pub(crate) selected: HashSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RegFilter {
    All,
    Orphaned,
    StartupUninstall,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TweakFilter {
    All,
    Open,
    Applied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TweakSubTab {
    Rules,
    Startup,
    ContextMenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderPickTarget {
    Duplicates,
    AiProject,
    DiskAnalyze,
    MigrationSource,
    MigrationTarget,
}

pub(crate) enum NetWorkerEvent {
    Diagnosed(Vec<wcleaner_core::tweaks::NetworkCheckItem>),
    Repaired {
        summary: wcleaner_core::tweaks::NetworkRepairSummary,
        checks: Vec<wcleaner_core::tweaks::NetworkCheckItem>,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum PendingElevatedTask {
    Residuals(Vec<ResidualCleanupItem>),
    Orphans(Vec<OrphanItem>),
    Registry(Vec<RegIssue>),
    RescanCleaner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone)]
pub(crate) enum ConfirmAction {
    DeleteDuplicates(Vec<PathBuf>, u64),
    DeleteAiCache(Vec<AiCacheItem>, u64),
    CloseLockingApps {
        apps: Vec<LockingApp>,
        scans: Vec<ScanResult>,
    },
    ElevateForClean(usize),
    CleanRegistry(Vec<RegIssue>),
    Uninstall(Vec<InstalledApp>),
    CloseUninstallProcesses {
        apps: Vec<InstalledApp>,
        processes: Vec<UninstallProcess>,
    },
}

pub(crate) enum WorkerEvent {
    LoadedEntries {
        detected: Vec<CleanerEntry>,
        total_parsed: usize,
    },
    ScanFinished(Vec<ScanResult>),
    CleanFinished {
        freed_bytes: u64,
        deleted_items: usize,
        skipped_files: usize,
        permission_denied_files: usize,
        skipped_entries: Vec<(String, usize)>,
        closed_apps: usize,
        sys_cleaner_ran: bool,
        /// Items moved into the same-volume quarantine (Quarantine mode).
        quarantined_files: usize,
        quarantined_bytes: u64,
        /// Files refused by the system-path admission policy.
        protected_files: usize,
    },
    /// A quarantine batch was restored to the original paths.
    QuarantineRestored {
        restored: usize,
        failed: usize,
    },
    /// Quarantine batch(es) were permanently deleted.
    QuarantinePurged {
        batches: usize,
        freed_bytes: u64,
    },
    DuplicatesScanned(Vec<DuplicateGroup>),
    DuplicatesDeleted {
        summary: DeleteSummary,
        deleted_paths: Vec<PathBuf>,
        mode: DeleteMode,
    },
    AiCacheScanned(Vec<AiCacheItem>),
    AppsLoaded(Vec<InstalledApp>),
    /// Emitted when the launched uninstallers all exit: `apps` is the refreshed
    /// installed list (empty when the scan was triggered manually), `residuals`
    /// are the leftover items found for the uninstalled apps.
    UninstallWatched {
        apps: Vec<InstalledApp>,
        residuals: Vec<ResidualCleanupItem>,
    },
    UninstallProcessesDetected {
        apps: Vec<InstalledApp>,
        processes: Vec<UninstallProcess>,
    },
    UninstallProcessesClosed {
        apps: Vec<InstalledApp>,
        failed: Vec<String>,
        remaining: Vec<UninstallProcess>,
    },
    ResidualsCleaned {
        cleaned: usize,
        failed: usize,
        errors: Vec<String>,
        needs_elevation: bool,
        failed_items: Vec<ResidualCleanupItem>,
    },
    OrphansScanned(Vec<OrphanItem>),
    OrphansCleaned(OrphanCleanSummary),
    AiCacheCleaned {
        summary: DeleteSummary,
        cleaned_ids: Vec<String>,
        mode: DeleteMode,
    },
    TweaksChecked {
        states: Vec<(String, TweakState)>,
        silent: bool,
    },
    TweaksActionDone {
        applied: usize,
        reset: usize,
        failed: usize,
        needs_explorer: bool,
        needs_reboot: bool,
    },
    RegistryScanned(Vec<RegIssue>),
    RegistryCleaned {
        summary: RegCleanSummary,
        cleaned_ids: Vec<String>,
    },
    DiskAnalyzed(Option<DiskNode>),
    DirectScanDone(Vec<wcleaner_core::direct_cleaner::DirectCleanItem>),
    DirectCleanDone(wcleaner_core::direct_cleaner::DirectCleanSummary),
    MigrationRestored {
        id: String,
        result: Result<(), String>,
    },
    MigrationPrechecked(wcleaner_core::migration::PrecheckReport),
    MigrationExecuted(Result<wcleaner_core::migration::MigrationRecord, String>),
    LargeFilesScanned(Vec<wcleaner_core::large_files::LargeFileEntry>),
    EmptyFoldersScanned(Vec<PathBuf>),
}
