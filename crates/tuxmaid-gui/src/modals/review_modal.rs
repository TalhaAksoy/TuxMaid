//! The Safety Review modal, restyled to Pure without weakening any guarantee: single-use token,
//! arm delay, Enter never authorizes (a deliberate click, a fresh Space on the focused button or
//! an assistive technology's click does), full target paths and typed reversibility.

use crate::icons::{icon, Icon};
use crate::theme::{metrics, space, text, ThemeMode};
use crate::views::widgets::{
    action_button, badge_pill, checkbox, quiet_button, separator, trailing_label, with_focus_ring,
};
use eframe::egui::{self, Color32, RichText, Stroke};
use std::time::{Duration, Instant};
use tuxmaid_core::i18n::{translate, Language};
use tuxmaid_core::operations::StagedOperation;
use tuxmaid_core::review::{
    RecoverySummary, Reversibility, ReviewPlan, DEFAULT_MAX_TOKEN_AGE_SECS, OPT_IN_USER_DATA,
};
use tuxmaid_core::system::human_bytes;

/// The confirm button stays disabled this long after a review opens, so a double click on the
/// button that opened the review can never land on "Authorize & Execute".
pub const CONFIRM_ARM_DELAY: Duration = Duration::from_millis(1000);

/// Space kept between the dialog and the window edge.
const MODAL_SCREEN_MARGIN: f32 = 12.0;
/// The dialog's inner padding.
const MODAL_PADDING: f32 = 24.0;
/// The review body never shrinks below this; at least one line of it stays readable.
const MODAL_MIN_BODY: f32 = 40.0;
/// Below this window height the dialog uses tighter margins, so its fixed parts still fit.
const COMPACT_MODAL_BELOW: f32 = 420.0;

/// (screen margin, inner padding) for a window of `height` points.
fn modal_spacing(height: f32) -> (f32, f32) {
    if height < COMPACT_MODAL_BELOW {
        (4.0, 12.0)
    } else {
        (MODAL_SCREEN_MARGIN, MODAL_PADDING)
    }
}

#[derive(Default)]
pub struct ReviewModalState {
    pub staged: Option<StagedOperation>,
    pub allow_extra_opt_in: bool,
    pub is_executing: bool,
    pub staged_at: Option<Instant>,
}

pub enum ModalAction {
    None,
    Cancel,
    Confirm { allow_extra: bool },
}

