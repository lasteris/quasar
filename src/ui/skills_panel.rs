use super::*;
use gpui_kit::assets::IconName;
use gpui_kit::base::{TextSelection, TextView};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SkillScope {
    Project,
    Global,
}

impl SkillScope {
    fn label(self) -> &'static str {
        match self {
            Self::Project => "Проект",
            Self::Global => "Глобальный",
        }
    }
}

#[derive(Clone)]
pub(super) struct SkillEntry {
    pub name: String,
    pub description: String,
    pub scope: SkillScope,
    pub skill_dir: PathBuf,
    pub skill_file: PathBuf,
    pub body: String,
    pub scripts: Vec<String>,
}

pub(super) struct SkillsPanel {
    pub open: bool,
    pub skills: Vec<SkillEntry>,
    pub selected: Option<PathBuf>,
    pub search_input: Entity<InputState>,
    pub creating: bool,
    pub new_name_input: Entity<InputState>,
    pub error: Option<String>,
    pub list_scroll_handle: ScrollHandle,
    pub body_scroll_handle: ScrollHandle,
}

impl SkillsPanel {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            open: false,
            skills: Vec::new(),
            selected: None,
            search_input: cx.new(|cx| InputState::new(window, cx).placeholder("Поиск скиллов…")),
            creating: false,
            new_name_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("slug (напр. my-skill)")),
            error: None,
            list_scroll_handle: ScrollHandle::new(),
            body_scroll_handle: ScrollHandle::new(),
        }
    }
}

fn global_skills_root() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".gemini")
            .join("config")
            .join("skills"),
    )
}

fn parse_skill_markdown(raw: &str, fallback_name: &str) -> (String, String, String) {
    let normalized = raw.replace("\r\n", "\n");
    let mut name = fallback_name.to_owned();
    let mut description = String::new();
    let mut body = normalized.as_str();

    if let Some(rest) = normalized.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        let frontmatter = &rest[..end];
        body = rest[end + 4..].trim_start_matches('\n');
        for line in frontmatter.lines() {
            if let Some((key, val)) = line.split_once(':') {
                let k = key.trim();
                let v = val.trim().trim_matches(|c| c == '"' || c == '\'').trim();
                if k == "name" && !v.is_empty() {
                    name = v.to_owned();
                } else if k == "description" && !v.is_empty() {
                    description = v.to_owned();
                }
            }
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("Без описания")
            .to_owned();
    }

    (name, description, body.to_owned())
}

fn scan_skills_root(
    root: &Path,
    scope: SkillScope,
    seen: &mut HashSet<PathBuf>,
    out: &mut Vec<SkillEntry>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let skill_dir = entry.path();
        if !skill_dir.is_dir() {
            continue;
        }
        let skill_file = skill_dir.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        let canonical = std::fs::canonicalize(&skill_file).unwrap_or_else(|_| skill_file.clone());
        if !seen.insert(canonical) {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&skill_file) else {
            continue;
        };
        let fallback = skill_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("skill");
        let (name, description, body) = parse_skill_markdown(&raw, fallback);
        let mut scripts = Vec::new();
        if let Ok(script_entries) = std::fs::read_dir(skill_dir.join("scripts")) {
            for s in script_entries.flatten() {
                if s.path().is_file()
                    && let Some(fname) = s.file_name().to_str()
                {
                    scripts.push(fname.to_owned());
                }
            }
            scripts.sort();
        }
        out.push(SkillEntry {
            name,
            description,
            scope,
            skill_dir,
            skill_file,
            body,
            scripts,
        });
    }
}

fn is_valid_skill_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

