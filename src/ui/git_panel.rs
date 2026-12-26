use super::*;
use crate::ui::syntax::{highlight_lines, lang_for_extension};
use gpui_kit::assets::IconName;
use gpui_kit::base::{SelectableText, TextSelection};
use gpui_kit::component::Theme;
use quasar::format::{
    DiffFileSection, GitChangedFile, GitCommitEntry, GitStatus, UnifiedDiffLineKind,
    parse_unified_diff,
};
use workspace_tools::{GitDiffScope, GitDiffSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum GitPanelTab {
    #[default]
    Changes,
    History,
}

struct FileRowArgs<'a> {
    id_prefix: &'static str,
    idx: usize,
    file: &'a GitChangedFile,
    is_staged_section: bool,
    is_selected: bool,
    confirming_discard: bool,
}

pub(super) struct GitDiffPanel {
    pub open: bool,
    pub expanded: bool,
    pub tab: GitPanelTab,
    pub scope: GitDiffScope,
    pub loading: bool,
    pub committing: bool,
    pub folder: String,
    pub ssh_host: Option<String>,
    pub status: Option<GitStatus>,
    pub files: Vec<GitChangedFile>,
    pub commits: Vec<GitCommitEntry>,
    pub selected_file: Option<String>,
    pub selected_commit: Option<String>,
    pub diff: String,
    pub parsed_diff: Vec<DiffFileSection>,
    pub diff_generation: u64,
    pub filter_input: Entity<InputState>,
    pub commit_input: Entity<InputState>,
    pub confirm_discard: Option<String>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub rx: Option<mpsc::Receiver<GitDiffSnapshot>>,
}

impl GitDiffPanel {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            open: false,
            expanded: false,
            tab: GitPanelTab::Changes,
            scope: GitDiffScope::All,
            loading: false,
            committing: false,
            folder: String::new(),
            ssh_host: None,
            status: None,
            files: Vec::new(),
            commits: Vec::new(),
            selected_file: None,
            selected_commit: None,
            diff: String::new(),
            parsed_diff: Vec::new(),
            diff_generation: 0,
            filter_input: cx.new(|cx| InputState::new(window, cx).placeholder("Фильтр файлов…")),
            commit_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("Сообщение коммита…")),
            confirm_discard: None,
            error: None,
            notice: None,
            rx: None,
        }
    }

    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx
            && let Ok(snapshot) = rx.try_recv()
        {
            self.status = snapshot.status;
            self.files = snapshot.files;
            self.commits = snapshot.commits;
            self.parsed_diff = parse_unified_diff(&snapshot.diff);
            self.diff = snapshot.diff;
            self.diff_generation = self.diff_generation.wrapping_add(1);
            self.error = snapshot.error;
            if snapshot.notice.is_some() {
                self.notice = snapshot.notice;
            }
            if let Some(sel) = &self.selected_file
                && !self.files.iter().any(|f| &f.path == sel)
            {
                self.selected_file = None;
            }
            self.loading = false;
            self.committing = false;
            self.rx = None;
            return true;
        }
        false
    }
}

fn split_file_path(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('/') {
        Some((dir, name)) if !name.is_empty() => (name, Some(dir)),
        _ => (path, None),
    }
}

fn badge_color(badge: &str, colors: Palette) -> u32 {
    match badge {
        "A" | "??" => colors.green,
        "D" => colors.error_text,
        "R" | "C" => colors.cyan,
        "U" => colors.purple,
        _ => colors.warning,
    }
}

impl Shell {
    pub(super) fn open_git_diff(
        &mut self,
        folder: String,
        ssh_host: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.git_panel.open = true;
        self.git_panel.folder = folder;
        self.git_panel.ssh_host = ssh_host;
        self.git_panel.tab = GitPanelTab::Changes;
        self.git_panel.scope = GitDiffScope::All;
        self.git_panel.selected_file = None;
        self.git_panel.selected_commit = None;
        self.git_panel.confirm_discard = None;
        self.git_panel.error = None;
        self.git_panel.notice = None;
        self.refresh_git_diff(cx);
    }