pub fn render_review_modal(
    ctx: &egui::Context,
    theme: &ThemeMode,
    state: &mut ReviewModalState,
    language: Language,
) -> ModalAction {
    let Some(staged) = state.staged.as_ref() else {
        return ModalAction::None;
    };
    let plan = staged.plan();
    let mut action = ModalAction::None;
    let t = |key| translate(key, language);

    let (remaining_secs, expired) = match state.staged_at {
        Some(ts) => {
            let elapsed = ts.elapsed().as_secs();
            let remaining = DEFAULT_MAX_TOKEN_AGE_SECS.saturating_sub(elapsed);
            (remaining, remaining == 0)
        }
        None => (DEFAULT_MAX_TOKEN_AGE_SECS, false),
    };
    if state.staged_at.is_some() && !expired {
        ctx.request_repaint_after(Duration::from_millis(500));
    }
    let armed = state
        .staged_at
        .is_none_or(|staged_at| staged_at.elapsed() >= CONFIRM_ARM_DELAY);
    if !armed {
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    let screen = ctx.content_rect();
    // The dialog never gets wider or taller than the window: on a small or scaled screen its body
    // scrolls while the title, the warnings and the Cancel/Authorize row stay in view.
    let (screen_margin, padding) = modal_spacing(screen.height());
    let modal_width =
        (screen.width() - 2.0 * (screen_margin + padding)).clamp(160.0, metrics::MODAL_MAX_WIDTH);
    let chrome_id = egui::Id::unique("tuxmaid_safety_review_chrome");
    // Heights of the fixed parts, measured on the previous frame (a first guess before that).
    let (header_height, footer_height): (f32, f32) = ctx
        .data(|data| data.get_temp(chrome_id))
        .unwrap_or((60.0, 150.0));
    let body_max =
        (screen.height() - 2.0 * (screen_margin + padding) - header_height - footer_height)
            .clamp(MODAL_MIN_BODY, 620.0);
    let modal = egui::Modal::new(egui::Id::unique("tuxmaid_safety_review")).frame(
        egui::Frame::popup(&ctx.global_style())
            .fill(theme.popup_bg())
            .stroke(theme.hairline())
            .corner_radius(theme.corner_radius_lg())
            .inner_margin(padding),
    );

    let response = modal.show(ctx, |ui| {
        ui.set_width(modal_width);
        ui.visuals_mut().override_text_color = Some(theme.text_primary());

        let header_top = ui.cursor().top();
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                let (token_color, token_label) = if expired {
                    (theme.danger(), t("Token expired — stage again").to_string())
                } else {
                    (
                        theme.text_secondary(),
                        format!("{} · {}s", t("Token active"), remaining_secs),
                    )
                };
                ui.label(
                    RichText::new(token_label)
                        .size(text::META)
                        .color(token_color),
                );
                ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(t("Safety Review"))
                                .size(20.0)
                                .color(theme.text_primary()),
                        );
                        ui.label(
                            RichText::new(localized_operation_title(plan, language))
                                .size(text::DESCRIPTION)
                                .color(theme.text_secondary()),
                        );
                    });
                });
            });
        });

        let measured_header = ui.cursor().top() - header_top;
        // The title and the action footer stay fixed; the review body scrolls inside the window
        // so the modal always fits, down to the minimum window size.
        crate::layout::scroll_bar_beside_content(ui);
        egui::ScrollArea::vertical()
            // A new review starts at its top: the previous review's scroll position is not
            // carried over, also not to a new review of the same plan.
            .id_salt((
                "safety_review_body",
                &plan.scope,
                &plan.title,
                plan.items.len(),
                plan.total_bytes,
                state.staged_at,
            ))
            .max_height(body_max)
            .show(ui, |ui| {
                ui.add_space(space::SM);
                ui.add(
                    egui::Label::new(
                        RichText::new(t(if plan.reclaims_space() {
                            "Review the proposed cleanup before authorizing changes."
                        } else {
                            "Review the proposed change before authorizing it."
                        }))
                        .size(text::DESCRIPTION)
                        .color(theme.text_secondary()),
                    )
                    .wrap(),
                );

                ui.add_space(space::MD);
                // One neutral notice: what is selected, how much, and how it can be recovered.
                egui::Frame::NONE
                    .fill(theme.subtle_surface())
                    .corner_radius(theme.corner_radius_sm())
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(plan_summary_line(plan, language))
                                    .size(text::DESCRIPTION)
                                    .color(theme.text_primary()),
                            )
                            .wrap(),
                        );
                        if !plan.impact.is_empty() {
                            ui.add_space(space::XS);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t(&plan.impact))
                                        .size(text::META)
                                        .color(theme.text_secondary()),
                                )
                                .wrap(),
                            );
                        }
                    });

                ui.add_space(space::SM);
                review_meta_row(
                    ui,
                    theme,
                    t("Targets"),
                    &format!(
                        "{} {}",
                        plan.items.len(),
                        if plan.items.len() == 1 {
                            t("item")
                        } else {
                            t("items")
                        }
                    ),
                );
                if plan.reclaims_space() {
                    review_meta_row(
                        ui,
                        theme,
                        t("Estimated Reclaim"),
                        &human_bytes(plan.total_bytes),
                    );
                }
                let recovery = plan_recovery_label(plan, language);
                let recovery_color = match plan.recovery_summary() {
                    _ if plan.scope == "hosts"
                        || plan.scope == "repositories"
                        || undone_on_its_page(plan) =>
                    {
                        theme.warning()
                    }
                    RecoverySummary::AllRecoverable if plan.scope != "memory" => theme.success(),
                    RecoverySummary::Mixed { .. } | RecoverySummary::AllRecoverable => {
                        theme.warning()
                    }
                    RecoverySummary::AllPermanent => theme.danger(),
                };
                review_meta_row_colored(ui, theme, t("Recovery Mode"), &recovery, recovery_color);

                if plan.reclaims_space() {
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        icon(ui, Icon::Info, theme.warning(), 12.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(t(
                                    "Estimated size is not a guarantee of reclaimed space.",
                                ))
                                .size(text::META)
                                .color(theme.warning()),
                            )
                            .wrap(),
                        );
                    });
                }

                ui.add_space(space::MD);
                separator(ui, theme);
                ui.add_space(space::SM);

                for item in &plan.items {
                    let badge_color = match item.risk.as_str() {
                        "SAFE" => theme.success(),
                        "MODERATE" => theme.warning(),
                        _ => theme.danger(),
                    };
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if item.estimated_bytes > 0 {
                                ui.label(
                                    RichText::new(human_bytes(item.estimated_bytes))
                                        .size(text::DESCRIPTION)
                                        .color(theme.text_primary()),
                                );
                                ui.add_space(space::SM);
                            }
                            badge_pill(
                                ui,
                                theme.subtle_surface(),
                                if item.reversibility == Reversibility::Permanent {
                                    theme.danger()
                                } else {
                                    theme.text_secondary()
                                },
                                localized_action(&item.action, language),
                            );
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    badge_pill(
                                        ui,
                                        theme.subtle_surface(),
                                        badge_color,
                                        localized_risk(&item.risk, language),
                                    );
                                    ui.add_space(space::XS);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(localized_item_label(
                                                &item.label,
                                                language,
                                            ))
                                            .size(text::BODY)
                                            .color(theme.text_primary()),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    });
                    // The whole target is shown, wrapped, so the user re-reads exactly what will
                    // be changed instead of a shortened path.
                    ui.add(
                        egui::Label::new(
                            RichText::new(&item.target)
                                .monospace()
                                .size(text::META)
                                .color(theme.text_secondary()),
                        )
                        .wrap(),
                    );
                    if !item.reason.is_empty() {
                        ui.add(
                            egui::Label::new(
                                // A reason joins catalogue sentences and literal values
                                // (a command, a unit state) with " · "; each part is
                                // translated on its own so the literal parts stay exact.
                                RichText::new(
                                    item.reason
                                        .split(" · ")
                                        .map(|part| {
                                            crate::localize::localized_record_text(part, language)
                                        })
                                        .collect::<Vec<_>>()
                                        .join(" · "),
                                )
                                .size(text::META)
                                .color(theme.text_secondary()),
                            )
                            .wrap(),
                        );
                    }
                    if let Some(app_name) = &item.requires_app_closed {
                        ui.add_space(space::XS);
                        ui.horizontal(|ui| {
                            icon(ui, Icon::AlertTriangle, theme.warning(), 11.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    t("App closure required"),
                                    app_name
                                ))
                                .size(text::META)
                                .color(theme.warning()),
                            );
                        });
                    }
                    ui.add_space(space::SM);
                    separator(ui, theme);
                    ui.add_space(space::SM);
                }
            });

        let footer_top = ui.cursor().top();
        // A short window tightens the gaps between the fixed parts, never what they say.
        let footer_gap = if screen.height() < COMPACT_MODAL_BELOW {
            space::XS
        } else {
            space::MD
        };
        if plan.requires_extra_opt_in {
            ui.add_space(footer_gap.min(space::SM));
            egui::Frame::NONE
                .fill(theme.subtle_surface())
                .stroke(Stroke::new(1.0_f32, theme.danger()))
                .corner_radius(theme.corner_radius_sm())
                .inner_margin(10.0)
                .show(ui, |ui| {
                    let opt_in_label = if plan.opt_in_label.is_empty() {
                        OPT_IN_USER_DATA
                    } else {
                        plan.opt_in_label.as_str()
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        checkbox(ui, theme, &mut state.allow_extra_opt_in, t(opt_in_label));
                        ui.label(
                            RichText::new(t(opt_in_label))
                                .color(theme.danger())
                                .size(text::DESCRIPTION),
                        );
                    });
                });
        }

        ui.add_space(footer_gap);
        ui.horizontal(|ui| {
            icon(ui, Icon::Lock, theme.text_secondary(), 12.0);
            ui.add(
                egui::Label::new(
                    RichText::new(enter_warning(language))
                        .size(text::META)
                        .color(theme.text_secondary()),
                )
                .wrap(),
            );
        });

        ui.add_space(footer_gap);
        separator(ui, theme);
        ui.add_space(footer_gap);
        // Enter never activates the destructive button. Space does only as a fresh, deliberate
        // press: the button must already have held keyboard focus, enabled, with Space and Enter
        // up, on an earlier frame. A key held since before the button gained focus or armed, a
        // key-repeat, or a press with a modifier never authorizes.
        let (enter_held, space_held, fresh_space) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Enter) || input.key_down(egui::Key::Enter),
                input.key_down(egui::Key::Space),
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::Space,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } if modifiers.is_none()
                    )
                }),
            )
        });
        ui.horizontal(|ui| {
            // The outline button draws a focus ring and scrolls into view when Tab reaches it.
            let cancel = quiet_button(ui, theme, t("Cancel"), !state.is_executing);
            // Cancel holds the keyboard focus when a review opens, so the first key a user
            // presses can only lead away from the change.
            let opened_id = egui::Id::unique("tuxmaid_review_initial_focus");
            if ctx.data(|data| data.get_temp::<Option<Instant>>(opened_id)) != Some(state.staged_at)
            {
                cancel.request_focus();
                ctx.data_mut(|data| data.insert_temp(opened_id, state.staged_at));
            }
            if cancel.clicked() {
                action = ModalAction::Cancel;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.is_executing {
                    ui.spinner();
                    trailing_label(
                        ui,
                        RichText::new(t("Loading...")).color(theme.text_secondary()),
                    );
                    return;
                }
                let can_confirm =
                    armed && !expired && (!plan.requires_extra_opt_in || state.allow_extra_opt_in);
                let confirm =
                    action_button(theme, t("Authorize & Execute"), can_confirm, theme.danger());
                let confirm_resp = ui.add_enabled(can_confirm, confirm);
                let confirm_resp = with_focus_ring(ui, theme, confirm_resp);
                let focused = confirm_resp.has_focus();
                let ready_id = confirm_resp.id.with("space_ready");
                let space_was_ready = ctx
                    .data(|data| data.get_temp::<bool>(ready_id))
                    .unwrap_or(false);
                let ready_next = can_confirm && focused && !space_held && !enter_held;
                ctx.data_mut(|data| data.insert_temp(ready_id, ready_next));

                // `clicked()` would also report Enter; each way in is checked on its own here.
                let pointer = confirm_resp.clicked_by(egui::PointerButton::Primary)
                    && !enter_held
                    && !space_held;
                let keyboard = space_was_ready && focused && fresh_space && !enter_held;
                let assistive = ctx.input(|input| {
                    input.has_accesskit_action_request(
                        confirm_resp.id,
                        egui::accesskit::Action::Click,
                    )
                });
                if can_confirm && (pointer || keyboard || assistive) {
                    action = ModalAction::Confirm {
                        allow_extra: state.allow_extra_opt_in,
                    };
                }
            });
        });
        let measured_footer = ui.cursor().top() - footer_top;
        ctx.data_mut(|data| data.insert_temp(chrome_id, (measured_header, measured_footer)));
    });

    if response.should_close() && !state.is_executing {
        ModalAction::Cancel
    } else {
        action
    }
}