impl Shell {
    pub(super) fn open_skills_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.skills_panel.open = true;
        self.skills_panel.creating = false;
        self.skills_panel.error = None;
        self.skills_panel
            .search_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.refresh_skills(cx);
    }

    pub(super) fn refresh_skills(&mut self, cx: &mut Context<Self>) {
        let mut seen = HashSet::new();
        let mut skills = Vec::new();

        if let Some(chat) = self
            .workspace
            .selected_chat
            .as_ref()
            .and_then(|id| self.workspace.chats.iter().find(|c| &c.id == id))
            && chat.ssh_host.is_none()
            && let Some(project) = self
                .workspace
                .projects
                .iter()
                .find(|p| p.id == chat.project_id)
        {
            for folder in &project.folders {
                let base = PathBuf::from(folder);
                scan_skills_root(
                    &base.join(".agents").join("skills"),
                    SkillScope::Project,
                    &mut seen,
                    &mut skills,
                );
                scan_skills_root(
                    &base.join(".gemini").join("skills"),
                    SkillScope::Project,
                    &mut seen,
                    &mut skills,
                );
            }
        }

        if let Some(global) = global_skills_root() {
            scan_skills_root(&global, SkillScope::Global, &mut seen, &mut skills);
        }

        skills.sort_by(|a, b| {
            let scope_ord = (a.scope as u8).cmp(&(b.scope as u8));
            scope_ord.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let keep_selected = self
            .skills_panel
            .selected
            .as_ref()
            .filter(|sel| skills.iter().any(|s| &s.skill_file == *sel))
            .cloned();
        self.skills_panel.selected =
            keep_selected.or_else(|| skills.first().map(|s| s.skill_file.clone()));
        self.skills_panel.skills = skills;
        cx.notify();
    }

    fn create_new_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw_slug = self
            .skills_panel
            .new_name_input
            .read(cx)
            .value()
            .to_string();
        let slug = raw_slug.trim().to_lowercase();
        if !is_valid_skill_slug(&slug) {
            self.skills_panel.error = Some(
                "Имя скилла должно состоять из латинских строчных букв, цифр, '-' или '_'.".into(),
            );
            cx.notify();
            return;
        }
        let Some(root) = global_skills_root() else {
            self.skills_panel.error = Some("Не удалось определить домашнюю папку.".into());
            cx.notify();
            return;
        };
        let dir = root.join(&slug);
        let file = dir.join("SKILL.md");
        if file.exists() {
            self.skills_panel.error = Some(format!("Скилл '{slug}' уже существует."));
            cx.notify();
            return;
        }
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.skills_panel.error = Some(format!("Не удалось создать папку: {err}"));
            cx.notify();
            return;
        }
        let template = format!(
            "---\nname: {slug}\ndescription: Краткое описание скилла\n---\n\n# {slug}\n\nОпишите здесь пошаговые инструкции для агента.\n"
        );
        if let Err(err) = std::fs::write(&file, template) {
            self.skills_panel.error = Some(format!("Не удалось записать SKILL.md: {err}"));
            cx.notify();
            return;
        }
        self.skills_panel.creating = false;
        self.skills_panel.error = None;
        self.skills_panel
            .new_name_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.skills_panel.selected = Some(file);
        self.refresh_skills(cx);
    }

    pub(super) fn render_skills_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = palette(cx);
        let query = self
            .skills_panel
            .search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();

        let filtered: Vec<SkillEntry> = self
            .skills_panel
            .skills
            .iter()
            .filter(|s| {
                query.is_empty()
                    || s.name.to_lowercase().contains(&query)
                    || s.description.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        let selected_entry = self
            .skills_panel
            .selected
            .as_ref()
            .and_then(|path| filtered.iter().find(|s| &s.skill_file == path))
            .or_else(|| filtered.first())
            .cloned();

        let total_count = self.skills_panel.skills.len();
        let editor_cmd = self.workspace.settings.editor_command.clone();
        let has_active_chat = self.workspace.selected_chat.is_some();

        let mut list = div()
            .id("skills-list-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.skills_panel.list_scroll_handle)
            .on_scroll(cx.listener(|_, _, _, cx| {
                cx.notify();
            }))
            .pr_2()
            .flex()
            .flex_col()
            .gap_1();

        if filtered.is_empty() {
            list = list.child(div().p_3().text_xs().text_color(rgb(colors.muted)).child(
                if total_count == 0 {
                    "Скиллы не найдены."
                } else {
                    "Ничего не найдено по фильтру."
                },
            ));
        } else {
            for (idx, skill) in filtered.iter().enumerate() {
                let is_sel = selected_entry
                    .as_ref()
                    .is_some_and(|s| s.skill_file == skill.skill_file);
                let path = skill.skill_file.clone();
                let badge_bg = if skill.scope == SkillScope::Project {
                    colors.selected
                } else {
                    colors.bg
                };
                list = list.child(
                    div()
                        .id(SharedString::from(format!("skill-item-{idx}")))
                        .px_2p5()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(is_sel, |s| s.bg(rgb(colors.selected)))
                        .hover(|s| s.bg(rgb(colors.card)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.skills_panel.selected = Some(path.clone());
                            this.skills_panel
                                .body_scroll_handle
                                .set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_ellipsis()
                                        .child(skill.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(badge_bg))
                                        .border_1()
                                        .border_color(rgb(colors.border))
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .child(skill.scope.label()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(colors.muted))
                                .text_ellipsis()
                                .child(skill.description.clone()),
                        ),
                );
            }
        }

        let list_scrollbar =
            render_vertical_scrollbar(&self.skills_panel.list_scroll_handle, colors);
        let left_column = div()
            .w(px(280.))
            .min_h_0()
            .flex_shrink_0()
            .border_r_1()
            .border_color(rgb(colors.border))
            .pr_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(Input::new(&self.skills_panel.search_input))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(list)
                    .children(list_scrollbar),
            );

        let right_column = if let Some(skill) = selected_entry {
            let use_name = skill.name.clone();
            let open_dir = skill.skill_dir.to_string_lossy().into_owned();
            let open_file = skill.skill_file.to_string_lossy().into_owned();
            let explore_dir = open_dir.clone();
            let body_md = if skill.body.trim().is_empty() {
                "*Файл SKILL.md пуст.*".to_owned()
            } else {
                skill.body.clone()
            };

            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(skill.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(colors.muted))
                                        .text_ellipsis()
                                        .child(open_file.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_shrink_0()
                                .child(
                                    Button::new("skill-use-in-chat")
                                        .label("Вставить в чат")
                                        .primary()
                                        .small()
                                        .disabled(!has_active_chat)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let existing =
                                                this.composer.read(cx).value().to_string();
                                            let prefix = if existing.trim().is_empty() {
                                                format!("Используй скилл {use_name}: ")
                                            } else {
                                                format!(
                                                    "{}\nИспользуй скилл {use_name}",
                                                    existing.trim_end()
                                                )
                                            };
                                            this.skills_panel.open = false;
                                            this.composer.update(cx, |s, cx| {
                                                s.set_value(prefix.clone(), window, cx);
                                                s.focus(window, cx);
                                            });
                                            if let Some(cid) = this.workspace.selected_chat.clone()
                                                && let Some(c) = this
                                                    .workspace
                                                    .chats
                                                    .iter_mut()
                                                    .find(|c| c.id == cid)
                                            {
                                                c.draft = prefix;
                                            }
                                            this.dirty = true;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("skill-open-ide")
                                        .icon(IconName::SquarePen)
                                        .label("IDE")
                                        .ghost()
                                        .small()
                                        .tooltip("Открыть SKILL.md в редакторе")
                                        .on_click(move |_, _, _| {
                                            workspace_tools::open_file_in_editor(
                                                &open_dir,
                                                "SKILL.md",
                                                &editor_cmd,
                                            );
                                        }),
                                )
                                .child(
                                    Button::new("skill-open-folder")
                                        .icon(IconName::FolderOpen)
                                        .ghost()
                                        .small()
                                        .tooltip("Открыть папку скилла")
                                        .on_click(move |_, _, _| {
                                            workspace_tools::open_in_explorer(&explore_dir);
                                        }),
                                ),
                        ),
                )
                .when(!skill.scripts.is_empty(), |col| {
                    let mut chips = div().flex().items_center().flex_wrap().gap_1().child(
                        div()
                            .text_xs()
                            .text_color(rgb(colors.muted))
                            .child("Скрипты:"),
                    );
                    for s in &skill.scripts {
                        chips = chips.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(colors.card))
                                .border_1()
                                .border_color(rgb(colors.border))
                                .text_xs()
                                .child(s.clone()),
                        );
                    }
                    col.child(chips)
                })
                .child({
                    let body_scrollbar =
                        render_vertical_scrollbar(&self.skills_panel.body_scroll_handle, colors);
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .rounded_lg()
                        .bg(rgb(colors.card))
                        .child({
                            let skill_menu_owner = cx.entity().downgrade();
                            let skill_menu_body = body_md.clone();
                            let skill_md_id = SharedString::from(format!(
                                "skill-markdown-preview-{}",
                                skill.skill_file.to_string_lossy()
                            ));
                            div()
                                .id("skill-body-scroll")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.skills_panel.body_scroll_handle)
                                .on_scroll(cx.listener(|_, _, _, cx| {
                                    cx.notify();
                                }))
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
                                        let o_sel = skill_menu_owner.clone();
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
                                    let o_all = skill_menu_owner.clone();
                                    let full = skill_menu_body.clone();
                                    menu.item(
                                        PopupMenuItem::new("Копировать SKILL.md")
                                            .icon(IconName::Copy)
                                            .on_click(move |_, window, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    full.clone(),
                                                ));
                                                let _ = o_all.update(cx, |this, cx| {
                                                    this.show_toast(
                                                        "SKILL.md скопирован",
                                                        false,
                                                        window,
                                                        cx,
                                                    );
                                                });
                                            }),
                                    )
                                })
                                .p_3()
                                .pr_5()
                                .child({
                                    let link_owner = cx.entity().downgrade();
                                    let skill_dir = skill.skill_dir.clone();
                                    TextView::markdown(skill_md_id, body_md)
                                        .on_link_click(move |url, event, window, cx| {
                                            let target = workspace_tools::parse_local_file_link(
                                                url.as_str(),
                                            )
                                            .or_else(|| {
                                                workspace_tools::parse_relative_file_link(
                                                    url.as_str(),
                                                    &skill_dir,
                                                )
                                            });
                                            if let Some((path, line)) = target {
                                                let open_external = event.modifiers().control
                                                    || event.modifiers().platform;
                                                let _ = link_owner.update(cx, |this, cx| {
                                                    if open_external {
                                                        workspace_tools::open_file_at_line_in_editor(
                                                            "",
                                                            &path,
                                                            line,
                                                            &this.workspace.settings.editor_command,
                                                        );
                                                    } else {
                                                        this.skills_panel.open = false;
                                                        this.open_file_preview(
                                                            &path, line, window, cx,
                                                        );
                                                    }
                                                });
                                            } else {
                                                cx.open_url(url.as_str());
                                            }
                                        })
                                })
                        })
                        .children(body_scrollbar)
                })
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .p_6()
                .rounded_lg()
                .bg(rgb(colors.card))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Нет выбранного скилла"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child("Глобальные скиллы хранятся в ~/.gemini/config/skills, проектные — в .agents/skills."),
                )
                .child(
                    Button::new("skill-empty-create")
                        .icon(IconName::Plus)
                        .label("Создать первый скилл")
                        .primary()
                        .small()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.skills_panel.creating = true;
                            this.skills_panel.error = None;
                            this.skills_panel
                                .new_name_input
                                .update(cx, |s, cx| s.focus(window, cx));
                            cx.notify();
                        })),
                )
                .into_any_element()
        };

        div()
            .id("skills-panel-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000088))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                TextSelection::clear(window, cx);
                this.skills_panel.open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("skills-panel-dialog")
                    .occlude()
                    .w(px(960.))
                    .h(px(620.))
                    .max_w_full()
                    .max_h_full()
                    .overflow_hidden()
                    .p_5()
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
                                    .flex_col()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child("Скиллы"),
                                    )
                                    .child(div().text_xs().text_color(rgb(colors.muted)).child(
                                        format!("{total_count} доступно · глобальные и проектные"),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("skills-new-btn")
                                            .icon(IconName::Plus)
                                            .label("Новый скилл")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.skills_panel.creating =
                                                    !this.skills_panel.creating;
                                                this.skills_panel.error = None;
                                                if this.skills_panel.creating {
                                                    this.skills_panel
                                                        .new_name_input
                                                        .update(cx, |s, cx| s.focus(window, cx));
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("skills-refresh-btn")
                                            .icon(IconName::RefreshCw)
                                            .ghost()
                                            .small()
                                            .tooltip("Обновить список скиллов")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_skills(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("skills-close-btn")
                                            .label("×")
                                            .ghost()
                                            .small()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                TextSelection::clear(window, cx);
                                                this.skills_panel.open = false;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .when(self.skills_panel.creating, |panel| {
                        panel.child(
                            div()
                                .p_2p5()
                                .rounded_lg()
                                .bg(rgb(colors.card))
                                .border_1()
                                .border_color(rgb(colors.border))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div().flex_1().child(Input::new(
                                                &self.skills_panel.new_name_input,
                                            )),
                                        )
                                        .child(
                                            Button::new("skill-create-confirm")
                                                .label("Создать")
                                                .primary()
                                                .small()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.create_new_skill(window, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("skill-create-cancel")
                                                .label("Отмена")
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.skills_panel.creating = false;
                                                    this.skills_panel.error = None;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .when_some(self.skills_panel.error.clone(), |box_div, err| {
                                    box_div.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(colors.error_text))
                                            .child(err),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap_3()
                            .child(left_column)
                            .child(right_column),
                    ),
            )
            .into_any_element()
    }
}