    pub(super) fn refresh_git_diff(&mut self, cx: &mut Context<Self>) {
        if self.git_panel.folder.is_empty() {
            return;
        }
        let folder = self.git_panel.folder.clone();
        let host = self.git_panel.ssh_host.clone();
        let filter = if self.git_panel.tab == GitPanelTab::Changes {
            self.git_panel.selected_file.clone()
        } else {
            None
        };
        let scope = self.git_panel.scope;
        let commit_hash = if self.git_panel.tab == GitPanelTab::History {
            self.git_panel.selected_commit.clone()
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        self.git_panel.rx = Some(rx);
        self.git_panel.loading = true;
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let snapshot = workspace_tools::fetch_git_diff_blocking(
                &folder,
                host.as_deref(),
                filter.as_deref(),
                scope,
                commit_hash.as_deref(),
            );
            let _ = tx.send(snapshot);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn run_git_action(
        &mut self,
        action: &'static str,
        file_path: String,
        cx: &mut Context<Self>,
    ) {
        let folder = self.git_panel.folder.clone();
        let host = self.git_panel.ssh_host.clone();
        if folder.is_empty() {
            return;
        }
        let cache_key = workspace_tools::git_cache_key(host.as_deref(), &folder);
        self.git_status_cache.remove(&cache_key);
        self.git_panel.loading = true;
        self.git_panel.confirm_discard = None;
        self.git_panel.error = None;
        self.git_panel.notice = None;
        let filter = self.git_panel.selected_file.clone();
        let scope = self.git_panel.scope;
        let (tx, rx) = mpsc::channel();
        self.git_panel.rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let action_res =
                workspace_tools::run_git_file_action(&folder, host.as_deref(), action, &file_path);
            let mut snapshot = workspace_tools::fetch_git_diff_blocking(
                &folder,
                host.as_deref(),
                filter.as_deref(),
                scope,
                None,
            );
            if let Err(err) = action_res {
                snapshot.error = Some(err);
            }
            let _ = tx.send(snapshot);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn commit_git_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.git_panel.folder.is_empty() || self.git_panel.loading || self.git_panel.committing {
            return;
        }
        let message = self
            .git_panel
            .commit_input
            .read(cx)
            .value()
            .trim()
            .to_owned();
        if message.is_empty() {
            self.git_panel.error = Some("Введите сообщение коммита".into());
            cx.notify();
            return;
        }
        let has_staged = self.git_panel.files.iter().any(GitChangedFile::is_staged);
        if !has_staged {
            self.git_panel.error =
                Some("Нет файлов в Staged. Добавьте файлы (+) перед коммитом.".into());
            cx.notify();
            return;
        }
        let folder = self.git_panel.folder.clone();
        let host = self.git_panel.ssh_host.clone();
        let cache_key = workspace_tools::git_cache_key(host.as_deref(), &folder);
        self.git_status_cache.remove(&cache_key);
        self.git_panel.loading = true;
        self.git_panel.committing = true;
        self.git_panel.error = None;
        self.git_panel.notice = None;
        self.git_panel.selected_file = None;
        self.git_panel.commit_input.update(cx, |s, cx| {
            s.set_value(String::new(), window, cx);
        });
        let (tx, rx) = mpsc::channel();
        self.git_panel.rx = Some(rx);
        let wakeup = self.wakeup.clone();
        std::thread::spawn(move || {
            let commit_res = workspace_tools::run_git_commit(&folder, host.as_deref(), &message);
            let mut snapshot = workspace_tools::fetch_git_diff_blocking(
                &folder,
                host.as_deref(),
                None,
                GitDiffScope::All,
                None,
            );
            match commit_res {
                Ok(summary) => snapshot.notice = Some(format!("Коммит создан: {summary}")),
                Err(err) => snapshot.error = Some(err),
            }
            let _ = tx.send(snapshot);
            wakeup();
        });
        cx.notify();
    }

    pub(super) fn step_git_panel_selection(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.git_panel.open {
            return;
        }
        match self.git_panel.tab {
            GitPanelTab::Changes => {
                let query = self
                    .git_panel
                    .filter_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_lowercase();
                let mut ordered: Vec<(Option<String>, GitDiffScope)> =
                    vec![(None, GitDiffScope::All)];
                for f in self.git_panel.files.iter().filter(|f| {
                    f.is_staged() && (query.is_empty() || f.path.to_lowercase().contains(&query))
                }) {
                    ordered.push((Some(f.path.clone()), GitDiffScope::Staged));
                }
                for f in self.git_panel.files.iter().filter(|f| {
                    f.is_unstaged() && (query.is_empty() || f.path.to_lowercase().contains(&query))
                }) {
                    ordered.push((Some(f.path.clone()), GitDiffScope::Unstaged));
                }
                if ordered.len() <= 1 {
                    return;
                }
                let current_idx = ordered
                    .iter()
                    .position(|(p, s)| {
                        p == &self.git_panel.selected_file
                            && (p.is_none() || *s == self.git_panel.scope)
                    })
                    .or_else(|| {
                        ordered
                            .iter()
                            .position(|(p, _)| p == &self.git_panel.selected_file)
                    })
                    .unwrap_or(0);
                let next_idx = if forward {
                    (current_idx + 1) % ordered.len()
                } else {
                    (current_idx + ordered.len() - 1) % ordered.len()
                };
                let (next_file, next_scope) = ordered[next_idx].clone();
                self.git_panel.selected_file = next_file;
                self.git_panel.scope = next_scope;
                self.git_panel.confirm_discard = None;
                self.refresh_git_diff(cx);
            }
            GitPanelTab::History => {
                if self.git_panel.commits.is_empty() {
                    return;
                }
                let len = self.git_panel.commits.len();
                let current_idx = self
                    .git_panel
                    .selected_commit
                    .as_deref()
                    .and_then(|h| self.git_panel.commits.iter().position(|c| c.full_hash == h));
                let next_idx = match current_idx {
                    Some(i) if forward => (i + 1) % len,
                    Some(i) => (i + len - 1) % len,
                    None if forward => 0,
                    None => len - 1,
                };
                self.git_panel.selected_commit =
                    Some(self.git_panel.commits[next_idx].full_hash.clone());
                self.refresh_git_diff(cx);
            }
        }
    }

    fn render_file_row(
        &self,
        args: FileRowArgs<'_>,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let FileRowArgs {
            id_prefix,
            idx,
            file,
            is_staged_section,
            is_selected,
            confirming_discard,
        } = args;
        let path = file.path.clone();
        let (file_name, parent_dir) = split_file_path(&file.path);
        let badge = if is_staged_section {
            file.staged_badge()
        } else {
            file.unstaged_badge()
        };
        let b_color = badge_color(&badge, colors);
        let stage_path = file.path.clone();
        let discard_path = file.path.clone();
        let is_untracked = file.is_untracked();
        let added = file.added;
        let removed = file.removed;
        let target_scope = if is_staged_section {
            GitDiffScope::Staged
        } else {
            GitDiffScope::Unstaged
        };

        let mut row = div()
            .id(SharedString::from(format!("git-{id_prefix}-{idx}")))
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1p5()
            .when(is_selected, |s| s.bg(rgb(colors.selected)))
            .hover(|s| s.bg(rgb(colors.card)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.git_panel.selected_file = Some(path.clone());
                this.git_panel.scope = target_scope;
                this.git_panel.confirm_discard = None;
                this.refresh_git_diff(cx);
            }))
            .child(
                div()
                    .w(px(18.))
                    .flex_shrink_0()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(b_color))
                    .child(badge),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if is_selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_ellipsis()
                            .child(file_name.to_owned()),
                    )
                    .when_some(parent_dir, |col, dir| {
                        col.child(
                            div()
                                .text_size(px(10.))
                                .text_color(rgb(colors.muted))
                                .text_ellipsis()
                                .child(dir.to_owned()),
                        )
                    }),
            );

        if added > 0 || removed > 0 {
            row = row.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(10.))
                    .when(added > 0, |d| {
                        d.child(
                            div()
                                .text_color(rgb(colors.green))
                                .child(format!("+{added}")),
                        )
                    })
                    .when(removed > 0, |d| {
                        d.child(
                            div()
                                .text_color(rgb(colors.error_text))
                                .child(format!("-{removed}")),
                        )
                    }),
            );
        }

        if is_staged_section {
            row = row.child(
                div()
                    .id(SharedString::from(format!("git-staged-actions-{idx}")))
                    .flex_shrink_0()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Button::new(SharedString::from(format!("git-unstage-{idx}")))
                            .label("−")
                            .ghost()
                            .xsmall()
                            .tooltip("Убрать из Staged (Unstage)")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_git_action("unstage", stage_path.clone(), cx);
                            })),
                    ),
            );
        } else {
            row = row.child(
                div()
                    .id(SharedString::from(format!("git-unstaged-actions-{idx}")))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Button::new(SharedString::from(format!("git-stage-{idx}")))
                            .label("+")
                            .ghost()
                            .xsmall()
                            .tooltip("Добавить в Staged (Stage)")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_git_action("stage", stage_path.clone(), cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("git-discard-{idx}")))
                            .label(if confirming_discard {
                                "Точно?"
                            } else {
                                "↶"
                            })
                            .ghost()
                            .xsmall()
                            .text_color(rgb(if confirming_discard {
                                colors.error_text
                            } else {
                                colors.muted
                            }))
                            .tooltip(if is_untracked {
                                "Удалить неотслеживаемый файл (двойной клик для подтверждения)"
                            } else {
                                "Отменить изменения файла (двойной клик для подтверждения)"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.git_panel.confirm_discard.as_deref()
                                    == Some(discard_path.as_str())
                                {
                                    let action = if is_untracked {
                                        "discard_untracked"
                                    } else {
                                        "discard"
                                    };
                                    this.run_git_action(action, discard_path.clone(), cx);
                                } else {
                                    this.git_panel.confirm_discard = Some(discard_path.clone());
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }

        let menu_owner = cx.entity().downgrade();
        let menu_path = file.path.clone();
        row.context_menu(move |menu, _, _| {
            crate::ui::file_viewer::build_file_context_menu(
                menu,
                menu_owner.clone(),
                menu_path.clone(),
                None,
                true,
            )
        })
        .into_any_element()
    }

    fn render_native_diff(&self, colors: Palette, mono_font: SharedString) -> AnyElement {
        const MAX_RENDER_LINES: usize = 1500;
        let total_lines: usize = self
            .git_panel
            .parsed_diff
            .iter()
            .map(|s| s.lines.len())
            .sum();

        let mut container = div().flex().flex_col().gap_3().font_family(mono_font);

        let mut rendered = 0usize;
        for (sec_idx, section) in self.git_panel.parsed_diff.iter().enumerate() {
            if rendered >= MAX_RENDER_LINES {
                break;
            }
            let mut sec_box = div()
                .id(SharedString::from(format!("git-diff-sec-{sec_idx}")))
                .rounded_md()
                .border_1()
                .border_color(rgb(colors.border))
                .overflow_hidden()
                .flex()
                .flex_col();

            if !section.path.is_empty() {
                sec_box = sec_box.child(
                    div()
                        .px_3()
                        .py_1p5()
                        .bg(rgb(colors.panel))
                        .border_b_1()
                        .border_color(rgb(colors.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(colors.text))
                                .text_ellipsis()
                                .child(section.path.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .when(section.added > 0, |d| {
                                    d.child(
                                        div()
                                            .text_color(rgb(colors.green))
                                            .child(format!("+{}", section.added)),
                                    )
                                })
                                .when(section.removed > 0, |d| {
                                    d.child(
                                        div()
                                            .text_color(rgb(colors.error_text))
                                            .child(format!("-{}", section.removed)),
                                    )
                                }),
                        ),
                );
            }

            let sec_lang = lang_for_extension(&section.path);
            let mut lines_col = div().flex().flex_col().py_1();
            for line in &section.lines {
                if rendered >= MAX_RENDER_LINES {
                    break;
                }
                rendered += 1;
                match line.kind {
                    UnifiedDiffLineKind::HunkHeader => {
                        lines_col = lines_col.child(
                            div()
                                .px_3()
                                .py_1()
                                .bg(rgb(colors.cyan_bg))
                                .text_xs()
                                .text_color(rgb(colors.cyan))
                                .child(line.text.clone()),
                        );
                    }
                    UnifiedDiffLineKind::Meta => {
                        lines_col = lines_col.child(
                            div()
                                .px_3()
                                .py_0p5()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .child(line.text.clone()),
                        );
                    }
                    UnifiedDiffLineKind::Added
                    | UnifiedDiffLineKind::Removed
                    | UnifiedDiffLineKind::Context => {
                        let (row_bg, gutter_char, gutter_fg, text_fg) = match line.kind {
                            UnifiedDiffLineKind::Added => {
                                (Some(colors.green_bg), "+", colors.green, colors.text)
                            }
                            UnifiedDiffLineKind::Removed => {
                                (Some(colors.error_bg), "-", colors.error_text, colors.text)
                            }
                            _ => (None, " ", colors.muted, colors.text),
                        };
                        let old_str = line
                            .old_line
                            .map(|n| format!("{n:>4}"))
                            .unwrap_or_else(|| "    ".into());
                        let new_str = line
                            .new_line
                            .map(|n| format!("{n:>4}"))
                            .unwrap_or_else(|| "    ".into());
                        lines_col = lines_col.child(
                            div()
                                .px_2()
                                .py_0p5()
                                .when_some(row_bg, |el, bg| el.bg(rgb(bg)))
                                .flex()
                                .items_start()
                                .gap_2()
                                .text_xs()
                                .child(
                                    div()
                                        .w(px(34.))
                                        .flex_shrink_0()
                                        .text_right()
                                        .text_color(rgb(colors.muted))
                                        .child(old_str),
                                )
                                .child(
                                    div()
                                        .w(px(34.))
                                        .flex_shrink_0()
                                        .text_right()
                                        .text_color(rgb(colors.muted))
                                        .child(new_str),
                                )
                                .child(
                                    div()
                                        .w(px(12.))
                                        .flex_shrink_0()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(gutter_fg))
                                        .child(gutter_char),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .cursor_text()
                                        .text_color(rgb(text_fg))
                                        .child({
                                            let hl = highlight_lines(&line.text, sec_lang, colors)
                                                .into_iter()
                                                .next()
                                                .unwrap_or_default();
                                            let sel_id = SharedString::from(format!(
                                                "git-diff-line-{}-{rendered}",
                                                self.git_panel.diff_generation
                                            ));
                                            let mut sel = SelectableText::new(
                                                sel_id,
                                                line.text.clone(),
                                            )
                                            .document_order(2_000_000 + rendered as u64);
                                            if !hl.is_empty() {
                                                sel = sel.highlights(hl);
                                            }
                                            sel
                                        }),
                                ),
                        );
                    }
                }
            }
            sec_box = sec_box.child(lines_col);
            container = container.child(sec_box);
        }

        if total_lines > MAX_RENDER_LINES {
            container = container.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(colors.panel))
                    .text_xs()
                    .text_color(rgb(colors.muted))
                    .child(format!(
                        "Показано {MAX_RENDER_LINES} из {total_lines} строк. Выберите конкретный файл слева для полного просмотра."
                    )),
            );
        }

        container.into_any_element()
    }

    pub(super) fn render_git_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let mono_font = Theme::global(cx).mono_font_family.clone();
        let env_label = self
            .git_panel
            .ssh_host
            .as_ref()
            .map(|h| format!("SSH · {h} · {}", self.git_panel.folder))
            .unwrap_or_else(|| self.git_panel.folder.clone());
        let diff_copy = self.git_panel.diff.clone();
        let selected_file = self.git_panel.selected_file.clone();
        let selected_commit = self.git_panel.selected_commit.clone();
        let selected_entry = selected_file
            .as_deref()
            .and_then(|p| self.git_panel.files.iter().find(|f| f.path == p))
            .cloned();
        let is_local_git = self.git_panel.ssh_host.is_none();
        let git_folder_for_ide = self.git_panel.folder.clone();
        let editor_cmd_for_git = self.workspace.settings.editor_command.clone();
        let tab = self.git_panel.tab;
        let scope = self.git_panel.scope;
        let expanded = self.git_panel.expanded;
        let filter_query = self
            .git_panel
            .filter_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let commit_msg_non_empty = !self
            .git_panel
            .commit_input
            .read(cx)
            .value()
            .trim()
            .is_empty();

        let total_added: usize = self.git_panel.files.iter().map(|f| f.added).sum();
        let total_removed: usize = self.git_panel.files.iter().map(|f| f.removed).sum();
        let staged_files: Vec<GitChangedFile> = self
            .git_panel
            .files
            .iter()
            .filter(|f| {
                f.is_staged()
                    && (filter_query.is_empty() || f.path.to_lowercase().contains(&filter_query))
            })
            .cloned()
            .collect();
        let unstaged_files: Vec<GitChangedFile> = self
            .git_panel
            .files
            .iter()
            .filter(|f| {
                f.is_unstaged()
                    && (filter_query.is_empty() || f.path.to_lowercase().contains(&filter_query))
            })
            .cloned()
            .collect();
        let total_staged_count = self
            .git_panel
            .files
            .iter()
            .filter(|f| f.is_staged())
            .count();
        let total_unstaged_count = self
            .git_panel
            .files
            .iter()
            .filter(|f| f.is_unstaged())
            .count();

        let left_column: AnyElement = match tab {
            GitPanelTab::Changes => {
                let mut list =
                    div()
                        .id("git-files-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("git-file-all")
                                .px_2()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .when(selected_file.is_none(), |s| {
                                    s.bg(rgb(colors.selected)).font_weight(FontWeight::MEDIUM)
                                })
                                .hover(|s| s.bg(rgb(colors.card)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_panel.selected_file = None;
                                    this.git_panel.scope = GitDiffScope::All;
                                    this.git_panel.confirm_discard = None;
                                    this.refresh_git_diff(cx);
                                }))
                                .child(div().text_xs().child(format!(
                                    "Все изменения ({})",
                                    self.git_panel.files.len()
                                )))
                                .when(total_added > 0 || total_removed > 0, |row| {
                                    row.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .text_size(px(10.))
                                            .when(total_added > 0, |d| {
                                                d.child(
                                                    div()
                                                        .text_color(rgb(colors.green))
                                                        .child(format!("+{total_added}")),
                                                )
                                            })
                                            .when(total_removed > 0, |d| {
                                                d.child(
                                                    div()
                                                        .text_color(rgb(colors.error_text))
                                                        .child(format!("-{total_removed}")),
                                                )
                                            }),
                                    )
                                }),
                        );

                if !staged_files.is_empty() || total_staged_count > 0 {
                    list = list.child(
                        div()
                            .mt_2()
                            .px_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.green))
                                    .child(format!("STAGED ({total_staged_count})")),
                            )
                            .child(
                                Button::new("git-unstage-all")
                                    .label("Unstage all")
                                    .ghost()
                                    .xsmall()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_git_action("unstage_all", String::new(), cx);
                                    })),
                            ),
                    );
                    for (idx, file) in staged_files.iter().enumerate() {
                        let is_sel = selected_file.as_deref() == Some(file.path.as_str())
                            && scope == GitDiffScope::Staged;
                        list = list.child(self.render_file_row(
                            FileRowArgs {
                                id_prefix: "staged",
                                idx,
                                file,
                                is_staged_section: true,
                                is_selected: is_sel,
                                confirming_discard: false,
                            },
                            colors,
                            cx,
                        ));
                    }
                }

                if !unstaged_files.is_empty() || total_unstaged_count > 0 {
                    list = list.child(
                        div()
                            .mt_2()
                            .px_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(colors.warning))
                                    .child(format!("ИЗМЕНЕНИЯ ({total_unstaged_count})")),
                            )
                            .child(
                                Button::new("git-stage-all")
                                    .label("Stage all")
                                    .ghost()
                                    .xsmall()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_git_action("stage_all", String::new(), cx);
                                    })),
                            ),
                    );
                    for (idx, file) in unstaged_files.iter().enumerate() {
                        let is_sel = selected_file.as_deref() == Some(file.path.as_str())
                            && scope != GitDiffScope::Staged;
                        let confirming =
                            self.git_panel.confirm_discard.as_deref() == Some(file.path.as_str());
                        list = list.child(self.render_file_row(
                            FileRowArgs {
                                id_prefix: "unstaged",
                                idx,
                                file,
                                is_staged_section: false,
                                is_selected: is_sel,
                                confirming_discard: confirming,
                            },
                            colors,
                            cx,
                        ));
                    }
                }

                if self.git_panel.files.is_empty() && !self.git_panel.loading {
                    list = list.child(
                        div()
                            .px_2()
                            .py_3()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("Рабочая копия чиста"),
                    );
                }

                div()
                    .w(px(300.))
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(rgb(colors.border))
                    .pr_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Input::new(&self.git_panel.filter_input).small())
                    .child(list)
                    .child(
                        div()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(colors.border))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(Input::new(&self.git_panel.commit_input).small())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("git-commit-btn")
                                            .label(if self.git_panel.committing {
                                                "Коммитим…"
                                            } else {
                                                "Commit"
                                            })
                                            .primary()
                                            .small()
                                            .flex_1()
                                            .disabled(
                                                total_staged_count == 0
                                                    || !commit_msg_non_empty
                                                    || self.git_panel.loading,
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.commit_git_changes(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("git-gen-commit-msg")
                                            .label("AI")
                                            .ghost()
                                            .small()
                                            .tooltip("Попросить агента написать сообщение коммита")
                                            .disabled(
                                                self.workspace.selected_chat.is_none()
                                                    || self.git_panel.files.is_empty(),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let prompt = "Напиши короткое, точное commit message (в стиле Conventional Commits) для текущих staged/незафиксированных изменений в git.".to_owned();
                                                this.git_panel.open = false;
                                                this.composer.update(cx, |s, cx| {
                                                    s.set_value(prompt.clone(), window, cx);
                                                    s.focus(window, cx);
                                                });
                                                if let Some(cid) =
                                                    this.workspace.selected_chat.clone()
                                                    && let Some(c) = this
                                                        .workspace
                                                        .chats
                                                        .iter_mut()
                                                        .find(|c| c.id == cid)
                                                {
                                                    c.draft = prompt;
                                                }
                                                this.dirty = true;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            GitPanelTab::History => {
                let mut list = div()
                    .id("git-history-list")
                    .w(px(300.))
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(rgb(colors.border))
                    .pr_3()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1();

                if self.git_panel.commits.is_empty() && !self.git_panel.loading {
                    list = list.child(
                        div()
                            .p_2()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("История коммитов пуста"),
                    );
                }

                for (idx, commit) in self.git_panel.commits.clone().into_iter().enumerate() {
                    let is_sel = selected_commit.as_deref() == Some(commit.full_hash.as_str());
                    let full_hash = commit.full_hash.clone();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("git-commit-{idx}")))
                            .px_2()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .when(is_sel, |s| s.bg(rgb(colors.selected)))
                            .hover(|s| s.bg(rgb(colors.card)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.git_panel.selected_commit = Some(full_hash.clone());
                                this.refresh_git_diff(cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_ellipsis()
                                    .child(commit.subject),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .text_size(px(10.))
                                    .text_color(rgb(colors.muted))
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_color(rgb(colors.cyan))
                                            .child(commit.hash),
                                    )
                                    .child(div().flex_1().min_w_0().text_ellipsis().child(
                                        format!("{} · {}", commit.author, commit.relative_date),
                                    )),
                            ),
                    );
                }
                list.into_any_element()
            }
        };

        let diff_title = match tab {
            GitPanelTab::Changes => selected_file
                .clone()
                .unwrap_or_else(|| "Все изменения".into()),
            GitPanelTab::History => selected_commit
                .as_deref()
                .and_then(|h| self.git_panel.commits.iter().find(|c| c.full_hash == h))
                .map(|c| format!("{} — {}", c.hash, c.subject))
                .unwrap_or_else(|| "Выберите коммит слева".into()),
        };

        let diff_body = if self.git_panel.loading {
            div()
                .p_4()
                .text_sm()
                .text_color(rgb(colors.muted))
                .child("Загружаем git diff…")
                .into_any_element()
        } else if self.git_panel.parsed_diff.is_empty() {
            let empty_msg = if tab == GitPanelTab::History && selected_commit.is_none() {
                "Выберите коммит из списка слева, чтобы посмотреть его изменения."
            } else if scope == GitDiffScope::Staged {
                "Нет изменений в Staged."
            } else if scope == GitDiffScope::Unstaged {
                "Нет незафиксированных правок в рабочей копии."
            } else {
                "Нет незафиксированных текстовых изменений."
            };
            div()
                .p_4()
                .text_sm()
                .text_color(rgb(colors.muted))
                .child(empty_msg)
                .into_any_element()
        } else {
            self.render_native_diff(colors, mono_font.clone())
        };

        let branch_badge = self.git_panel.status.clone().map(|st| {
            let mut pill = div()
                .px_2()
                .py_0p5()
                .rounded_md()
                .bg(rgb(colors.card))
                .border_1()
                .border_color(rgb(colors.border))
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(colors.text))
                        .child(format!("⎇ {}", st.branch)),
                );
            if st.ahead > 0 {
                pill = pill.child(
                    div()
                        .text_color(rgb(colors.green))
                        .child(format!("↑{}", st.ahead)),
                );
            }
            if st.behind > 0 {
                pill = pill.child(
                    div()
                        .text_color(rgb(colors.warning))
                        .child(format!("↓{}", st.behind)),
                );
            }
            pill
        });

        let mut dialog = div()
            .id("git-panel-dialog")
            .occlude()
            .w_full()
            .h_full()
            .when(!expanded, |d| d.max_w(px(1360.)).max_h(px(860.)))
            .p_4()
            .rounded_2xl()
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(colors.elevated), 0.0),
                linear_color_stop(rgb(colors.card), 1.0),
            ))
            .border_1()
            .border_color(rgb(colors.border))
            .shadow_2xl()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child("Git"),
                                            )
                                            .when_some(branch_badge, |row, pill| row.child(pill)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.muted))
                                            .text_ellipsis()
                                            .child(env_label),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .p_0p5()
                                    .rounded_md()
                                    .bg(rgb(colors.card))
                                    .child(
                                        Button::new("git-tab-changes")
                                            .label(format!(
                                                "Изменения ({})",
                                                self.git_panel.files.len()
                                            ))
                                            .ghost()
                                            .xsmall()
                                            .when(tab == GitPanelTab::Changes, |b| {
                                                b.bg(rgb(colors.selected))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.git_panel.tab != GitPanelTab::Changes {
                                                    this.git_panel.tab = GitPanelTab::Changes;
                                                    this.refresh_git_diff(cx);
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("git-tab-history")
                                            .label(format!(
                                                "История ({})",
                                                self.git_panel.commits.len()
                                            ))
                                            .ghost()
                                            .xsmall()
                                            .when(tab == GitPanelTab::History, |b| {
                                                b.bg(rgb(colors.selected))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.git_panel.tab != GitPanelTab::History {
                                                    this.git_panel.tab = GitPanelTab::History;
                                                    if this.git_panel.selected_commit.is_none()
                                                        && let Some(first) =
                                                            this.git_panel.commits.first()
                                                    {
                                                        this.git_panel.selected_commit =
                                                            Some(first.full_hash.clone());
                                                    }
                                                    this.refresh_git_diff(cx);
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .when_some(selected_entry.clone(), |row, entry| {
                                let open_path = entry.path.clone();
                                let open_folder = git_folder_for_ide.clone();
                                let open_editor = editor_cmd_for_git.clone();
                                row.when(is_local_git && tab == GitPanelTab::Changes, |r| {
                                    r.child(
                                        Button::new("git-open-file-ide")
                                            .label("IDE")
                                            .ghost()
                                            .small()
                                            .tooltip("Открыть файл в редакторе")
                                            .on_click(move |_, _, _| {
                                                workspace_tools::open_file_in_editor(
                                                    &open_folder,
                                                    &open_path,
                                                    &open_editor,
                                                );
                                            }),
                                    )
                                })
                            })
                            .child(
                                Button::new("git-ask-review")
                                    .label("Проверить агентом")
                                    .primary()
                                    .small()
                                    .disabled(self.workspace.selected_chat.is_none())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let prompt = if this.git_panel.tab == GitPanelTab::History
                                            && let Some(hash) = &this.git_panel.selected_commit
                                        {
                                            format!(
                                                "Проверь коммит {hash} (git show {hash}) на баги, крайние случаи и качество кода."
                                            )
                                        } else if let Some(file) = &this.git_panel.selected_file {
                                            format!(
                                                "Проверь изменения в файле @{file} (git diff) на баги, крайние случаи и качество кода."
                                            )
                                        } else {
                                            "Проверь текущие изменения (git diff) на баги, регрессии и качество кода.".into()
                                        };
                                        this.git_panel.open = false;
                                        this.composer.update(cx, |s, cx| {
                                            s.set_value(prompt.clone(), window, cx);
                                            s.focus(window, cx);
                                        });
                                        if let Some(cid) = this.workspace.selected_chat.clone()
                                            && let Some(c) = this
                                                .workspace
                                                .chats
                                                .iter_mut()
                                                .find(|c| c.id == cid)
                                        {
                                            c.draft = prompt;
                                        }
                                        this.dirty = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("git-copy-diff")
                                    .icon(IconName::Copy)
                                    .ghost()
                                    .small()
                                    .tooltip("Копировать diff")
                                    .disabled(diff_copy.is_empty())
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            diff_copy.clone(),
                                        ));
                                    }),
                            )
                            .child(
                                Button::new("git-refresh")
                                    .icon(IconName::RefreshCw)
                                    .ghost()
                                    .small()
                                    .tooltip("Обновить")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_git_diff(cx);
                                    })),
                            )
                            .child(
                                Button::new("git-expand")
                                    .label(if expanded { "⤡" } else { "⤢" })
                                    .ghost()
                                    .small()
                                    .tooltip(if expanded {
                                        "Обычный размер"
                                    } else {
                                        "На всё окно"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.git_panel.expanded = !this.git_panel.expanded;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("git-close")
                                    .label("×")
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        TextSelection::clear(window, cx);
                                        this.git_panel.open = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );

        if let Some(err) = self.git_panel.error.clone() {
            dialog = dialog.child(
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .bg(rgb(colors.error_bg))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(colors.error_text))
                            .child(err),
                    )
                    .child(
                        Button::new("git-dismiss-error")
                            .label("×")
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git_panel.error = None;
                                cx.notify();
                            })),
                    ),
            );
        } else if let Some(notice) = self.git_panel.notice.clone() {
            dialog = dialog.child(
                div()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .bg(rgb(colors.green_bg))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(colors.green))
                            .child(notice),
                    )
                    .child(
                        Button::new("git-dismiss-notice")
                            .label("×")
                            .ghost()
                            .xsmall()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git_panel.notice = None;
                                cx.notify();
                            })),
                    ),
            );
        }

        let diff_header = div()
            .pb_2()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(colors.text))
                    .text_ellipsis()
                    .child(diff_title),
            )
            .when(tab == GitPanelTab::Changes, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("git-scope-all")
                                .label("Все")
                                .ghost()
                                .xsmall()
                                .when(scope == GitDiffScope::All, |b| b.bg(rgb(colors.selected)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_panel.scope = GitDiffScope::All;
                                    this.refresh_git_diff(cx);
                                })),
                        )
                        .child(
                            Button::new("git-scope-staged")
                                .label("Staged")
                                .ghost()
                                .xsmall()
                                .when(scope == GitDiffScope::Staged, |b| {
                                    b.bg(rgb(colors.selected))
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_panel.scope = GitDiffScope::Staged;
                                    this.refresh_git_diff(cx);
                                })),
                        )
                        .child(
                            Button::new("git-scope-unstaged")
                                .label("Working")
                                .ghost()
                                .xsmall()
                                .when(scope == GitDiffScope::Unstaged, |b| {
                                    b.bg(rgb(colors.selected))
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.git_panel.scope = GitDiffScope::Unstaged;
                                    this.refresh_git_diff(cx);
                                })),
                        ),
                )
            });

        dialog = dialog.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap_3()
                .child(left_column)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(diff_header)
                        .child({
                            let diff_menu_owner = cx.entity().downgrade();
                            let diff_menu_full = self.git_panel.diff.clone();
                            div()
                                .id("git-diff-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .p_2()
                                .rounded_lg()
                                .bg(rgb(colors.card))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        this.focus_handle.focus(window, cx);
                                    }),
                                )
                                .context_menu(move |mut menu, window, cx| {
                                    let selected = TextSelection::selected_text(window, cx)
                                        .trim()
                                        .to_string();
                                    if !selected.is_empty() {
                                        let o_sel = diff_menu_owner.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new("Копировать")
                                                .icon(IconName::Copy)
                                                .on_click(move |_, window, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(selected.clone()),
                                                    );
                                                    let _ = o_sel.update(cx, |this, cx| {
                                                        this.show_toast(
                                                            "Текст скопирован",
                                                            false,
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                        );
                                    }
                                    if !diff_menu_full.is_empty() {
                                        let o_all = diff_menu_owner.clone();
                                        let full = diff_menu_full.clone();
                                        menu = menu.item(
                                            PopupMenuItem::new("Копировать весь diff")
                                                .icon(IconName::Copy)
                                                .on_click(move |_, window, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(full.clone()),
                                                    );
                                                    let _ = o_all.update(cx, |this, cx| {
                                                        this.show_toast(
                                                            "Diff скопирован",
                                                            false,
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }),
                                        );
                                    }
                                    menu
                                })
                                .child(diff_body)
                        }),
                ),
        );

        div()
            .id("git-panel-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .when(expanded, |d| d.p_2())
            .when(!expanded, |d| d.p_6())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                TextSelection::clear(window, cx);
                this.git_panel.open = false;
                cx.notify();
            }))
            .child(dialog)
            .into_any_element()
    }
}