fn review_meta_row(ui: &mut egui::Ui, theme: &ThemeMode, label: &str, value: &str) {
    review_meta_row_colored(ui, theme, label, value, theme.text_primary());
}

fn review_meta_row_colored(
    ui: &mut egui::Ui,
    theme: &ThemeMode,
    label: &str,
    value: &str,
    value_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .size(text::DESCRIPTION)
                        .color(value_color),
                )
                .truncate(),
            );
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(label)
                            .size(text::DESCRIPTION)
                            .color(theme.text_secondary()),
                    )
                    .truncate(),
                );
            });
        });
    });
}

/// The warning beside the action row. It names the confirm button by its own label, so the two
/// can never drift apart in a translation.
pub fn enter_warning(language: Language) -> String {
    translate(
        "Enter does not authorize. Click “{button}” or focus it and press Space.",
        language,
    )
    .replace("{button}", translate("Authorize & Execute", language))
}

/// The review's one-line summary: how many items, how much data when the change handles data
/// (a hosts, service or startup change handles none, so it shows no "0 B"), and how it can be
/// recovered.
pub fn plan_summary_line(plan: &ReviewPlan, language: Language) -> String {
    let count = format!(
        "{} {}",
        plan.items.len(),
        translate(
            if plan.items.len() == 1 {
                "item"
            } else {
                "items"
            },
            language
        )
    );
    let recovery = plan_recovery_label(plan, language);
    if plan.reclaims_space() || plan.total_bytes > 0 {
        format!("{count} · {} · {recovery}", human_bytes(plan.total_bytes))
    } else {
        format!("{count} · {recovery}")
    }
}

