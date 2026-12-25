// Background task spawning and worker-event polling.

use super::*;

impl WCleanerApp {
    pub(crate) fn cancel_current_task(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.clean_stage.store(0, Ordering::Relaxed);
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        self.progress_complete_tab = None;
        self.progress_complete_hint = None;
        self.hero_status = None;
        self.hero_status_hint = None;
        self.rx = None;
        self.busy = false;
        let s = strings(self.settings.language);
        self.toast = Some((s.status_task_cancelled.to_string(), ToastKind::Info));
    }

    pub(crate) fn pick_folder_sync(&mut self, target: FolderPickTarget) {
        let s = strings(self.settings.language);
        let title = match target {
            FolderPickTarget::Duplicates => s.pick_title_dups,
            FolderPickTarget::AiProject => s.pick_title_ai,
            FolderPickTarget::DiskAnalyze => s.pick_title_disk,
            FolderPickTarget::MigrationSource => "选择要迁移的源目录",
            FolderPickTarget::MigrationTarget => "选择迁移目标根目录",
        }
        .to_string();

        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.folder_rx = Some((target, rx));
        std::thread::spawn(move || {
            let picked = pick_folder_windows_sta(&title);
            let _ = tx.send(picked);
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_load_entries(&mut self) {
        self.busy = true;
        self.scan_results.clear();

        let settings = self.settings.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if settings.enable_winapp_cn {
                if let Some(p) = resolve_data_file("winapp_cn.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                } else {
                    raw.extend(Winapp2Parser::parse(
                        EMBEDDED_WINAPP_CN_INI,
                        "winapp_cn.ini",
                    ));
                }
            }
            if settings.enable_winapp2 {
                if let Some(p) = resolve_data_file("Winapp2.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                } else {
                    raw.extend(Winapp2Parser::parse(EMBEDDED_WINAPP2_INI, "Winapp2.ini"));
                }
            }
            if let Some(custom) = &settings.custom_database_path {
                let p = PathBuf::from(custom);
                if p.exists() {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                }
            }
            let cdir = custom_rules_dir();
            if cdir.is_dir() {
                if let Ok(rd) = std::fs::read_dir(cdir) {
                    for item in rd.flatten() {
                        let p = item.path();
                        if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                            if let Ok(list) = Winapp2Parser::parse_file(&p) {
                                raw.extend(list);
                            }
                        }
                    }
                }
            }

            let total_parsed = raw.len();
            let detector = DetectionService::new();
            let detected: Vec<CleanerEntry> = detector.filter_installed(raw);

            let _ = tx.send(WorkerEvent::LoadedEntries {
                detected,
                total_parsed,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_scan(&mut self) {
        let mut picked: Vec<CleanerEntry> = self
            .entries
            .iter()
            .filter(|e| self.selected_entries.contains(&e.name))
            .cloned()
            .collect();

        if picked.is_empty() {
            picked = self
                .entries
                .iter()
                .filter(|e| e.warning.is_none())
                .cloned()
                .collect();
            for e in &picked {
                self.selected_entries.insert(e.name.clone());
            }
        }

        if picked.is_empty() {
            let msg = strings(self.settings.language)
                .status_nothing_selected
                .to_string();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }

        self.busy = true;
        self.scan_results.clear();
        self.scan_selected_files.clear();
        self.expanded_scan_entry = None;
        self.toast = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let exclusions = self.settings.parsed_exclusions();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total
            .store(picked.len() as u64, Ordering::Relaxed);
        let progress_done = self.progress_done.clone();

        std::thread::spawn(move || {
            let svc = CleaningService::new(exclusions);
            let mut results = svc.scan_entries_with_progress(&picked, &cancel, &progress_done);
            results.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
            let _ = tx.send(WorkerEvent::ScanFinished(results));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_clean(&mut self) {
        if self.scan_results.is_empty() {
            self.start_scan();
            return;
        }
        // Only clean files that remain checked in scan_selected_files
        let scans: Vec<ScanResult> = self
            .scan_results
            .iter()
            .filter_map(|r| {
                let files: Vec<_> = r
                    .files
                    .iter()
                    .filter(|f| self.scan_selected_files.contains(&f.path))
                    .cloned()
                    .collect();
                if files.is_empty() && r.reg_keys.is_empty() {
                    return None;
                }
                let total_bytes = files.iter().map(|f| f.size).sum();
                Some(ScanResult {
                    entry_name: r.entry_name.clone(),
                    files,
                    reg_keys: r.reg_keys.clone(),
                    total_bytes,
                    remove_self_paths: r.remove_self_paths.clone(),
                    depth_truncated_dirs: r.depth_truncated_dirs,
                })
            })
            .collect();

        if scans.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }

        // Detect running apps that lock targeted caches (Chrome, Edge, WeChat, etc.)
        let locking = detect_running_locking_apps(&scans);
        if !locking.is_empty() {
            self.confirm_modal = Some(ConfirmAction::CloseLockingApps {
                apps: locking,
                scans,
            });
            return;
        }

        self.start_clean_with_scans(scans, None);
    }

    pub(crate) fn start_clean_with_scans(
        &mut self,
        scans: Vec<ScanResult>,
        apps_to_close: Option<Vec<LockingApp>>,
    ) {
        self.busy = true;
        self.clean_stage.store(1, Ordering::Relaxed);
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let exclusions = self.settings.parsed_exclusions();
        let mode = self.settings.clean_mode;
        let cancel = self.cancel_flag.clone();
        let stage = self.clean_stage.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(
            scans
                .iter()
                .map(|s| s.files.len() + s.reg_keys.len())
                .sum::<usize>() as u64,
            Ordering::Relaxed,
        );
        let progress_done = self.progress_done.clone();

        std::thread::spawn(move || {
            let closed_apps = if let Some(apps) = apps_to_close {
                close_locking_apps(&apps)
            } else {
                0
            };
            let svc = CleaningService::new(exclusions);
            let cleaned = svc.clean_scan_results_with_mode(&scans, &cancel, &progress_done, mode);
            let freed_bytes = cleaned.iter().map(|c| c.freed_bytes).sum();
            let deleted_items = cleaned
                .iter()
                .map(|c| c.deleted_files + c.deleted_reg_keys)
                .sum();
            let quarantined_files = cleaned.iter().map(|c| c.quarantined_files).sum();
            let quarantined_bytes = cleaned.iter().map(|c| c.quarantined_bytes).sum();
            let protected_files = cleaned.iter().map(|c| c.protected_files).sum();
            let skipped_files = cleaned.iter().map(|c| c.skipped_files).sum();
            let permission_denied_files = cleaned.iter().map(|c| c.permission_denied_files).sum();
            let mut skipped_entries: Vec<(String, usize)> = cleaned
                .iter()
                .filter(|c| c.skipped_files > 0)
                .map(|c| (c.entry_name.clone(), c.skipped_files))
                .collect();
            skipped_entries.sort_by(|a, b| b.1.cmp(&a.1));

            // Phase 2: Automatically invoke Windows Disk Cleanup (cleanmgr) and monitor until done/cancelled
            let mut sys_cleaner_ran = false;
            if !cancel.load(Ordering::Relaxed) {
                stage.store(2, Ordering::Relaxed);
                ctx.request_repaint();
                sys_cleaner_ran = run_and_monitor_windows_disk_cleanup(&cancel);
            }
            stage.store(0, Ordering::Relaxed);

            let _ = tx.send(WorkerEvent::CleanFinished {
                freed_bytes,
                deleted_items,
                skipped_files,
                permission_denied_files,
                skipped_entries,
                closed_apps,
                sys_cleaner_ran,
                quarantined_files,
                quarantined_bytes,
                protected_files,
            });
            ctx.request_repaint();
        });
    }

    /// Opens the quarantine manager modal with a freshly loaded batch list.
    pub(crate) fn open_quarantine_manager(&mut self) {
        self.quarantine_batches = wcleaner_core::quarantine::list_batches();
        self.quarantine_modal_open = true;
    }

    /// Restores a quarantine batch on a worker thread; the result arrives as
    /// [`WorkerEvent::QuarantineRestored`].
    pub(crate) fn start_restore_batch(&mut self, batch_id: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let outcome = wcleaner_core::quarantine::restore_batch(&batch_id);
            let _ = tx.send(WorkerEvent::QuarantineRestored {
                restored: outcome.restored,
                failed: outcome.failed.len() + outcome.conflicts.len(),
            });
            ctx.request_repaint();
        });
    }

    /// Permanently deletes one quarantine batch on a worker thread. Callers
    /// must have asked the user for confirmation first.
    pub(crate) fn start_purge_batch(&mut self, batch_id: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let outcome = wcleaner_core::quarantine::purge_batch(&batch_id);
            let _ = tx.send(WorkerEvent::QuarantinePurged {
                batches: if outcome.purged > 0 { 1 } else { 0 },
                freed_bytes: outcome.purged_bytes,
            });
            ctx.request_repaint();
        });
    }

    /// Permanently deletes every quarantine batch on a worker thread.
    pub(crate) fn start_purge_all(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let batches = wcleaner_core::quarantine::list_batches().len();
            let outcome = wcleaner_core::quarantine::purge_all();
            let _ = tx.send(WorkerEvent::QuarantinePurged {
                batches,
                freed_bytes: outcome.purged_bytes,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_scan_duplicates(&mut self) {
        if self.dup_options.roots.is_empty() {
            let s = strings(self.settings.language);
            self.toast = Some((s.dup_need_folder.to_string(), ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.toast = None;
        if self
            .hero_status
            .as_ref()
            .is_some_and(|(t, _, _)| *t == ActiveTab::Cleaner)
        {
            self.hero_status = None;
            self.hero_status_hint = None;
        }
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        self.progress_complete_tab = None;
        self.progress_complete_hint = None;
        self.dup_groups.clear();
        self.dup_selected.clear();
        self.expanded_dup_group = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let opts = self.dup_options.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let groups = scan_duplicates(&opts, &cancel);
            let _ = tx.send(WorkerEvent::DuplicatesScanned(groups));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_delete_duplicates(&mut self, paths: Vec<PathBuf>, mode: DeleteMode) {
        if paths.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = delete_paths(&paths, mode);
            let failed_set: HashSet<String> = summary
                .failed_paths
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let deleted_paths: Vec<PathBuf> = paths
                .into_iter()
                .filter(|p| !failed_set.contains(&p.to_string_lossy().to_ascii_lowercase()))
                .collect();
            let _ = tx.send(WorkerEvent::DuplicatesDeleted {
                summary,
                deleted_paths,
                mode,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_scan_ai_cache(&mut self) {
        self.busy = true;
        self.toast = None;
        self.ai_items.clear();
        self.ai_selected.clear();
        self.expanded_ai_group = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let roots = self.ai_project_roots.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let items = scan_ai_and_build_caches(&roots, &cancel);
            let _ = tx.send(WorkerEvent::AiCacheScanned(items));
            ctx.request_repaint();
        });
    }

    pub(crate) fn load_installed_apps(&mut self) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let apps = list_installed_apps();
            let _ = tx.send(WorkerEvent::AppsLoaded(apps));
            ctx.request_repaint();
        });
    }

    pub(crate) fn launch_uninstallers(&mut self, apps: &[InstalledApp]) {
        let s = strings(self.settings.language);
        let mut launched = 0usize;
        let mut failed: Vec<String> = Vec::new();
        let mut children: Vec<std::process::Child> = Vec::new();
        let mut launched_apps: Vec<InstalledApp> = Vec::new();
        for app in apps {
            match launch_uninstaller(app) {
                Ok(child) => {
                    launched += 1;
                    launched_apps.push(app.clone());
                    children.push(child);
                }
                Err(e) => failed.push(format!("{}: {}", app.name, e)),
            }
        }
        if failed.is_empty() {
            let en = matches!(self.settings.language, Lang::EnUs);
            self.toast = Some((
                if en {
                    format!(
                        "Launched {launched} uninstaller(s); watching for exit to scan leftover directories, caches & registry…"
                    )
                } else {
                    format!(
                        "已启动 {launched} 个卸载程序，正在后台监听卸载完成，结束后将自动检测安装目录、缓存与注册表残留…"
                    )
                },
                ToastKind::Info,
            ));
        } else {
            self.toast = Some((
                fill(
                    s.uninstall_launch_failed,
                    &[&failed.len().to_string(), &failed.join("; ")],
                ),
                ToastKind::Warning,
            ));
        }
        for app in apps {
            self.uninstall_selected.remove(&app.id);
        }

        // Watch the uninstallers: once they all exit, refresh the installed
        // apps list and scan the uninstalled apps for leftovers (install dir,
        // cache folders, registry keys).
        if !children.is_empty() {
            let watched: Vec<InstalledApp> = launched_apps;
            let (tx, rx) = mpsc::channel();
            let ctx = self.egui_ctx.clone();
            self.uninstall_watch_rx = Some(rx);
            std::thread::spawn(move || {
                for mut child in children {
                    let _ = child.wait();
                }
                let processes = detect_uninstall_processes(&watched);
                if !processes.is_empty() {
                    let _ = tx.send(WorkerEvent::UninstallProcessesDetected {
                        apps: watched.clone(),
                        processes,
                    });
                    ctx.request_repaint();
                    return;
                }
                let refreshed = list_installed_apps();
                let still_present: HashSet<String> =
                    refreshed.iter().map(|a| a.id.clone()).collect();
                let mut residuals: Vec<ResidualCleanupItem> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                for app in &watched {
                    // Still registered => the uninstaller was cancelled or
                    // failed; leave that app's files alone.
                    if still_present.contains(&app.id) {
                        continue;
                    }
                    collect_residuals(app, &mut residuals, &mut seen);
                }
                let _ = tx.send(WorkerEvent::UninstallWatched {
                    apps: refreshed,
                    residuals,
                });
                ctx.request_repaint();
            });
        }
    }

    /// Scans the given (user-selected) apps for leftovers on demand, from the
    /// uninstall toolbar. Uses the same residual modal flow as the automatic
    /// post-uninstall scan.
    pub(crate) fn scan_residuals_for(&mut self, apps: Vec<InstalledApp>) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.uninstall_watch_rx = Some(rx);
        std::thread::spawn(move || {
            let mut residuals: Vec<ResidualCleanupItem> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for app in &apps {
                collect_residuals(app, &mut residuals, &mut seen);
            }
            let _ = tx.send(WorkerEvent::UninstallWatched {
                apps: Vec::new(),
                residuals,
            });
            ctx.request_repaint();
        });
    }

    /// Deletes the checked leftovers from the residual modal.
    pub(crate) fn start_clean_residuals(&mut self) {
        let scan = match self.residual_scan.take() {
            Some(s) => s,
            None => return,
        };
        let ResidualScan { items, selected } = scan;
        let picked: Vec<ResidualCleanupItem> = items
            .into_iter()
            .enumerate()
            .filter(|(i, _)| selected.contains(i))
            .map(|(_, item)| item)
            .collect();
        self.start_clean_residuals_items(picked);
    }

    pub(crate) fn start_clean_residuals_items(&mut self, picked: Vec<ResidualCleanupItem>) {
        if picked.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let mut items = picked;
            let summary = clean_residuals(&mut items);
            let failed_items: Vec<ResidualCleanupItem> =
                items.into_iter().filter(|i| !i.ok).collect();
            let _ = tx.send(WorkerEvent::ResidualsCleaned {
                cleaned: summary.cleaned,
                failed: summary.failed,
                errors: summary.errors,
                needs_elevation: summary.needs_elevation,
                failed_items,
            });
            ctx.request_repaint();
        });
    }

    /// Runs the system-wide orphan scan (stale uninstall entries + orphan
    /// program folders) on a worker thread.
    pub(crate) fn start_orphan_scan(&mut self) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let items = scan_orphans();
            let _ = tx.send(WorkerEvent::OrphansScanned(items));
            ctx.request_repaint();
        });
    }

    /// Deletes the checked orphan leftovers from the orphan modal.
    pub(crate) fn start_clean_orphans(&mut self) {
        let scan = match self.orphan_scan.take() {
            Some(s) => s,
            None => return,
        };
        let OrphanScanState { items, selected } = scan;
        let picked: Vec<OrphanItem> = items
            .into_iter()
            .enumerate()
            .filter(|(i, _)| selected.contains(i))
            .map(|(_, item)| item)
            .collect();
        self.start_clean_orphans_items(picked);
    }

    pub(crate) fn start_clean_orphans_items(&mut self, picked: Vec<OrphanItem>) {
        if picked.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let summary = clean_orphans(&picked);
            let _ = tx.send(WorkerEvent::OrphansCleaned(summary));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_clean_ai_cache(&mut self, items: Vec<AiCacheItem>, mode: DeleteMode) {
        if items.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_ai_cache_items(&items, mode);
            let failed_set: HashSet<String> = summary
                .failed_paths
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let cleaned_ids: Vec<String> = items
                .iter()
                .filter(|i| !failed_set.contains(&i.path.to_string_lossy().to_ascii_lowercase()))
                .map(|i| i.id.clone())
                .collect();
            let _ = tx.send(WorkerEvent::AiCacheCleaned {
                summary,
                cleaned_ids,
                mode,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_check_tweaks(&mut self, silent: bool) {
        self.busy = true;
        if !silent {
            self.toast = None;
        }
        let rules: Vec<_> = self
            .tweak_db
            .rules
            .iter()
            .filter(|r| r.applies_to_current_os())
            .cloned()
            .collect();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let states: Vec<(String, TweakState)> = rules
                .iter()
                .map(|r| (r.id.clone(), TweakDatabase::check_state(r)))
                .collect();
            let _ = tx.send(WorkerEvent::TweaksChecked { states, silent });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_tweak_action(&mut self, apply: bool) {
        let picked: Vec<_> = self
            .tweak_db
            .rules
            .iter()
            .filter(|r| self.tweak_selected.contains(&r.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }

        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let mut applied = 0usize;
            let mut reset = 0usize;
            let mut failed = 0usize;
            let mut needs_explorer = false;
            let mut needs_reboot = false;

            for rule in &picked {
                let res = if apply {
                    TweakDatabase::apply(rule)
                } else {
                    TweakDatabase::reset(rule)
                };
                match res {
                    Ok(()) => {
                        if apply {
                            applied += 1;
                        } else {
                            reset += 1;
                        }
                        if rule.restart.as_deref() == Some("explorer") {
                            needs_explorer = true;
                        } else if rule.restart.as_deref() == Some("system") {
                            needs_reboot = true;
                        }
                    }
                    Err(_) => failed += 1,
                }
            }
            let _ = tx.send(WorkerEvent::TweaksActionDone {
                applied,
                reset,
                failed,
                needs_explorer,
                needs_reboot,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_scan_registry(&mut self) {
        self.busy = true;
        self.reg_scanned_once = true;
        self.toast = None;
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        self.progress_complete_tab = None;
        self.progress_complete_hint = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let issues = scan_registry_issues(&cancel);
            let _ = tx.send(WorkerEvent::RegistryScanned(issues));
            ctx.request_repaint();
        });
    }

    /// Opens the confirmation dialog for the currently selected registry issues.
    pub(crate) fn request_clean_registry(&mut self) {
        let picked: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|i| self.reg_selected.contains(&i.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.confirm_modal = Some(ConfirmAction::CleanRegistry(picked));
    }

    pub(crate) fn start_clean_registry(&mut self) {
        let picked: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|i| self.reg_selected.contains(&i.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            let s = strings(self.settings.language);
            self.toast = Some((s.reg_need_selection.to_string(), ToastKind::Warning));
            return;
        }
        self.start_clean_registry_items(picked);
    }

    pub(crate) fn start_clean_registry_items(&mut self, picked: Vec<RegIssue>) {
        if picked.is_empty() {
            return;
        }
        let cleaned_ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_registry_issues(&picked);
            let _ = tx.send(WorkerEvent::RegistryCleaned {
                summary,
                cleaned_ids,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_direct_scan(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.toast = None;
        if self
            .hero_status
            .as_ref()
            .is_some_and(|(t, _, _)| *t == ActiveTab::Cleaner)
        {
            self.hero_status = None;
            self.hero_status_hint = None;
        }
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        self.progress_complete_tab = None;
        self.progress_complete_hint = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let enabled: Option<HashSet<String>> = if self.cleaner_filter == CleanerFilter::DefaultClean
        {
            None
        } else {
            Some(self.direct_catalog_selected.clone())
        };
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let items = wcleaner_core::direct_cleaner::scan_all(&cancel, enabled.as_ref());
            let _ = tx.send(WorkerEvent::DirectScanDone(items));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_direct_clean(&mut self) {
        if self.busy {
            return;
        }
        let selected: Vec<wcleaner_core::direct_cleaner::DirectCleanItem> = self
            .direct_results
            .iter()
            .filter(|i| self.direct_selected_results.contains(&i.id))
            .cloned()
            .collect();
        if selected.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        if self
            .hero_status
            .as_ref()
            .is_some_and(|(t, _, _)| *t == ActiveTab::Cleaner)
        {
            self.hero_status = None;
            self.hero_status_hint = None;
        }
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let total_files: u64 = selected.iter().map(|i| i.file_count).sum();
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(total_files, Ordering::Relaxed);
        let mode = self.settings.clean_mode;
        let cancel = self.cancel_flag.clone();
        let done = self.progress_done.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let summary = wcleaner_core::direct_cleaner::clean_items(&selected, mode, &cancel, &done);
            let _ = tx.send(WorkerEvent::DirectCleanDone(summary));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_restore_migration(&mut self, id: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = wcleaner_core::migration::restore_record(&id, &cancel, |_| {})
                .map_err(|e| format!("{e:?}"));
            let _ = tx.send(WorkerEvent::MigrationRestored { id, result });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_migration_precheck(&mut self) {
        let src = self.mig_source_input.trim().trim_matches('"');
        let dst = self.mig_target_input.trim().trim_matches('"');
        if src.is_empty() || dst.is_empty() {
            self.toast = Some(("请先填写或选择源目录与目标目录".into(), ToastKind::Warning));
            return;
        }
        let source = PathBuf::from(src);
        let target_root = PathBuf::from(dst);
        if self.busy {
            return;
        }
        self.busy = true;
        self.mig_precheck = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let report = wcleaner_core::migration::precheck(&source, &target_root);
            let _ = tx.send(WorkerEvent::MigrationPrechecked(report));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_execute_migration(&mut self) {
        let src = self.mig_source_input.trim().trim_matches('"');
        let dst = self.mig_target_input.trim().trim_matches('"');
        if src.is_empty() || dst.is_empty() || self.busy {
            return;
        }
        let source = PathBuf::from(src);
        let target_root = PathBuf::from(dst);
        self.busy = true;
        self.mig_confirm_open = false;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(100, Ordering::Relaxed);
        let cancel = self.cancel_flag.clone();
        let pd = self.progress_done.clone();
        let pt = self.progress_total.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = wcleaner_core::migration::execute(&source, &target_root, &cancel, |p| {
                if p.bytes_total > 0 {
                    pt.store(p.bytes_total, Ordering::Relaxed);
                    pd.store(p.bytes_done, Ordering::Relaxed);
                } else if p.files_total > 0 {
                    pt.store(p.files_total, Ordering::Relaxed);
                    pd.store(p.files_done, Ordering::Relaxed);
                }
            })
            .map_err(|e| format!("{e:?}"));
            let _ = tx.send(WorkerEvent::MigrationExecuted(result));
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_analyze_disk(&mut self) {
        if !self.disk_target.is_dir() {
            let s = strings(self.settings.language);
            let path = self.disk_target.display().to_string();
            self.toast = Some((fill(s.disk_target_missing, &[&path]), ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.toast = None;
        self.disk_nav_path.clear();
        self.disk_progress_files.store(0, Ordering::Relaxed);
        self.disk_progress_bytes.store(0, Ordering::Relaxed);
        let expected_used = drive_free_total(&self.disk_target)
            .map(|(avail, total)| total.saturating_sub(avail))
            .unwrap_or(0);
        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(expected_used, Ordering::Relaxed);
        self.progress_complete_tab = None;
        self.progress_complete_hint = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let lang = self.settings.language;
        let target = self.disk_target.clone();
        self.disk_capability = Some(wcleaner_core::mft_scan::probe_volume(&target));
        let capability_path = target.clone();
        let cancel = self.cancel_flag.clone();
        let pf = self.disk_progress_files.clone();
        let pb = self.disk_progress_bytes.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let node = if wcleaner_core::mft_scan::probe_volume(&capability_path).supports_raw_mft {
                let pf_mft = pf.clone();
                let pb_mft = pb.clone();
                let progress_cb = move |records: u64, bytes: Option<u64>| {
                    pf_mft.store(records, Ordering::Relaxed);
                    if let Some(b) = bytes {
                        pb_mft.store(b, Ordering::Relaxed);
                    }
                };
                match wcleaner_core::mft_scan::scan_volume(
                    &capability_path,
                    &cancel,
                    Some(&progress_cb),
                ) {
                    Ok(node) => Some(node),
                    Err(err) => {
                        eprintln!("MFT 扫描回退到目录遍历：{err}");
                        analyze_disk(&target, &cancel, &pf, &pb, lang)
                    }
                }
            } else {
                analyze_disk(&target, &cancel, &pf, &pb, lang)
            };
            let _ = tx.send(WorkerEvent::DiskAnalyzed(node));
            ctx.request_repaint();
        });
    }

    pub(crate) fn poll_worker(&mut self) {
        // 1. Poll isolated STA native folder picker
        if let Some((target, rx)) = &self.folder_rx {
            let target = *target;
            match rx.try_recv() {
                Ok(Some(dir)) => {
                    self.folder_rx = None;
                    match target {
                        FolderPickTarget::Duplicates => {
                            if !self.dup_options.roots.contains(&dir) {
                                self.dup_options.roots.push(dir.clone());
                                let s = strings(self.settings.language);
                                let shown = dir.display().to_string();
                                self.toast =
                                    Some((fill(s.dup_added_folder, &[&shown]), ToastKind::Info));
                            }
                        }
                        FolderPickTarget::AiProject => {
                            if !self.ai_project_roots.contains(&dir) {
                                self.ai_project_roots.push(dir.clone());
                                if !self.busy {
                                    self.start_scan_ai_cache();
                                } else {
                                    let s = strings(self.settings.language);
                                    let shown = dir.display().to_string();
                                    self.toast = Some((
                                        fill(s.ai_added_project, &[&shown]),
                                        ToastKind::Info,
                                    ));
                                }
                            }
                        }
                        FolderPickTarget::DiskAnalyze => {
                            self.disk_target = dir;
                            if !self.busy {
                                self.start_analyze_disk();
                            }
                        }
                        FolderPickTarget::MigrationSource => {
                            self.mig_source_input = dir.display().to_string();
                            self.mig_precheck = None;
                        }
                        FolderPickTarget::MigrationTarget => {
                            self.mig_target_input = dir.display().to_string();
                            self.mig_precheck = None;
                        }
                    }
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.folder_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 1.5. Poll the uninstall watcher: when the launched uninstallers
        // exit, refresh the list and open the residual cleanup modal.
        if let Some(rx) = &self.uninstall_watch_rx {
            match rx.try_recv() {
                Ok(WorkerEvent::UninstallProcessesDetected { apps, processes }) => {
                    self.uninstall_watch_rx = None;
                    self.busy = false;
                    self.confirm_modal =
                        Some(ConfirmAction::CloseUninstallProcesses { apps, processes });
                }
                Ok(WorkerEvent::UninstallProcessesClosed {
                    apps,
                    failed,
                    remaining,
                }) => {
                    self.uninstall_watch_rx = None;
                    if !failed.is_empty() {
                        let s = strings(self.settings.language);
                        let joined = failed.join(", ");
                        self.toast =
                            Some((fill(s.toast_close_failed, &[&joined]), ToastKind::Warning));
                    }
                    if !remaining.is_empty() {
                        self.confirm_modal = Some(ConfirmAction::CloseUninstallProcesses {
                            apps,
                            processes: remaining,
                        });
                    } else {
                        self.busy = true;
                        let (tx, rx) = mpsc::channel();
                        let ctx = self.egui_ctx.clone();
                        self.uninstall_watch_rx = Some(rx);
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(800));
                            let refreshed = list_installed_apps();
                            let still_present: HashSet<String> =
                                refreshed.iter().map(|a| a.id.clone()).collect();
                            let mut residuals = Vec::new();
                            let mut seen = HashSet::new();
                            for app in &apps {
                                if !still_present.contains(&app.id) {
                                    collect_residuals(app, &mut residuals, &mut seen);
                                }
                            }
                            let _ = tx.send(WorkerEvent::UninstallWatched {
                                apps: refreshed,
                                residuals,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                Ok(WorkerEvent::UninstallWatched { apps, residuals }) => {
                    self.uninstall_watch_rx = None;
                    self.busy = false;
                    if !apps.is_empty() {
                        self.uninstall_apps = apps;
                        self.uninstall_loaded = true;
                        let live: HashSet<String> =
                            self.uninstall_apps.iter().map(|a| a.id.clone()).collect();
                        self.uninstall_selected.retain(|id| live.contains(id));
                    }
                    let s = strings(self.settings.language);
                    if residuals.is_empty() {
                        self.toast = None;
                        self.hero_status = Some((
                            ActiveTab::Uninstall,
                            s.uninstall_residual_none
                                .trim_end_matches(['。', '.'])
                                .to_string(),
                            ToastKind::Success,
                        ));
                    } else {
                        let selected: HashSet<usize> = (0..residuals.len()).collect();
                        self.residual_scan = Some(ResidualScan {
                            items: residuals,
                            selected,
                        });
                    }
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.uninstall_watch_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 2. Poll background scan/clean worker
        let Some(rx) = &self.rx else { return };
        let ev = match rx.try_recv() {
            Ok(ev) => ev,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                self.progress_total.store(0, Ordering::Relaxed);
                self.rx = None;
                let s = strings(self.settings.language);
                self.toast = Some((s.status_worker_interrupted.to_string(), ToastKind::Warning));
                return;
            }
        };
        {
            self.busy = false;
            self.progress_total.store(0, Ordering::Relaxed);
            self.rx = None;

            match ev {
                WorkerEvent::LoadedEntries {
                    detected,
                    total_parsed,
                } => {
                    self.total_parsed_rules = total_parsed;
                    self.selected_entries = detected
                        .iter()
                        .filter(|e| e.warning.is_none())
                        .map(|e| e.name.clone())
                        .collect();
                    self.entries = detected;
                }
                WorkerEvent::ScanFinished(results) => {
                    let total_bytes: u64 = results
                        .iter()
                        .flat_map(|r| r.files.iter())
                        .map(|f| f.size)
                        .sum();
                    let total_files: usize = results.iter().map(|r| r.files.len()).sum();
                    self.scan_selected_files = results
                        .iter()
                        .flat_map(|r| r.files.iter().map(|f| f.path.clone()))
                        .collect();
                    self.scan_results = results;
                    let s = strings(self.settings.language);
                    if !self.scan_results.is_empty() {
                        // Auto-jump to results when hits are found
                        self.direct_showing_results = true;
                        let mut msg = fill(
                            s.scan_summary,
                            &[
                                &self.scan_results.len().to_string(),
                                &total_files.to_string(),
                                &format_bytes(total_bytes),
                            ],
                        );
                        let total_truncated: usize = self
                            .scan_results
                            .iter()
                            .map(|r| r.depth_truncated_dirs)
                            .sum();
                        if total_truncated > 0 {
                            msg.push_str(&fill(s.scan_depth_cap, &[&total_truncated.to_string()]));
                        }
                        self.toast = Some((msg, ToastKind::Info));
                    } else {
                        self.toast = Some((s.scan_clean.to_string(), ToastKind::Success));
                    }
                }
                WorkerEvent::CleanFinished {
                    freed_bytes,
                    deleted_items,
                    skipped_files,
                    permission_denied_files,
                    skipped_entries,
                    closed_apps,
                    sys_cleaner_ran,
                    quarantined_files,
                    quarantined_bytes,
                    protected_files,
                } => {
                    self.scan_results.clear();
                    self.scan_selected_files.clear();
                    self.expanded_scan_entry = None;
                    self.cleaner_filter = CleanerFilter::DefaultClean;
                    // Quarantined items count as cleaned for history purposes;
                    // freed bytes stay honest (0 until the quarantine is purged).
                    self.settings
                        .record_clean(freed_bytes, deleted_items + quarantined_files);
                    let s = strings(self.settings.language);
                    let mut extras = Vec::new();
                    if closed_apps > 0 {
                        extras.push(fill(s.clean_closed_apps, &[&closed_apps.to_string()]));
                    }
                    if sys_cleaner_ran {
                        extras.push(s.clean_sys_done.to_string());
                    }
                    let extra_note = if extras.is_empty() {
                        String::new()
                    } else {
                        format!("（{}）", extras.join(" · "))
                    };
                    let detail = if skipped_files > 0 && !skipped_entries.is_empty() {
                        let top: Vec<String> = skipped_entries
                            .iter()
                            .take(3)
                            .map(|(n, c)| format!("{} ({})", n, c))
                            .collect();
                        let joined = top.join(s.clean_list_sep);
                        fill(s.clean_detail, &[&joined])
                    } else {
                        String::new()
                    };
                    let msg = if quarantined_files > 0 {
                        let mut m = fill(
                            s.clean_quarantined,
                            &[
                                &extra_note,
                                &quarantined_files.to_string(),
                                &format_bytes(quarantined_bytes),
                            ],
                        );
                        if skipped_files > 0 {
                            m.push('，');
                            m.push_str(&fill(s.clean_skipped_count, &[&skipped_files.to_string()]));
                        }
                        if protected_files > 0 {
                            m.push('，');
                            m.push_str(&fill(
                                s.clean_skipped_count,
                                &[&protected_files.to_string()],
                            ));
                        }
                        m.push_str(&detail);
                        m
                    } else if skipped_files > 0 {
                        fill(
                            s.clean_skipped,
                            &[
                                &extra_note,
                                &deleted_items.to_string(),
                                &format_bytes(freed_bytes),
                                &skipped_files.to_string(),
                                &detail,
                            ],
                        )
                    } else {
                        fill(
                            s.clean_done,
                            &[
                                &extra_note,
                                &deleted_items.to_string(),
                                &format_bytes(freed_bytes),
                            ],
                        )
                    };
                    self.toast = Some((msg, ToastKind::Success));

                    // If any files failed due to PermissionDenied and we are not elevated, prompt UAC
                    if permission_denied_files > 0 && !is_running_as_admin() {
                        self.confirm_modal =
                            Some(ConfirmAction::ElevateForClean(permission_denied_files));
                    }
                }
                WorkerEvent::QuarantineRestored { restored, failed } => {
                    let s = strings(self.settings.language);
                    self.toast = Some((
                        fill(
                            s.quarantine_restored,
                            &[&restored.to_string(), &failed.to_string()],
                        ),
                        if failed > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                    self.quarantine_batches = wcleaner_core::quarantine::list_batches();
                }
                WorkerEvent::QuarantinePurged {
                    batches,
                    freed_bytes,
                } => {
                    let s = strings(self.settings.language);
                    self.toast = Some((
                        fill(
                            s.quarantine_purged,
                            &[&batches.to_string(), &format_bytes(freed_bytes)],
                        ),
                        ToastKind::Success,
                    ));
                    self.quarantine_batches = wcleaner_core::quarantine::list_batches();
                }
                WorkerEvent::DuplicatesScanned(groups) => {
                    self.dup_groups = groups;
                    self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    self.toast = None;
                    self.progress_total.store(100, Ordering::Relaxed);
                    self.progress_done.store(100, Ordering::Relaxed);
                    self.progress_complete_tab = Some(ActiveTab::Duplicates);
                    self.progress_complete_hint = None;
                }
                WorkerEvent::DuplicatesDeleted {
                    summary,
                    deleted_paths,
                    mode,
                } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let removed: HashSet<String> = deleted_paths
                        .iter()
                        .map(|p| p.to_string_lossy().to_ascii_lowercase())
                        .collect();
                    self.dup_selected
                        .retain(|p| !removed.contains(&p.to_string_lossy().to_ascii_lowercase()));
                    for g in &mut self.dup_groups {
                        g.files.retain(|f| {
                            !removed.contains(&f.path.to_string_lossy().to_ascii_lowercase())
                        });
                        g.reclaimable_bytes = g.files.iter().skip(1).map(|f| f.size).sum();
                    }
                    self.dup_groups.retain(|g| g.files.len() >= 2);

                    let s = strings(self.settings.language);
                    let msg = match mode {
                        DeleteMode::RecycleBin => fill(
                            s.dup_deleted_recycle,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                        DeleteMode::Permanent => fill(
                            s.dup_deleted_permanent,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                    };
                    self.toast = Some((
                        msg,
                        if summary.failed_count > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                }
                WorkerEvent::AiCacheScanned(items) => {
                    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
                    self.ai_selected = items
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.ai_items = items;
                    let s = strings(self.settings.language);
                    let msg = if self.ai_items.is_empty() {
                        s.ai_scan_none.to_string()
                    } else {
                        fill(
                            s.ai_scan_found,
                            &[
                                &self.ai_items.len().to_string(),
                                &format_bytes(total_bytes),
                                &self.ai_selected.len().to_string(),
                            ],
                        )
                    };
                    self.toast = None;
                    self.hero_status = Some((
                        ActiveTab::Cleaner,
                        msg,
                        if self.ai_items.is_empty() {
                            ToastKind::Success
                        } else {
                            ToastKind::Info
                        },
                    ));
                }
                WorkerEvent::AppsLoaded(apps) => {
                    self.busy = false;
                    self.uninstall_apps = apps;
                    self.uninstall_loaded = true;
                    self.toast = None;
                }
                WorkerEvent::ResidualsCleaned {
                    cleaned,
                    failed,
                    errors,
                    needs_elevation,
                    failed_items,
                } => {
                    let s = strings(self.settings.language);
                    let kind = if failed > 0 {
                        ToastKind::Warning
                    } else {
                        ToastKind::Success
                    };
                    let mut msg = fill(
                        s.uninstall_residual_done,
                        &[&cleaned.to_string(), &failed.to_string()],
                    );
                    if !errors.is_empty() {
                        let brief = errors.iter().take(2).cloned().collect::<Vec<_>>().join("；");
                        msg.push_str(&format!("（{}）", brief));
                    }
                    self.hero_status = Some((
                        ActiveTab::Uninstall,
                        if failed == 0 {
                            format!("已清理 {cleaned} 项残留")
                        } else {
                            format!("已清理 {cleaned} 项 · 失败 {failed} 项")
                        },
                        kind,
                    ));
                    if needs_elevation && !is_running_as_admin() && !failed_items.is_empty() {
                        msg.push_str(" — 需要管理员权限删除 Program Files 或 HKLM 残留");
                        self.pending_elevated_task =
                            Some(PendingElevatedTask::Residuals(failed_items));
                        self.confirm_modal = Some(ConfirmAction::ElevateForClean(failed));
                    }
                    self.toast = if failed > 0 { Some((msg, kind)) } else { None };
                    if !self.uninstall_loaded && !self.busy {
                        self.load_installed_apps();
                    }
                }
                WorkerEvent::UninstallProcessesDetected { .. }
                | WorkerEvent::UninstallProcessesClosed { .. }
                | WorkerEvent::UninstallWatched { .. } => {
                    // Routed through the dedicated watch channel; ignore here.
                }
                WorkerEvent::OrphansScanned(items) => {
                    self.busy = false;
                    let s = strings(self.settings.language);
                    self.toast = None;
                    if items.is_empty() {
                        self.hero_status = Some((
                            ActiveTab::Uninstall,
                            s.orphan_none.trim_end_matches(['。', '.']).to_string(),
                            ToastKind::Success,
                        ));
                    } else {
                        let stale = items
                            .iter()
                            .filter(|i| i.kind == OrphanKind::StaleEntry)
                            .count();
                        let dirs = items.len() - stale;
                        self.hero_status = Some((
                            ActiveTab::Uninstall,
                            fill(s.orphan_loaded, &[&stale.to_string(), &dirs.to_string()]),
                            ToastKind::Info,
                        ));
                        // Stale entries are definitely gone -> pre-checked;
                        // heuristic folder matches stay unchecked by default.
                        let selected: HashSet<usize> = items
                            .iter()
                            .enumerate()
                            .filter(|(_, i)| i.kind == OrphanKind::StaleEntry)
                            .map(|(idx, _)| idx)
                            .collect();
                        self.orphan_scan = Some(OrphanScanState { items, selected });
                    }
                }
                WorkerEvent::OrphansCleaned(summary) => {
                    self.busy = false;
                    if let Some(stats) = self.overview_stats.as_mut() {
                        stats.3 = 0;
                    }
                    let s = strings(self.settings.language);
                    let bad = summary.dirs_failed + summary.reg_failed;
                    let mut msg = fill(
                        s.orphan_clean_done,
                        &[
                            &summary.dirs_cleaned.to_string(),
                            &summary.dirs_failed.to_string(),
                            &summary.reg_cleaned.to_string(),
                            &summary.reg_failed.to_string(),
                        ],
                    );
                    self.hero_status = Some((
                        ActiveTab::Uninstall,
                        if bad == 0 {
                            format!(
                                "已清理 {} 目录 · {} 注册表项",
                                summary.dirs_cleaned, summary.reg_cleaned
                            )
                        } else {
                            format!(
                                "已清理 {} 项 · 失败 {} 项",
                                summary.dirs_cleaned + summary.reg_cleaned,
                                bad
                            )
                        },
                        if bad > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                    if summary.needs_elevation
                        && !is_running_as_admin()
                        && !summary.failed_items.is_empty()
                    {
                        msg.push_str(" — 需要管理员权限删除 Program Files 或 HKLM 残留");
                        self.pending_elevated_task =
                            Some(PendingElevatedTask::Orphans(summary.failed_items));
                        self.confirm_modal = Some(ConfirmAction::ElevateForClean(bad));
                    }
                    self.toast = if bad > 0 {
                        Some((msg, ToastKind::Warning))
                    } else {
                        None
                    };
                }
                WorkerEvent::AiCacheCleaned {
                    summary,
                    cleaned_ids,
                    mode,
                } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let id_set: HashSet<String> = cleaned_ids.into_iter().collect();
                    self.ai_selected.retain(|id| !id_set.contains(id));
                    self.ai_items.retain_mut(|item| {
                        if !id_set.contains(&item.id) {
                            return true;
                        }
                        if !item.path.exists() {
                            return false;
                        }
                        item.size = wcleaner_core::duplicates::path_size(&item.path);
                        item.size > 0
                    });

                    let s = strings(self.settings.language);
                    let msg = match mode {
                        DeleteMode::RecycleBin => fill(
                            s.ai_cleaned_recycle,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                        DeleteMode::Permanent => fill(
                            s.ai_cleaned_permanent,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                    };
                    self.toast = Some((
                        msg,
                        if summary.deleted_count == 0 && summary.failed_count > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                }
                WorkerEvent::TweaksChecked { states, silent } => {
                    self.tweak_states = states.into_iter().collect();
                    if !silent {
                        let s = strings(self.settings.language);
                        let msg = fill(s.tweaks_checked, &[&self.tweak_states.len().to_string()]);
                        self.toast = None;
                        self.hero_status = Some((ActiveTab::Tweaks, msg, ToastKind::Info));
                    }
                }
                WorkerEvent::TweaksActionDone {
                    applied,
                    reset,
                    failed,
                    needs_explorer,
                    needs_reboot,
                } => {
                    let s = strings(self.settings.language);
                    let mut note = fill(s.tweaks_done, &[&applied.to_string(), &reset.to_string()]);
                    if failed > 0 {
                        note.push_str(&fill(s.tweaks_failed, &[&failed.to_string()]));
                    }
                    if needs_explorer {
                        note.push_str(s.tweaks_explorer);
                    } else if needs_reboot {
                        note.push_str(s.tweaks_reboot);
                    }
                    self.toast = Some((
                        note,
                        if failed > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                    self.tweak_selected.clear();
                    self.start_check_tweaks(true);
                }
                WorkerEvent::RegistryScanned(issues) => {
                    self.reg_selected = issues
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.reg_issues = issues;
                    self.toast = None;
                    self.progress_total.store(100, Ordering::Relaxed);
                    self.progress_done.store(100, Ordering::Relaxed);
                    self.progress_complete_tab = Some(ActiveTab::Registry);
                    self.progress_complete_hint = None;
                }
                WorkerEvent::RegistryCleaned {
                    summary,
                    cleaned_ids,
                } => {
                    let backup_failed = !cleaned_ids.is_empty()
                        && summary.backup_path.is_none()
                        && summary.deleted_count == 0;
                    if backup_failed {
                        // Core aborts when the restorable backup cannot be created, so
                        // keep the items listed and warn instead of reporting success.
                        let s = strings(self.settings.language);
                        self.toast = Some((s.reg_backup_failed.to_string(), ToastKind::Warning));
                    } else {
                        if summary.deleted_count > 0 {
                            self.settings.record_clean(0, summary.deleted_count);
                        }
                        let failed_set: HashSet<String> = summary
                            .failed_items
                            .iter()
                            .map(|i| i.id.clone())
                            .collect();
                        let removed: HashSet<String> = cleaned_ids
                            .into_iter()
                            .filter(|id| !failed_set.contains(id))
                            .collect();
                        self.reg_issues.retain(|i| !removed.contains(&i.id));
                        self.reg_selected.retain(|id| !removed.contains(id));
                        if let Some(stats) = self.overview_stats.as_mut() {
                            stats.2 = self.reg_issues.len();
                        }

                        let s = strings(self.settings.language);
                        let mut msg = fill(s.reg_clean_done, &[&summary.deleted_count.to_string()]);
                        if summary.failed_count > 0 {
                            msg.push_str(&fill(
                                s.reg_clean_failed,
                                &[&summary.failed_count.to_string()],
                            ));
                        }
                        if summary.backup_path.is_some() {
                            msg.push_str(s.reg_backup_saved);
                        }
                        self.hero_status = Some((
                            ActiveTab::Registry,
                            if summary.failed_count == 0 {
                                format!("已清理 {} 项注册表", summary.deleted_count)
                            } else {
                                format!(
                                    "已清理 {} 项 · 失败 {} 项",
                                    summary.deleted_count, summary.failed_count
                                )
                            },
                            if summary.failed_count > 0 {
                                ToastKind::Warning
                            } else {
                                ToastKind::Success
                            },
                        ));
                        if summary.needs_elevation
                            && !is_running_as_admin()
                            && !summary.failed_items.is_empty()
                        {
                            msg.push_str(" — HKLM 项需管理员权限");
                            self.pending_elevated_task =
                                Some(PendingElevatedTask::Registry(summary.failed_items));
                            self.confirm_modal =
                                Some(ConfirmAction::ElevateForClean(summary.failed_count));
                        }
                        self.toast = if summary.failed_count > 0 {
                            Some((msg, ToastKind::Warning))
                        } else {
                            None
                        };
                    }
                }
                WorkerEvent::DirectScanDone(items) => {
                    self.busy = false;
                    self.direct_selected_results = items
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.direct_results = items;
                    self.direct_showing_results = true;
                    self.toast = None;
                    if self
                        .hero_status
                        .as_ref()
                        .is_some_and(|(t, _, _)| *t == ActiveTab::Cleaner)
                    {
                        self.hero_status = None;
                        self.hero_status_hint = None;
                    }
                    self.progress_total.store(100, Ordering::Relaxed);
                    self.progress_done.store(100, Ordering::Relaxed);
                    self.progress_complete_tab = Some(ActiveTab::Cleaner);
                    self.progress_complete_hint = None;
                }
                WorkerEvent::DirectCleanDone(summary) => {
                    self.busy = false;
                    self.progress_total.store(0, Ordering::Relaxed);
                    self.progress_done.store(0, Ordering::Relaxed);
                    self.progress_complete_tab = None;
                    self.progress_complete_hint = None;
                    self.toast = None;
                    let cleaned: HashSet<String> = summary.cleaned_ids.iter().cloned().collect();
                    self.direct_results.retain(|i| !cleaned.contains(&i.id));
                    self.direct_selected_results.retain(|id| !cleaned.contains(id));
                    let freed = if summary.quarantined_files > 0 {
                        summary.quarantined_bytes
                    } else {
                        summary.freed_bytes
                    };
                    let items_cnt = if summary.quarantined_files > 0 {
                        summary.quarantined_files
                    } else {
                        summary.deleted_files
                    };
                    if items_cnt > 0 {
                        self.settings.record_clean(freed, items_cnt);
                    }
                    if let Some(stats) = self.overview_stats.as_mut() {
                        stats.0 = 0;
                        stats.1 = 0;
                    }
                    let en = matches!(self.settings.language, Lang::EnUs);
                    let is_admin = is_running_as_admin();
                    let other_files = summary
                        .failed_files
                        .saturating_sub(summary.locked_files + summary.denied_files);
                    let mut badge = if summary.quarantined_files > 0 {
                        if en {
                            format!(
                                "Quarantined {} ({})",
                                summary.quarantined_files,
                                format_bytes(summary.quarantined_bytes)
                            )
                        } else {
                            format!(
                                "已隔离 {} 项（{}）",
                                summary.quarantined_files,
                                format_bytes(summary.quarantined_bytes)
                            )
                        }
                    } else if en {
                        format!(
                            "Cleaned {} ({})",
                            summary.deleted_files,
                            format_bytes(summary.freed_bytes)
                        )
                    } else {
                        format!(
                            "已清理 {} 项（{}）",
                            summary.deleted_files,
                            format_bytes(summary.freed_bytes)
                        )
                    };
                    if summary.locked_files > 0 {
                        badge.push_str(&if en {
                            format!(" · In use {}", summary.locked_files)
                        } else {
                            format!(" · 占用 {}", summary.locked_files)
                        });
                    }
                    if summary.denied_files > 0 {
                        badge.push_str(&if en {
                            if is_admin {
                                format!(" · Protected {}", summary.denied_files)
                            } else {
                                format!(" · Denied {}", summary.denied_files)
                            }
                        } else if is_admin {
                            format!(" · 受保护 {}", summary.denied_files)
                        } else {
                            format!(" · 权限受限 {}", summary.denied_files)
                        });
                    }
                    if other_files > 0 {
                        badge.push_str(&if en {
                            format!(" · Failed {other_files}")
                        } else {
                            format!(" · 失败 {other_files}")
                        });
                    }

                    // Detailed tooltip explains *why* files remained (locked vs TrustedInstaller/Defender).
                    let hint = if summary.failed_files > 0 {
                        let mut lines: Vec<String> = Vec::new();
                        if summary.locked_files > 0 {
                            lines.push(if en {
                                format!(
                                    "In use ({}): close running browsers, apps, or Windows services before retrying.",
                                    summary.locked_files
                                )
                            } else {
                                format!(
                                    "占用中（{} 个）：正在运行的程序或系统服务正在使用，关闭对应程序后可清理。",
                                    summary.locked_files
                                )
                            });
                        }
                        if summary.denied_files > 0 {
                            lines.push(if en {
                                if is_admin {
                                    format!(
                                        "System-protected ({}): protected by TrustedInstaller / Defender Tamper Protection — cannot be deleted even as Administrator.",
                                        summary.denied_files
                                    )
                                } else {
                                    format!(
                                        "Permission denied ({}): Administrator rights required.",
                                        summary.denied_files
                                    )
                                }
                            } else if is_admin {
                                format!(
                                    "系统受保护（{} 个）：受 TrustedInstaller 或 Defender 防篡改保护，管理员身份也无法直接删除。",
                                    summary.denied_files
                                )
                            } else {
                                format!(
                                    "权限受限（{} 个）：需要管理员权限。",
                                    summary.denied_files
                                )
                            });
                        }
                        if !summary.failed_items.is_empty() {
                            lines.push(String::new());
                            for f in summary.failed_items.iter().take(6) {
                                let name = if en { &f.name_en } else { &f.name_zh };
                                let total_f = f.locked + f.denied + f.other;
                                lines.push(if en {
                                    format!("• {name}: {total_f} (in use {}, protected {}, other {})", f.locked, f.denied, f.other)
                                } else {
                                    format!("• {name}：{total_f} 个（占用 {} / 受限 {} / 其他 {}）", f.locked, f.denied, f.other)
                                });
                            }
                        }
                        Some(lines.join("\n"))
                    } else {
                        None
                    };

                    if summary.denied_files > 0 && !is_admin {
                        self.pending_elevated_task = Some(PendingElevatedTask::RescanCleaner);
                        self.confirm_modal =
                            Some(ConfirmAction::ElevateForClean(summary.denied_files));
                    }
                    self.hero_status = Some((
                        ActiveTab::Cleaner,
                        badge,
                        if summary.failed_files > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                    self.hero_status_hint = hint;
                }
                WorkerEvent::MigrationRestored { id, result } => {
                    self.busy = false;
                    self.migration_restore_id = None;
                    self.migration_records = wcleaner_core::migration::list_records();
                    self.toast = Some(match result {
                        Ok(()) => (format!("迁移 {} 已还原", id), ToastKind::Success),
                        Err(e) => (
                            format!("迁移还原未完成，数据保留：{}", e),
                            ToastKind::Warning,
                        ),
                    });
                }
                WorkerEvent::MigrationPrechecked(report) => {
                    self.busy = false;
                    let ok = report.ok();
                    self.toast = Some(if ok {
                        (
                            format!(
                                "预检通过：{} 个文件（{}），可以执行迁移",
                                report.source_files,
                                format_bytes(report.source_size)
                            ),
                            ToastKind::Success,
                        )
                    } else {
                        (
                            format!("预检发现 {} 项阻断问题，请先处理", report.issues.len()),
                            ToastKind::Warning,
                        )
                    });
                    self.mig_precheck = Some(report);
                }
                WorkerEvent::MigrationExecuted(result) => {
                    self.busy = false;
                    self.progress_total.store(0, Ordering::Relaxed);
                    self.progress_done.store(0, Ordering::Relaxed);
                    self.migration_records = wcleaner_core::migration::list_records();
                    match result {
                        Ok(rec) => {
                            self.mig_precheck = None;
                            self.toast = Some((
                                format!("迁移完成：{} → {}", rec.source, rec.target),
                                ToastKind::Success,
                            ));
                        }
                        Err(e) => {
                            self.toast = Some((
                                format!("迁移未完成（已自动回滚/保留原数据）：{e}"),
                                ToastKind::Warning,
                            ));
                        }
                    }
                }
                WorkerEvent::LargeFilesScanned(items) => {
                    self.large_results = items;
                    self.large_selected.clear();
                    self.toast = None;
                    self.progress_total.store(100, Ordering::Relaxed);
                    self.progress_done.store(100, Ordering::Relaxed);
                    self.progress_complete_tab = Some(ActiveTab::LargeFiles);
                    self.progress_complete_hint = None;
                }
                WorkerEvent::EmptyFoldersScanned(dirs) => {
                    self.empty_results = dirs;
                    self.empty_selected.clear();
                    self.toast = None;
                    self.progress_total.store(100, Ordering::Relaxed);
                    self.progress_done.store(100, Ordering::Relaxed);
                    self.progress_complete_tab = Some(ActiveTab::EmptyFolders);
                    self.progress_complete_hint = None;
                }
                WorkerEvent::DiskAnalyzed(node) => {
                    self.disk_nav_path.clear();
                    if let Some(root) = node {
                        let s = strings(self.settings.language);
                        self.disk_tree = Some(root);
                        let skipped = take_skipped_dir_count();
                        self.toast = None;
                        self.progress_total.store(100, Ordering::Relaxed);
                        self.progress_done.store(100, Ordering::Relaxed);
                        self.progress_complete_tab = Some(ActiveTab::Disk);
                        self.progress_complete_hint = if skipped > 0 {
                            Some(fill(s.disk_skipped, &[&skipped.to_string()]))
                        } else {
                            None
                        };
                    } else {
                        self.progress_total.store(0, Ordering::Relaxed);
                        self.progress_done.store(0, Ordering::Relaxed);
                        self.progress_complete_tab = None;
                        self.progress_complete_hint = None;
                        let s = strings(self.settings.language);
                        self.toast = Some((s.disk_cancelled.to_string(), ToastKind::Warning));
                    }
                }
            }
        }
    }
}
