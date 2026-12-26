use super::*;
use gpui_kit::assets::IconName;

#[derive(Clone)]
enum PaletteAction {
    SelectChat(String),
    OpenComposer,
    JumpAttention,
    NewChat,
    NewQuickChat,
    NewProject,
    NewGroup,
    ToggleTheme,
    OpenProjects,
    OpenOverview,
    OpenFile(String),
    OpenFilePicker,
    ToggleZenMode,
    OpenShortcuts,
    CollapseOldTurns,
    ExpandAllTurns,
    FindInChat,
    ExportChat(String),
    RefreshQuota,
    OpenSettings,
    OpenGitDiff,
    OpenExplorer,
    OpenTerminal,
    OpenEditor,
    OpenSkills,
    ImportCodex,
    CopyAgyPath,
    SetConfig {
        chat_id: String,
        config_id: String,
        value: String,
    },
}

#[derive(Clone)]
struct PaletteEntry {
    title: String,
    subtitle: String,
    badge: Option<String>,
    action: PaletteAction,
}

impl Shell {
    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            .cloned()
            && !chat.folders.is_empty()
        {
            let key = Self::file_index_cache_key(chat.ssh_host.as_deref(), &chat.folders);
            self.ensure_file_index(&key, &chat.folders, chat.ssh_host.as_deref());
        }
        self.palette_open = true;
        self.palette_selected = 0;
        self.palette_scroll.scroll_to_item(0);
        self.palette_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_open = false;
        if self.composer_popup_open {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.selected_chat.is_none() {
            return;
        }
        self.find_open = true;
        self.find_cursor = 0;
        self.find_input
            .update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        if self.composer_popup_open {
            self.composer
                .update(cx, |state, cx| state.focus(window, cx));
        } else {
            self.focus_handle.focus(window, cx);
        }
        cx.notify();
    }

    fn palette_entries(&self, query: &str) -> Vec<PaletteEntry> {
        let raw = query.trim();
        let (mode, inner) = if let Some(rest) = raw.strip_prefix('@') {
            ('@', rest.trim().to_lowercase())
        } else if let Some(rest) = raw.strip_prefix('#') {
            ('#', rest.trim().to_lowercase())
        } else if let Some(rest) = raw.strip_prefix('>') {
            ('>', rest.trim().to_lowercase())
        } else {
            (' ', raw.to_lowercase())
        };
        let q = inner;
        let mut entries = Vec::new();

        if mode == '@' {
            for rel in self.file_viewer_candidates(&q).into_iter().take(24) {
                let name = std::path::Path::new(&rel)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rel.clone());
                entries.push(PaletteEntry {
                    title: name,
                    subtitle: rel.clone(),
                    badge: Some("файл".into()),
                    action: PaletteAction::OpenFile(rel),
                });
            }
            return entries;
        }

        if mode == '#' {
            for project in &self.workspace.projects {
                if !q.is_empty() && !project.name.to_lowercase().contains(&q) {
                    continue;
                }
                let latest_chat = self
                    .workspace
                    .chats
                    .iter()
                    .filter(|c| c.project_id == project.id && !c.archived)
                    .max_by_key(|c| c.activity_at());
                let Some(chat) = latest_chat else {
                    continue;
                };
                entries.push(PaletteEntry {
                    title: project.name.clone(),
                    subtitle: chat.title.clone(),
                    badge: Some("проект".into()),
                    action: PaletteAction::SelectChat(chat.id.clone()),
                });
            }
            entries.truncate(24);
            return entries;
        }