/// The recovery wording comes from every item's typed reversibility. A plan in which only some
/// items can be restored is never called reversible.
pub fn plan_recovery_label(plan: &ReviewPlan, language: Language) -> String {
    if plan.scope == "memory" {
        return translate("Process Signal", language).to_string();
    }
    // The hosts file and repository definitions are changed by the root helper, which keeps a
    // backup of the previous file that the page can restore.
    if plan.scope == "hosts" || plan.scope == "repositories" {
        return translate("Backup kept", language).to_string();
    }
    // Starting, stopping, enabling or disabling a service or a login entry deletes nothing: the
    // opposite action on the same page undoes it.
    if undone_on_its_page(plan) {
        return translate("Can be undone on this page", language).to_string();
    }
    match plan.recovery_summary() {
        RecoverySummary::AllRecoverable => translate("Reversible via Trash", language).to_string(),
        RecoverySummary::Mixed { permanent } => format!(
            "{} · {permanent} {}",
            translate("Mixed", language),
            translate("permanent", language)
        ),
        RecoverySummary::AllPermanent => translate("Permanent Action", language).to_string(),
    }
}

/// A service or login-entry change whose opposite action, on the same page, undoes it.
fn undone_on_its_page(plan: &ReviewPlan) -> bool {
    (plan.scope == "services" || plan.scope == "startup")
        && plan.recovery_summary() == RecoverySummary::AllPermanent
}

