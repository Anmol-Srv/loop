//! The snapshot counts tasks in their current state. Activity counts creation
//! and finish dates for that same set, in local calendar days.
use super::*;
use crate::desktop::design::motion;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Ui};

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) struct Counts {
    pub created: usize,
    pub finished: usize,
}

#[derive(Default)]
pub(super) struct Activity {
    pub weeks: [Counts; WEEKS],
    pub days: [Counts; WEEK],
}

impl Activity {
    pub fn from_rows(rows: &[&Value], today: NaiveDate) -> Self {
        let mut series = Self::default();
        for t in rows {
            for field in ["createdAt", "doneAt"] {
                let Some(date) = str_at(t, field).and_then(|s| DateTime::parse_from_rfc3339(s).ok()) else {
                    continue;
                };
                let age = (today - date.with_timezone(&Local).date_naive()).num_days();
                if !(0..(WEEKS * WEEK) as i64).contains(&age) {
                    continue;
                }
                let age = age as usize;
                let add = |bin: &mut Counts| {
                    if field == "createdAt" {
                        bin.created += 1;
                    } else {
                        bin.finished += 1;
                    }
                };
                add(&mut series.weeks[WEEKS - 1 - age / WEEK]);
                if age < WEEK {
                    add(&mut series.days[WEEK - 1 - age]);
                }
            }
        }
        series
    }
}

fn bold(value: impl ToString, size: f32) -> RichText {
    RichText::new(value.to_string())
        .family(egui::FontFamily::Name(theme::BOLD.into()))
        .size(size)
        .color(colour::TEXT())
}

fn legend(ui: &mut Ui, label: &str, n: usize, ink: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::XS;
        let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
        ui.painter().rect_filled(dot, 2., ink);
        ui.label(RichText::new(label).size(text::SMALL).color(colour::TEXT_2()));
        ui.label(bold(n, text::BODY));
    });
}

fn snapshot(ui: &mut Ui, mix: &Mix, total: usize) {
    let [open, active, blocked, done] = mix.states;
    let parts = [
        ("Finished", done, colour::OK()),
        ("Active", active, colour::INFO()),
        ("Open", open, colour::TEXT_MUTED()),
        ("Blocked", blocked, colour::DANGER()),
    ];
    c::surface(ui, false, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = space::XS;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::MD;
            ui.label(bold(
                format!("{:.0}%", 100. * done as f64 / total as f64),
                text::HERO,
            ));
            w::muted(ui, &format!("{done} of {total} finished"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(bold(format!("{} remaining", total - done), text::BODY));
            });
        });
        ui.add_space(space::SM);
        let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
        let mut x = track.left();
        for (_, n, ink) in parts {
            let width = track.width() * n as f32 / total as f32;
            if n > 0 {
                let gap = if x == track.left() {
                    0.
                } else {
                    2_f32.min(width * 0.25)
                };
                let rect = Rect::from_min_max(pos2(x + gap, track.top()), pos2(x + width, track.bottom()));
                ui.painter().rect_filled(rect, 3., ink);
                x += width;
            }
        }
        ui.add_space(space::SM);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::XL;
            for (label, n, ink) in parts {
                legend(ui, label, n, ink);
            }
        });
    });
}

const PANEL_H: f32 = 252.;

pub(super) fn progress(ui: &mut Ui, d: &Derived) -> Option<usize> {
    let total = d.mix.states.iter().sum();
    if total == 0 {
        w::muted(ui, "No tasks in this view yet.");
        return None;
    }
    snapshot(ui, &d.mix, total);
    ui.add_space(space::MD);
    let width = ui.available_width();
    let mut pick = None;
    if width >= 760. {
        let right = (width * 0.36).clamp(300., 430.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::MD;
            ui.allocate_ui_with_layout(
                vec2(width - right - space::MD, PANEL_H),
                Layout::top_down(Align::Min),
                |ui| activity(ui, &d.activity),
            );
            ui.allocate_ui_with_layout(vec2(right, PANEL_H), Layout::top_down(Align::Min), |ui| {
                pick = priorities(ui, &d.mix)
            });
        });
    } else {
        activity(ui, &d.activity);
        ui.add_space(space::MD);
        pick = priorities(ui, &d.mix);
    }
    pick
}

fn priorities(ui: &mut Ui, mix: &Mix) -> Option<usize> {
    let remaining: usize = mix.priorities.iter().sum();
    let mut pick = None;
    c::surface(ui, false, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(PANEL_H);
        ui.horizontal(|ui| {
            ui.set_height(viz::HEIGHT);
            ui.label(bold("Remaining by priority", text::CARD));
        });
        let high = mix.priorities[0] + mix.priorities[1];
        w::muted(ui, &format!("{high} urgent or high priority"));
        ui.add_space(space::SM);
        ui.spacing_mut().item_spacing.y = 0.;
        let inks = [
            colour::DANGER(),
            colour::WARN(),
            colour::INFO(),
            colour::TEXT_MUTED(),
            colour::LINE_STRONG(),
        ];
        for (i, (_, label)) in super::super::projects::PRIORITIES.iter().enumerate() {
            let n = mix.priorities[i];
            let ratio = n as f32 / remaining.max(1) as f32;
            let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{label}, {n} remaining"))
            });
            let response = motion::operable_sm(ui, response).on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                pick = Some(i);
            }
            let p = ui.painter();
            if response.hovered() {
                p.rect_filled(r.expand2(vec2(5., 0.)), 5., colour::SURFACE_HOVER());
            }
            p.text(
                r.left_center(),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(text::SMALL),
                colour::TEXT_2(),
            );
            let track = Rect::from_min_max(
                pos2(r.left() + 77., r.center().y - 3.5),
                pos2(r.right() - 70., r.center().y + 3.5),
            );
            p.rect_filled(track, 3., colour::INSET());
            if n > 0 {
                p.rect_filled(
                    Rect::from_min_size(track.min, vec2((track.width() * ratio).max(2.), track.height())),
                    3.,
                    inks[i],
                );
            }
            p.text(
                r.right_center() - vec2(36., 0.),
                Align2::RIGHT_CENTER,
                n,
                FontId::new(text::BODY, egui::FontFamily::Name(theme::BOLD.into())),
                colour::TEXT(),
            );
            p.text(
                r.right_center(),
                Align2::RIGHT_CENTER,
                format!("{:.0}%", ratio * 100.),
                FontId::proportional(text::CAPTION),
                colour::TEXT_MUTED(),
            );
            response.on_hover_text(format!("Show {n} unfinished tasks at P{i}"));
        }
    });
    pick
}