        // Quick commands
        let mut commands = vec![
            PaletteEntry {
                title: "Перейти к чату, требующему внимания".into(),
                subtitle: "Открыть следующий чат с запросом разрешения или новым ответом".into(),
                badge: Some("Alt+A".into()),
                action: PaletteAction::JumpAttention,
            },
            PaletteEntry {
                title: "Новый чат".into(),
                subtitle: "Создать чат в текущем проекте".into(),
                badge: Some("Ctrl+N".into()),
                action: PaletteAction::NewChat,
            },
            PaletteEntry {
                title: "Новый чат без проекта".into(),
                subtitle: "Создать быстрый чат в разделе «Без проекта»".into(),
                badge: None,
                action: PaletteAction::NewQuickChat,
            },
            PaletteEntry {
                title: "Создать проект".into(),
                subtitle: "Добавить локальную папку или SSH-сервер".into(),
                badge: None,
                action: PaletteAction::NewProject,
            },
            PaletteEntry {
                title: "Создать группу".into(),
                subtitle: "Сгруппировать проекты в боковой панели".into(),
                badge: None,
                action: PaletteAction::NewGroup,
            },
            PaletteEntry {
                title: if self.workspace.light_theme {
                    "Включить тёмную тему (Graphite)".into()
                } else {
                    "Включить светлую тему (Бумага)".into()
                },
                subtitle: "Переключить оформление интерфейса".into(),
                badge: None,
                action: PaletteAction::ToggleTheme,
            },
            PaletteEntry {
                title: "Проекты и чаты".into(),
                subtitle: "Открыть список проектов, групп и чатов".into(),
                badge: Some("Ctrl+P".into()),
                action: PaletteAction::OpenProjects,
            },
            PaletteEntry {
                title: "Обзор пространства (главная)".into(),
                subtitle: "Перейти на стартовую страницу с проектами и активными агентами".into(),
                badge: Some("Ctrl+Shift+H".into()),
                action: PaletteAction::OpenOverview,
            },
            PaletteEntry {
                title: "Режим чтения (Zen Mode)".into(),
                subtitle: "Скрыть верхнюю и нижнюю панели для максимального фокуса".into(),
                badge: Some("F11".into()),
                action: PaletteAction::ToggleZenMode,
            },
            PaletteEntry {
                title: "Горячие клавиши".into(),
                subtitle: "Показать шпаргалку по всем комбинациям Quasar".into(),
                badge: Some("?".into()),
                action: PaletteAction::OpenShortcuts,
            },
            PaletteEntry {
                title: "Обновить лимиты аккаунта".into(),
                subtitle: "Запросить актуальный остаток через agy usage".into(),
                badge: None,
                action: PaletteAction::RefreshQuota,
            },
            PaletteEntry {
                title: "Импортировать чаты из Codex…".into(),
                subtitle: "Выбрать и перенести диалоги из локальной папки .codex".into(),
                badge: None,
                action: PaletteAction::ImportCodex,
            },
            PaletteEntry {
                title: "Настройки Quasar".into(),
                subtitle: "Шрифт, IDE, терминал, уведомления, шаблоны, копия БД".into(),
                badge: None,
                action: PaletteAction::OpenSettings,
            },
        ];
        if let Some(chat_id) = &self.workspace.selected_chat {
            let active_chat = self.workspace.chats.iter().find(|c| &c.id == chat_id);
            let is_local_folder =
                active_chat.is_some_and(|c| c.ssh_host.is_none() && !c.folders.is_empty());
            commands.push(PaletteEntry {
                title: "Написать сообщение".into(),
                subtitle: "Открыть окно ввода (Composer)".into(),
                badge: Some("Ctrl+L".into()),
                action: PaletteAction::OpenComposer,
            });
            if is_local_folder {
                commands.push(PaletteEntry {
                    title: "Открыть файл проекта".into(),
                    subtitle: "Быстрый поиск и предпросмотр файла внутри Quasar".into(),
                    badge: Some("Ctrl+O".into()),
                    action: PaletteAction::OpenFilePicker,
                });
                commands.push(PaletteEntry {
                    title: "Открыть папку в Проводнике".into(),
                    subtitle: "Показать рабочую папку текущего чата".into(),
                    badge: None,
                    action: PaletteAction::OpenExplorer,
                });
                commands.push(PaletteEntry {
                    title: "Открыть терминал в папке проекта".into(),
                    subtitle: "Запустить терминал в директории текущего чата".into(),
                    badge: Some(">_".into()),
                    action: PaletteAction::OpenTerminal,
                });
                commands.push(PaletteEntry {
                    title: "Открыть проект в редакторе (IDE)".into(),
                    subtitle: "Открыть папку текущего чата в настроенном редакторе".into(),
                    badge: Some("IDE".into()),
                    action: PaletteAction::OpenEditor,
                });
            }
            commands.push(PaletteEntry {
                title: "Открыть Git Diff".into(),
                subtitle: "Посмотреть изменённые файлы и diff текущего проекта".into(),
                badge: None,
                action: PaletteAction::OpenGitDiff,
            });
            commands.push(PaletteEntry {
                title: "Открыть скиллы".into(),
                subtitle: "Просмотр, создание и вставка глобальных и проектных скиллов".into(),
                badge: None,
                action: PaletteAction::OpenSkills,
            });
            commands.push(PaletteEntry {
                title: "Найти в текущем чате".into(),
                subtitle: "Поиск по сообщениям открытого чата".into(),
                badge: Some("Ctrl+F".into()),
                action: PaletteAction::FindInChat,
            });
            commands.push(PaletteEntry {
                title: "Свернуть старые ответы".into(),
                subtitle: "Оставить развёрнутыми только 2 последних ответа агента".into(),
                badge: None,
                action: PaletteAction::CollapseOldTurns,
            });
            commands.push(PaletteEntry {
                title: "Развернуть все ответы".into(),
                subtitle: "Показать все свёрнутые ответы агента в этом чате".into(),
                badge: None,
                action: PaletteAction::ExpandAllTurns,
            });
            commands.push(PaletteEntry {
                title: "Экспорт текущего чата в Markdown".into(),
                subtitle: "Сохранить историю чата в файл .md".into(),
                badge: None,
                action: PaletteAction::ExportChat(chat_id.clone()),
            });
            commands.push(PaletteEntry {
                title: "Скопировать путь agy".into(),
                subtitle: "Скопировать путь к исполняемому файлу агента".into(),
                badge: None,
                action: PaletteAction::CopyAgyPath,
            });
            if let Some(live) = self.agents.get(chat_id)
                && !live.busy
                && !live.connecting
                && !live.config_pending
            {
                for control in &live.config {
                    if !matches!(control.category.as_str(), "model" | "thought_level") {
                        continue;
                    }
                    let prefix = if control.category == "model" {
                        "Модель"
                    } else {
                        "Сложность"
                    };
                    for choice in &control.options {
                        let label = chat::config_label(&control.category, choice);
                        let is_current = choice.value == control.current_value;
                        commands.push(PaletteEntry {
                            title: format!("{prefix}: {label}"),
                            subtitle: if is_current {
                                "Текущее значение в открытом чате".into()
                            } else {
                                "Переключить настройку открытого чата".into()
                            },
                            badge: is_current.then(|| "активна".into()),
                            action: PaletteAction::SetConfig {
                                chat_id: chat_id.clone(),
                                config_id: control.id.clone(),
                                value: choice.value.clone(),
                            },
                        });
                    }
                }
            }
        }
        for cmd in commands {
            if q.is_empty()
                || cmd.title.to_lowercase().contains(&q)
                || cmd.subtitle.to_lowercase().contains(&q)
            {
                entries.push(cmd);
            }
        }