pub fn localized_operation_title(plan: &ReviewPlan, language: Language) -> String {
    let t = |key| translate(key, language);
    match plan.scope.as_str() {
        "clean" => t("Smart Clean").to_string(),
        "purge" => t("Project Purge").to_string(),
        "developer" => t("Developer Storage").to_string(),
        "analyzer" => t("Storage Treemap").to_string(),
        "duplicates" => t("Duplicate Finder").to_string(),
        "large-files" => t("Large & Old Files").to_string(),
        "downloads" => t("Smart Downloads").to_string(),
        "memory" => t("Processes").to_string(),
        // Titles with values in them are rebuilt from catalogue words plus the literal value.
        "snapshots" | "repositories" => format!(
            "{} · {}",
            plan.items
                .first()
                .map(|item| t(&item.action))
                .unwrap_or_default(),
            plan.items
                .first()
                .map(|item| item.label.as_str())
                .unwrap_or("")
        ),
        "smart" => match plan.title.strip_prefix("Short self-test: ") {
            Some(model) => format!("{}: {model}", t("Short self-test")),
            None => t(&plan.title).to_string(),
        },
        "packages" => match plan
            .title
            .strip_prefix("Clean the ")
            .and_then(|rest| rest.strip_suffix(" download cache"))
        {
            Some(tool) => format!("{} · {tool}", t("Clean the download cache")),
            None => t(&plan.title).to_string(),
        },
        "browser" => t("Browser Privacy").to_string(),
        "restore" => t("Restore from Trash").to_string(),
        "startup" => t("Startup Apps").to_string(),
        "services" => format!(
            "{} · {}",
            t("Services"),
            plan.items
                .first()
                .map(|item| item.label.as_str())
                .unwrap_or("")
        ),
        // Fixed titles (hosts, journal, Docker, …) are catalogue entries themselves.
        _ => crate::localize::localized_record_text(&plan.title, language),
    }
}