fn activity(ui: &mut Ui, series: &Activity) {
    c::surface(ui, false, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(PANEL_H);
        let key = egui::Id::new("home:activity:daily");
        let mut daily = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.label(bold("Task activity", text::CARD));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                for (label, value) in [("8 weeks", false), ("7 days", true)] {
                    if viz::filter(ui, label, daily == value, false).clicked() {
                        daily = value;
                        ui.ctx().data_mut(|d| d.insert_temp(key, value));
                    }
                }
            });
        });
        let (bins, step): (&[Counts], usize) = if daily {
            (&series.days, 1)
        } else {
            (&series.weeks, WEEK)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::LG;
            legend(
                ui,
                "Created",
                bins.iter().map(|b| b.created).sum(),
                colour::INFO(),
            );
            legend(
                ui,
                "Finished",
                bins.iter().map(|b| b.finished).sum(),
                colour::OK(),
            );
        });
        ui.add_space(space::MD);
        chart(ui, bins, step);
        ui.add_space(space::SM);
        let current = series.weeks[WEEKS - 1].finished;
        let previous = series.weeks[WEEKS - 2].finished;
        let change = match current.cmp(&previous) {
            std::cmp::Ordering::Greater => format!("{} more than the prior week", current - previous),
            std::cmp::Ordering::Less => format!("{} fewer than the prior week", previous - current),
            std::cmp::Ordering::Equal => "unchanged from the prior week".into(),
        };
        w::muted(ui, &format!("{current} finished in the last 7 days  ·  {change}"));
    });
}

fn chart(ui: &mut Ui, bins: &[Counts], step: usize) {
    let today = Local::now().date_naive();
    let peak = bins.iter().map(|b| b.created.max(b.finished)).max().unwrap_or(0);
    let step_min = peak.div_ceil(3).max(1);
    let unit = 10usize.pow(step_min.ilog10());
    let tick = [1, 2, 3, 4, 5, 6, 8, 10]
        .into_iter()
        .map(|v| v * unit)
        .find(|v| *v >= step_min)
        .unwrap_or(step_min);
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 136.), Sense::hover());
    let plot = Rect::from_min_max(area.min + vec2(28., 9.), area.max - vec2(0., 21.));
    let p = ui.painter();
    let font = FontId::proportional(text::CAPTION);
    let y = |v: usize| plot.bottom() - plot.height() * v as f32 / (3 * tick) as f32;
    for i in 0..=3 {
        let pos = pos2(plot.left(), y(i * tick));
        p.line_segment([pos, pos2(plot.right(), pos.y)], (1., colour::LINE()));
        p.text(
            pos - vec2(7., 0.),
            Align2::RIGHT_CENTER,
            i * tick,
            font.clone(),
            colour::TEXT_MUTED(),
        );
    }
    let slot = plot.width() / bins.len() as f32;
    let width = (slot * 0.30).min(24.);
    let mut spoken = Vec::new();
    for (i, b) in bins.iter().enumerate() {
        let end = today - chrono::Duration::days(((bins.len() - 1 - i) * step) as i64);
        let start = end - chrono::Duration::days((step - 1) as i64);
        let date = end.format("%d %b").to_string();
        let range = if step == 1 {
            date.clone()
        } else {
            format!("{} – {date}", start.format("%d %b"))
        };
        let x = plot.left() + slot * (i as f32 + 0.5);
        let hot = response
            .hover_pos()
            .is_some_and(|pos| (pos.x - x).abs() < slot / 2.);
        let detail = format!("{range}  ·  {} created, {} finished", b.created, b.finished);
        if hot {
            p.rect_filled(
                Rect::from_center_size(pos2(x, plot.center().y), vec2(slot - 3., plot.height())),
                4.,
                colour::SURFACE_HOVER(),
            );
            response.clone().on_hover_text(&detail);
        }
        spoken.push(detail);
        for (left, n, ink) in [
            (x - width - 1.5, b.created, colour::INFO()),
            (x + 1.5, b.finished, colour::OK()),
        ] {
            if n > 0 {
                let bar = Rect::from_min_max(
                    pos2(left, y(n).min(plot.bottom() - 1.)),
                    pos2(left + width, plot.bottom()),
                );
                p.rect_filled(
                    bar,
                    egui::CornerRadius {
                        nw: 3,
                        ne: 3,
                        sw: 0,
                        se: 0,
                    },
                    ink,
                );
            }
        }
        let label = if step == 1 {
            end.format("%a").to_string()
        } else {
            date
        };
        p.text(
            pos2(x, area.bottom()),
            Align2::CENTER_BOTTOM,
            label,
            font.clone(),
            colour::TEXT_MUTED(),
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, spoken.join(", ")));
}