        if mode == '>' {
            entries.truncate(24);
            return entries;
        }

        // Chats sorted by recent activity
        let mut chats = self.workspace.chats.clone();
        chats.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.activity_at().cmp(&a.activity_at()))
        });
        for chat in chats {
            let project_name = self
                .workspace
                .projects
                .iter()
                .find(|p| p.id == chat.project_id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            if !q.is_empty()
                && !chat.title.to_lowercase().contains(&q)
                && !project_name.to_lowercase().contains(&q)
                && !self.workspace.chat_matches_query(&chat, &q)
            {
                continue;
            }
            let badge = self.agents.get(&chat.id).and_then(|live| {
                if !live.permissions.is_empty() {
                    Some("⚠ разрешение".into())
                } else if live.busy {
                    Some("работает".into())
                } else if live.unread {
                    Some("новый ответ".into())
                } else {
                    None
                }
            });
            entries.push(PaletteEntry {
                title: chat.title,
                subtitle: project_name,
                badge,
                action: PaletteAction::SelectChat(chat.id),
            });
        }
        entries.truncate(24);
        entries
    }

    fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        match action {
            PaletteAction::SelectChat(id) => self.select_chat(&id, window, cx),
            PaletteAction::OpenComposer => self.open_composer_popup(window, cx),
            PaletteAction::JumpAttention => {
                self.jump_to_attention_chat(window, cx);
            }
            PaletteAction::NewChat => self.new_chat_in_active_project(window, cx),
            PaletteAction::NewQuickChat => self.new_quick_chat(window, cx),
            PaletteAction::NewProject => self.edit(EditKind::Project(None), window, cx),
            PaletteAction::NewGroup => self.edit(EditKind::Group(None), window, cx),
            PaletteAction::ToggleTheme => {
                self.workspace.light_theme = !self.workspace.light_theme;
                appearance::apply(self.workspace.light_theme, cx);
                self.save();
                cx.notify();
            }
            PaletteAction::OpenProjects => self.open_projects_popup(window, cx),
            PaletteAction::OpenOverview => self.open_overview(window, cx),
            PaletteAction::OpenFile(rel) => self.open_file_preview(&rel, None, window, cx),
            PaletteAction::OpenFilePicker => self.open_file_picker(window, cx),
            PaletteAction::ToggleZenMode => {
                self.zen_mode = !self.zen_mode;
                cx.notify();
            }
            PaletteAction::OpenShortcuts => {
                self.shortcuts_open = true;
                cx.notify();
            }
            PaletteAction::CollapseOldTurns => {
                if let Some(id) = self.workspace.selected_chat.clone() {
                    self.collapse_old_turns(&id, cx);
                }
            }
            PaletteAction::ExpandAllTurns => {
                if let Some(id) = self.workspace.selected_chat.clone() {
                    self.expand_all_turns(&id, cx);
                }
            }
            PaletteAction::FindInChat => self.open_find(window, cx),
            PaletteAction::ExportChat(id) => self.export_chat(&id, cx),
            PaletteAction::RefreshQuota => self.refresh_quota(cx),
            PaletteAction::OpenSettings => self.open_settings(window, cx),
            PaletteAction::OpenSkills => self.open_skills_panel(window, cx),
            PaletteAction::ImportCodex => self.open_codex_import(window, cx),
            PaletteAction::OpenGitDiff => {
                if let Some(chat) = self
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
                    .cloned()
                    && let Some(folder) = chat.folders.first().cloned()
                {
                    self.open_git_diff(folder, chat.ssh_host, cx);
                }
            }
            PaletteAction::OpenExplorer => {
                if let Some(folder) = self
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
                    .filter(|c| c.ssh_host.is_none())
                    .and_then(|c| c.folders.first())
                {
                    workspace_tools::open_in_explorer(folder);
                }
            }
            PaletteAction::OpenTerminal => {
                if let Some(folder) = self
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
                    .filter(|c| c.ssh_host.is_none())
                    .and_then(|c| c.folders.first())
                {
                    workspace_tools::open_in_terminal(
                        folder,
                        &self.workspace.settings.terminal_command,
                    );
                }
            }
            PaletteAction::OpenEditor => {
                if let Some(folder) = self
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
                    .filter(|c| c.ssh_host.is_none())
                    .and_then(|c| c.folders.first())
                {
                    workspace_tools::open_in_editor(
                        folder,
                        &self.workspace.settings.editor_command,
                    );
                }
            }
            PaletteAction::CopyAgyPath => {
                let path = self
                    .workspace
                    .selected_chat
                    .as_ref()
                    .and_then(|id| self.agents.get(id))
                    .and_then(|a| a.executable_path.clone())
                    .unwrap_or_else(|| self.local_agy.to_string_lossy().into());
                cx.write_to_clipboard(ClipboardItem::new_string(path));
                self.show_toast("Путь к agy скопирован", false, window, cx);
            }
            PaletteAction::SetConfig {
                chat_id,
                config_id,
                value,
            } => {
                self.change_config(&chat_id, config_id, value, cx);
            }
        }
    }

    fn mru_chat_order(&self) -> Vec<String> {
        let mut order: Vec<String> = self
            .recent_chats
            .iter()
            .filter(|id| {
                self.workspace
                    .chats
                    .iter()
                    .any(|c| &c.id == *id && !c.archived)
            })
            .cloned()
            .collect();
        let mut extra = self.workspace.chats.clone();
        extra.sort_by_key(|a| std::cmp::Reverse(a.activity_at()));
        for chat in extra {
            if !chat.archived && !order.contains(&chat.id) {
                order.push(chat.id);
            }
        }
        order.truncate(8);
        order
    }

    pub(super) fn switch_recent_chat(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let order = self.mru_chat_order();
        if order.len() < 2 {
            return;
        }
        if !self.switcher_open {
            self.switcher_open = true;
            self.switcher_selected = if reverse { order.len() - 1 } else { 1 };
        } else if reverse {
            self.switcher_selected = if self.switcher_selected == 0 {
                order.len() - 1
            } else {
                self.switcher_selected - 1
            };
        } else {
            self.switcher_selected = (self.switcher_selected + 1) % order.len();
        }
        cx.notify();
    }

    pub(super) fn close_mru_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher_open = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn render_mru_switcher(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let order = self.mru_chat_order();
        let selected = if order.is_empty() {
            0
        } else {
            self.switcher_selected.min(order.len() - 1)
        };
        let mut list = div().flex().flex_col().gap_1();
        for (idx, chat_id) in order.into_iter().enumerate() {
            let Some(chat) = self
                .workspace
                .chats
                .iter()
                .find(|c| c.id == chat_id)
                .cloned()
            else {
                continue;
            };
            let proj = self
                .workspace
                .projects
                .iter()
                .find(|p| p.id == chat.project_id)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let live = self.agents.get(&chat_id);
            let perm = live.is_some_and(|a| !a.permissions.is_empty());
            let busy = live.is_some_and(|a| a.busy);
            let unread = live.is_some_and(|a| a.unread);
            let dot = if perm {
                colors.warning
            } else if busy {
                colors.brand
            } else if unread {
                colors.green
            } else {
                colors.border
            };
            let is_sel = idx == selected;
            let open_id = chat_id.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("mru-item-{idx}")))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .when(is_sel, |s| {
                        s.bg(rgb(colors.selected))
                            .border_1()
                            .border_color(rgb(colors.brand))
                    })
                    .hover(|s| s.bg(rgb(colors.selected)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switcher_open = false;
                        this.select_chat(&open_id, window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .flex_1()
                            .child(div().size(px(7.)).rounded_full().bg(rgb(dot)))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(colors.text))
                                    .text_ellipsis()
                                    .child(chat.title),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(proj),
                    ),
            );
        }
        div()
            .id("mru-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(120.))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_mru_switcher(window, cx);
            }))
            .child(
                div()
                    .id("mru-dialog")
                    .occlude()
                    .w(px(480.))
                    .max_w_full()
                    .rounded_2xl()
                    .overflow_hidden()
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
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_4()
                            .py_2p5()
                            .bg(rgb(colors.panel))
                            .border_b_1()
                            .border_color(rgb(colors.border_subtle))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(colors.muted))
                            .child("НЕДАВНИЕ ЧАТЫ"),
                    )
                    .child(div().p_2().child(list))
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(colors.panel))
                            .border_t_1()
                            .border_color(rgb(colors.border_subtle))
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child(
                                "Ctrl+Tab — далее · ↑↓ — выбор · Enter — открыть · Esc — закрыть",
                            ),
                    )
                    .with_animation(
                        "mru-enter",
                        Animation::new(Duration::from_millis(120)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.4 + 0.6 * delta),
                    ),
            )
            .into_any_element()
    }

    fn step_user_message(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        if self.workspace.selected_chat.is_none() {
            return false;
        }
        let items = self.selected_display_items();
        let indices: Vec<usize> = items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                ChatDisplayItem::Message(m) if m.role == "user" => Some(idx),
                _ => None,
            })
            .collect();
        if indices.is_empty() {
            return false;
        }
        let current_top = self.scroller.read(cx).logical_scroll_top().item_ix;
        let target = if forward {
            indices
                .iter()
                .copied()
                .find(|&idx| idx > current_top)
                .unwrap_or(*indices.last().unwrap_or(&0))
        } else {
            indices
                .iter()
                .rev()
                .copied()
                .find(|&idx| idx < current_top)
                .unwrap_or(*indices.first().unwrap_or(&0))
        };
        self.scroller
            .update(cx, |s, cx| s.scroll_to_item(target, cx));
        cx.notify();
        true
    }

    pub(super) fn jump_to_attention_chat(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.workspace.selected_chat.as_deref();
        // Priority 1: chats waiting for tool permission approval
        let perm_target = self
            .workspace
            .chats
            .iter()
            .find(|c| {
                Some(c.id.as_str()) != current
                    && self
                        .agents
                        .get(&c.id)
                        .is_some_and(|a| !a.permissions.is_empty())
            })
            .map(|c| c.id.clone());
        // Priority 2: chats with unread agent responses
        let unread_target = perm_target.or_else(|| {
            self.workspace
                .chats
                .iter()
                .find(|c| {
                    Some(c.id.as_str()) != current
                        && self.agents.get(&c.id).is_some_and(|a| a.unread)
                })
                .map(|c| c.id.clone())
        });
        // Priority 3: chats currently busy working (when no permission/unread needs action)
        let target = unread_target.or_else(|| {
            self.workspace
                .chats
                .iter()
                .find(|c| {
                    Some(c.id.as_str()) != current && self.agents.get(&c.id).is_some_and(|a| a.busy)
                })
                .map(|c| c.id.clone())
        });
        if let Some(id) = target {
            self.select_chat(&id, window, cx);
            true
        } else {
            false
        }
    }

    pub(super) fn handle_global_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        if ctrl {
            match key {
                "k" => {
                    if self.palette_open {
                        self.close_palette(window, cx);
                    } else if self.loaded {
                        self.open_palette(window, cx);
                    }
                    return;
                }
                "tab" => {
                    if self.loaded
                        && !self.palette_open
                        && !self.projects_popup_open
                        && !self.composer_popup_open
                        && !self.file_viewer.open
                        && !self.shortcuts_open
                        && self.editor.is_none()
                    {
                        self.switch_recent_chat(event.keystroke.modifiers.shift, cx);
                    }
                    return;
                }
                "o" => {
                    if self.loaded
                        && !self.palette_open
                        && !self.shortcuts_open
                        && self.editor.is_none()
                        && !self.codex_import_panel.open
                    {
                        if self.file_viewer.open {
                            self.close_file_viewer(window, cx);
                        } else if self.workspace.selected_chat.is_some() {
                            self.open_file_picker(window, cx);
                        }
                    }
                    return;
                }
                "z" if event.keystroke.modifiers.shift => {
                    if self.loaded {
                        self.zen_mode = !self.zen_mode;
                        cx.notify();
                    }
                    return;
                }
                "h" if event.keystroke.modifiers.shift => {
                    if self.loaded {
                        self.open_overview(window, cx);
                    }
                    return;
                }
                "=" | "+" => {
                    if self.loaded {
                        self.adjust_font_scale(0.05, cx);
                    }
                    return;
                }
                "-" => {
                    if self.loaded {
                        self.adjust_font_scale(-0.05, cx);
                    }
                    return;
                }
                "n" => {
                    if self.loaded && self.editor.is_none() {
                        self.new_chat_in_active_project(window, cx);
                    }
                    return;
                }
                "p" | "b" => {
                    if self.loaded
                        && !self.palette_open
                        && !self.file_viewer.open
                        && !self.shortcuts_open
                        && self.editor.is_none()
                        && !self.codex_import_panel.open
                    {
                        if self.projects_popup_open {
                            self.close_projects_popup(window, cx);
                        } else {
                            self.open_projects_popup(window, cx);
                        }
                    }
                    return;
                }
                "l" => {
                    if self.loaded
                        && !self.palette_open
                        && !self.file_viewer.open
                        && !self.shortcuts_open
                    {
                        if self.composer_popup_open {
                            self.close_composer_popup(window, cx);
                        } else if self.workspace.selected_chat.is_some() {
                            self.open_composer_popup(window, cx);
                        } else {
                            self.new_chat_in_active_project(window, cx);
                        }
                    }
                    return;
                }
                "f" => {
                    if self.file_viewer.open && self.file_viewer.active_path.is_some() {
                        self.open_file_viewer_find(window, cx);
                    } else if self.loaded && self.workspace.selected_chat.is_some() {
                        self.open_find(window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        if !ctrl && !event.keystroke.modifiers.alt {
            match key {
                "f11" if self.loaded => {
                    self.zen_mode = !self.zen_mode;
                    cx.notify();
                    return;
                }
                "f1" if self.loaded && !self.palette_open => {
                    self.shortcuts_open = !self.shortcuts_open;
                    if !self.shortcuts_open {
                        self.focus_handle.focus(window, cx);
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        if self.palette_open {
            let query = self.palette_input.read(cx).value().to_string();
            let entries = self.palette_entries(&query);
            match key {
                "escape" => {
                    self.close_palette(window, cx);
                    return;
                }
                "down" => {
                    if !entries.is_empty() {
                        self.palette_selected = (self.palette_selected + 1) % entries.len();
                        self.palette_scroll.scroll_to_item(self.palette_selected);
                        cx.notify();
                    }
                    return;
                }
                "up" => {
                    if !entries.is_empty() {
                        self.palette_selected = if self.palette_selected == 0 {
                            entries.len() - 1
                        } else {
                            self.palette_selected - 1
                        };
                        self.palette_scroll.scroll_to_item(self.palette_selected);
                        cx.notify();
                    }
                    return;
                }
                "enter" => {
                    if let Some(entry) = entries.get(self.palette_selected).cloned() {
                        self.execute_palette_action(entry.action, window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.switcher_open {
            let order = self.mru_chat_order();
            match key {
                "escape" => {
                    self.close_mru_switcher(window, cx);
                    return;
                }
                "down" => {
                    if !order.is_empty() {
                        self.switcher_selected = (self.switcher_selected + 1) % order.len();
                        cx.notify();
                    }
                    return;
                }
                "up" => {
                    if !order.is_empty() {
                        self.switcher_selected = if self.switcher_selected == 0 {
                            order.len() - 1
                        } else {
                            self.switcher_selected - 1
                        };
                        cx.notify();
                    }
                    return;
                }
                "enter" => {
                    if let Some(target) = order.get(self.switcher_selected).cloned() {
                        self.switcher_open = false;
                        self.select_chat(&target, window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.projects_popup_open && self.editor.is_none() && !self.codex_import_panel.open {
            let query = self.search.read(cx).value().to_string();
            let chats = self.visible_project_chats(&query);
            match key {
                "escape" => {
                    self.close_projects_popup(window, cx);
                    return;
                }
                "down" => {
                    if !chats.is_empty() {
                        self.projects_selected = (self.projects_selected + 1) % chats.len();
                        cx.notify();
                    }
                    return;
                }
                "up" => {
                    if !chats.is_empty() {
                        self.projects_selected = if self.projects_selected == 0 {
                            chats.len() - 1
                        } else {
                            self.projects_selected - 1
                        };
                        cx.notify();
                    }
                    return;
                }
                "enter" => {
                    if let Some(target) = chats.get(self.projects_selected).cloned() {
                        self.select_chat(&target, window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.shortcuts_open {
            if key == "escape" {
                self.shortcuts_open = false;
                self.focus_handle.focus(window, cx);
                cx.notify();
                return;
            }
            return;
        }
        if self.file_viewer.open
            && self.handle_file_viewer_key(key, event.keystroke.modifiers.alt, window, cx)
        {
            return;
        }
        // Quick direct triggers to open the Composer popup without clicking or pressing Ctrl+L
        let no_overlay = !self.palette_open
            && !self.projects_popup_open
            && !self.switcher_open
            && !self.composer_popup_open
            && !self.file_viewer.open
            && !self.shortcuts_open
            && !self.find_open
            && !self.settings_panel.open
            && !self.codex_import_panel.open
            && !self.git_panel.open
            && !self.skills_panel.open
            && !self.context_metrics_open
            && !self.quota.open
            && self.editor.is_none();
        if self.loaded
            && no_overlay
            && !ctrl
            && !event.keystroke.modifiers.alt
            && event.keystroke.key_char.as_deref() == Some("?")
        {
            self.shortcuts_open = true;
            cx.notify();
            return;
        }
        if self.loaded
            && no_overlay
            && !ctrl
            && !event.keystroke.modifiers.alt
            && let Some(active_id) = self.workspace.selected_chat.clone()
        {
            match event.keystroke.key_char.as_deref() {
                Some("/") => {
                    self.open_composer_popup_with("/", window, cx);
                    return;
                }
                Some("@") => {
                    self.open_composer_popup_with("@", window, cx);
                    return;
                }
                _ => {}
            }
            if key == "enter"
                && !self
                    .workspace
                    .messages
                    .iter()
                    .any(|m| m.chat_id == active_id)
            {
                self.open_composer_popup(window, cx);
                return;
            }
        }
        // Find-in-chat keyboard navigation (Enter = next, Shift+Enter = prev)
        if self.find_open
            && !self.palette_open
            && !self.projects_popup_open
            && !self.switcher_open
            && !self.file_viewer.open
            && !self.shortcuts_open
            && !self.settings_panel.open
            && !self.codex_import_panel.open
            && !self.git_panel.open
            && !self.context_metrics_open
            && self.editor.is_none()
            && key == "enter"
        {
            self.step_find_match(!event.keystroke.modifiers.shift, cx);
            return;
        }
        // Keyboard shortcuts for pending tool permissions (Alt+Y approve, Alt+N deny)
        // and multi-agent attention jump (Alt+A)
        if !self.palette_open
            && !self.projects_popup_open
            && !self.switcher_open
            && !self.composer_popup_open
            && !self.file_viewer.open
            && !self.shortcuts_open
            && !self.settings_panel.open
            && !self.codex_import_panel.open
            && !self.git_panel.open
            && !self.context_metrics_open
            && self.editor.is_none()
            && event.keystroke.modifiers.alt
            && !ctrl
        {
            match key {
                "a" if self.jump_to_attention_chat(window, cx) => return,
                "y" if self.answer_pending_permission(true, cx) => return,
                "n" if self.answer_pending_permission(false, cx) => return,
                "up" if self.step_user_message(false, cx) => return,
                "down" if self.step_user_message(true, cx) => return,
                _ => {}
            }
        }
        // Keyboard navigation in Git panel (Up/Down switches files or commits)
        if self.git_panel.open
            && !self.palette_open
            && !self.projects_popup_open
            && !self.file_viewer.open
            && !self.shortcuts_open
            && !self.settings_panel.open
            && !self.codex_import_panel.open
            && !self.context_metrics_open
            && self.editor.is_none()
            && !ctrl
            && !event.keystroke.modifiers.alt
        {
            match key {
                "down" => {
                    self.step_git_panel_selection(true, cx);
                    return;
                }
                "up" => {
                    self.step_git_panel_selection(false, cx);
                    return;
                }
                _ => {}
            }
        }
        // Keyboard navigation for composer @file mentions and /slash templates
        if !self.palette_open
            && !self.projects_popup_open
            && !self.file_viewer.open
            && !self.shortcuts_open
            && !self.settings_panel.open
            && !self.codex_import_panel.open
            && !self.git_panel.open
            && !self.context_metrics_open
            && self.editor.is_none()
            && matches!(key, "down" | "up" | "tab")
            && self.try_composer_popup_key(key, window, cx)
        {
            return;
        }
        if key == "escape" {
            if self.codex_import_panel.open {
                if !self.codex_import_panel.importing {
                    self.close_codex_import(window, cx);
                }
            } else if self.settings_panel.open {
                self.settings_panel.open = false;
                cx.notify();
            } else if self.git_panel.open {
                if self.git_panel.confirm_discard.is_some() {
                    self.git_panel.confirm_discard = None;
                } else {
                    self.git_panel.open = false;
                }
                cx.notify();
            } else if self.quota.open {
                self.quota.open = false;
                cx.notify();
            } else if self.context_metrics_open {
                self.context_metrics_open = false;
                cx.notify();
            } else if self.find_open {
                self.close_find(window, cx);
            } else if self.switcher_open {
                self.close_mru_switcher(window, cx);
            } else if self.composer_popup_open {
                self.close_composer_popup(window, cx);
            } else if self.projects_popup_open {
                self.close_projects_popup(window, cx);
            } else if self.editor.is_some() {
                self.editor = None;
                cx.notify();
            } else if self.zen_mode {
                self.zen_mode = false;
                cx.notify();
            } else if let Some(id) = self.workspace.selected_chat.clone()
                && self
                    .agents
                    .get(&id)
                    .is_some_and(|a| a.busy && a.permissions.is_empty())
            {
                self.stop(&id, cx);
            }
        }
    }

    pub(super) fn render_palette(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let query = self.palette_input.read(cx).value().to_string();
        let entries = self.palette_entries(&query);
        let selected = if entries.is_empty() {
            0
        } else {
            self.palette_selected.min(entries.len() - 1)
        };
        let palette_scrollbar = render_vertical_scrollbar(&self.palette_scroll, colors);
        let mut list = div()
            .id("palette-list")
            .max_h(px(360.))
            .overflow_y_scroll()
            .track_scroll(&self.palette_scroll)
            .on_scroll(cx.listener(|_, _, _, cx| {
                cx.notify();
            }))
            .pr_2()
            .flex()
            .flex_col()
            .gap_1();
        if entries.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_4()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child("Ничего не найдено"),
            );
        } else {
            for (idx, entry) in entries.into_iter().enumerate() {
                let is_sel = idx == selected;
                let action = entry.action.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("palette-item-{idx}")))
                        .flex_shrink_0()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .when(is_sel, |s| s.bg(rgb(colors.selected)))
                        .hover(|s| s.bg(rgb(colors.selected)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.execute_palette_action(action.clone(), window, cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_ellipsis()
                                        .child(entry.title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(entry.subtitle),
                                ),
                        )
                        .when_some(entry.badge, |s, badge| {
                            s.child(
                                div()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgb(colors.card))
                                    .text_xs()
                                    .text_color(rgb(colors.muted))
                                    .child(badge),
                            )
                        }),
                );
            }
        }
        div()
            .id("palette-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(80.))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.close_palette(window, cx)))
            .child(
                div()
                    .id("palette-dialog")
                    .occlude()
                    .w(px(580.))
                    .max_w(px(640.))
                    .rounded_2xl()
                    .overflow_hidden()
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
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(colors.border_subtle))
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                Icon::new(IconName::Search)
                                    .size(px(16.))
                                    .text_color(rgb(colors.brand)),
                            )
                            .child(div().flex_1().child(Input::new(&self.palette_input)))
                            .child(
                                Button::new("close-palette")
                                    .label("Esc")
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_palette(window, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .p_2()
                            .child(list)
                            .children(palette_scrollbar),
                    )
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(colors.panel))
                            .border_t_1()
                            .border_color(rgb(colors.border_subtle))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("↑↓ — выбор · Enter — открыть · @ файлы · # проекты · > команды")
                            .child(
                                div()
                                    .id("palette-open-shortcuts")
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(rgb(colors.text)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.palette_open = false;
                                        this.shortcuts_open = true;
                                        cx.notify();
                                    }))
                                    .child("? — хоткеи"),
                            ),
                    )
                    .with_animation(
                        "palette-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 8.0)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_shortcuts_popup(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let groups: &[(&str, &[(&str, &str)])] = &[
            (
                "Навигация",
                &[
                    ("Ctrl+K", "Палитра команд и чатов"),
                    ("Ctrl+P / Ctrl+B", "Проекты, группы и чаты"),
                    ("Ctrl+Tab", "Недавние чаты (MRU)"),
                    ("Ctrl+O", "Открыть файл проекта / предпросмотр"),
                    ("Ctrl+Shift+H", "Главная страница «Обзор пространства»"),
                    ("Ctrl+F", "Поиск по текущему чату"),
                    ("Alt+↑ / Alt+↓", "Переход между вашими сообщениями"),
                    ("Alt+A", "Чат, требующий внимания"),
                ],
            ),
            (
                "Composer и ввод",
                &[
                    ("Ctrl+L", "Открыть или скрыть окно ввода"),
                    ("Enter", "Начать ввод в пустом чате"),
                    ("/", "Вставить шаблон промпта"),
                    ("@", "Упомянуть файл проекта"),
                    ("Tab", "Дополнить выбранный пункт"),
                    ("Ctrl+N", "Новый чат в текущем проекте"),
                ],
            ),
            (
                "Работа с агентом",
                &[
                    ("Alt+Y", "Разрешить действие инструмента"),
                    ("Alt+N", "Отклонить действие инструмента"),
                    ("Esc", "Закрыть окно / остановить агента"),
                ],
            ),
            (
                "Чтение и вид",
                &[
                    ("F11 / Ctrl+Shift+Z", "Режим чтения (Zen Mode)"),
                    ("Ctrl++ / Ctrl+-", "Масштаб текста сообщений"),
                    ("? / F1", "Открыть или скрыть эту шпаргалку"),
                ],
            ),
        ];

        let mut grid = div()
            .id("shortcuts-grid")
            .p_4()
            .grid()
            .grid_cols(2)
            .gap_4()
            .max_h(px(480.))
            .overflow_y_scroll();
        for (title, rows) in groups {
            let mut section = div().flex().flex_col().gap_1p5().child(
                div()
                    .mb_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(colors.brand))
                    .child(*title),
            );
            for (keys, desc) in *rows {
                section = section.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.text))
                                .text_ellipsis()
                                .child(*desc),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px_1p5()
                                .py(px(2.))
                                .rounded_md()
                                .bg(rgb(colors.panel))
                                .border_1()
                                .border_color(rgb(colors.border_subtle))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(colors.muted))
                                .child(*keys),
                        ),
                );
            }
            grid = grid.child(section);
        }

        div()
            .id("shortcuts-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(88.))
            .px_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                this.shortcuts_open = false;
                this.focus_handle.focus(window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .id("shortcuts-dialog")
                    .occlude()
                    .w(px(680.))
                    .max_w_full()
                    .rounded_2xl()
                    .overflow_hidden()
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
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(px(48.))
                            .px_4()
                            .bg(rgb(colors.panel))
                            .border_b_1()
                            .border_color(rgb(colors.border_subtle))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(rgb(colors.brand)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(colors.text))
                                            .child("Горячие клавиши"),
                                    ),
                            )
                            .child(
                                Button::new("close-shortcuts")
                                    .label("Esc")
                                    .ghost()
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.shortcuts_open = false;
                                        this.focus_handle.focus(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(grid)
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(colors.panel))
                            .border_t_1()
                            .border_color(rgb(colors.border_subtle))
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("? / F1 / Esc — закрыть шпаргалку · Ctrl+клик по файлу открывает его во внешней IDE"),
                    )
                    .with_animation(
                        "shortcuts-enter",
                        Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                        |el, delta| el.opacity(0.35 + 0.65 * delta).mt(px((1.0 - delta) * 8.0)),
                    ),
            )
            .into_any_element()
    }
}