fn localized_risk(risk: &str, language: Language) -> &str {
    match risk {
        "SAFE" => translate("Safe", language),
        "MODERATE" => translate("Moderate", language),
        _ => translate("Aggressive", language),
    }
}

fn localized_item_label(label: &str, language: Language) -> String {
    if let Some(name) = label.strip_prefix("Application: ") {
        return format!("{}: {name}", translate("Application", language));
    }
    crate::localize::localized_record_text(label, language)
}

fn localized_action(action: &str, language: Language) -> &str {
    match action {
        "Move to Trash (recoverable)" => translate("Move to Trash", language),
        "Permanent delete" => translate("Permanent delete", language),
        "Permanent delete contents" => translate("Permanent delete contents", language),
        "Manager command" => translate("Manager command", language),
        "Manual cache fallback" => translate("Manual cache fallback", language),
        "Clean directory contents" => translate("Clean directory contents", language),
        "Owning manager command" => translate("Owning manager command", language),
        "Send SIGTERM" => translate("Send SIGTERM", language),
        "Send SIGKILL" => translate("Send SIGKILL", language),
        "Restore from Trash" => translate("Restore from Trash", language),
        // An action without a catalog entry is shown as written, never relabelled as harmless.
        other => translate(other, language),
    }
}

/// Shown while a review is being prepared on a worker. Returns true when the user cancels it
/// (Cancel or Escape). Nothing behind the dialog can be clicked meanwhile.
pub fn render_preparing_modal(ctx: &egui::Context, theme: &ThemeMode, language: Language) -> bool {
    let t = |key| translate(key, language);
    let screen = ctx.content_rect();
    let (screen_margin, padding) = modal_spacing(screen.height());
    let width = (screen.width() - 2.0 * (screen_margin + padding)).clamp(160.0, 420.0);
    let mut cancelled = false;
    let response = egui::Modal::new(egui::Id::unique("tuxmaid_preparing_review"))
        .frame(
            egui::Frame::popup(&ctx.global_style())
                .fill(theme.popup_bg())
                .stroke(theme.hairline())
                .corner_radius(theme.corner_radius_lg())
                .inner_margin(padding),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.visuals_mut().override_text_color = Some(theme.text_primary());
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add_space(space::SM);
                ui.label(
                    RichText::new(t("Preparing the review…"))
                        .size(text::SECTION)
                        .color(theme.text_primary()),
                );
            });
            ui.add_space(space::SM);
            ui.add(
                egui::Label::new(
                    RichText::new(t(
                        "TuxMaid records every file in the selected folders, so that only what you review can be removed. Large folders take a moment.",
                    ))
                    .size(text::DESCRIPTION)
                    .color(theme.text_secondary()),
                )
                .wrap(),
            );
            ui.add_space(space::MD);
            if quiet_button(ui, theme, t("Cancel"), true).clicked() {
                cancelled = true;
            }
        });
    cancelled || response.should_close()
}
