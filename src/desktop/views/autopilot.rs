use serde_json::{json, Value};

use crate::desktop::design::{space, viz, widgets as w};
use crate::desktop::net::Net;

const KEY: &str = "__autopilot";
const SAVE: &str = "autopilot:save";
const PATH: &str = "/api/user/autopilot";
const INDENT: f32 = 30.0;

const CONFIDENCE: [(f64, &str); 4] = [(0.8, "80% sure or more"), (0.85, "85% sure or more"), (0.9, "90% sure or more"), (0.95, "95% sure or more")];
const WAITS: [(i64, &str); 5] = [(30, "After 30 minutes"), (60, "After 1 hour"), (120, "After 2 hours"), (240, "After 4 hours"), (1440, "After 1 day")];
const AGES: [(i64, &str); 4] = [(3, "After 3 days"), (7, "After 7 days"), (14, "After 14 days"), (30, "After 30 days")];
const PLANS: [(&str, &str); 3] = [("all", "Every plan"), ("risky", "Only P0, P1 and risky plans"), ("none", "No plans")];

struct Choice {
    field: &'static str,
    label: &'static str,
    detail: &'static str,
    options: Vec<(Value, &'static str)>,
    default: Value,
}

pub fn section(ui: &mut egui::Ui, net: &mut Net, admin: bool) {
    net.get_once(KEY, PATH);
    if let Some(Err(e)) = net.peek(SAVE) {
        w::toast(ui.ctx(), format!("Couldn\u{2019}t save Autopilot: {e}"), true);
        net.invalidate(SAVE);
        net.invalidate(KEY);
    }
    let Some(current) = net.data(KEY).cloned() else {
        w::caption(ui, "Loading\u{2026}");
        return;
    };
    let mut next = current.clone();
    ui.add_enabled_ui(admin, |ui| {
        rules(ui, "Intake", |ui| {
            optional(ui, &mut next, Choice {
                field: "acceptFilingsAt",
                label: "Accept filings it\u{2019}s sure about",
                detail: "An intake filing this confident skips triage and lands in its suggested project.",
                options: CONFIDENCE.iter().map(|(v, l)| (json!(v), *l)).collect(),
                default: json!(0.9),
            });
            flag(ui, &mut next, "handOffByDefault", "Hand tasks to their owner\u{2019}s agent",
                "A task assigned to someone with a working agent goes to it straight away. Take it back to keep it.");
        });
        rules(ui, "Agents", |ui| {
            plans(ui, &mut next);
            optional(ui, &mut next, Choice {
                field: "questionWaitMinutes",
                label: "Go with the agent\u{2019}s recommendation",
                detail: "When a question goes unanswered this long, the agent carries on with the answer it recommended.",
                options: WAITS.iter().map(|(v, l)| (json!(v), *l)).collect(),
                default: json!(120),
            });
        });
        rules(ui, "Delivery", |ui| {
            flag(ui, &mut next, "shipOnMerge", "Ship when the PR merges",
                "A submission whose PRs have all merged on GitHub is approved for you. Private repositories need a GitHub token on the server.");
            flag(ui, &mut next, "moveStatuses", "Keep statuses up to date",
                "Blocked follows \u{201c}waiting on\u{201d} links, a PR starts a task, a merged PR ships it, and a project is Done once every task is.");
            optional(ui, &mut next, Choice {
                field: "archiveAfterDays",
                label: "Archive finished tasks",
                detail: "Shipped, completed and dropped tasks leave the lists after this long. Restore one from its menu.",
                options: AGES.iter().map(|(v, l)| (json!(v), *l)).collect(),
                default: json!(7),
            });
        });
    });
    if !admin {
        w::caption(ui, "Only an admin can change these.");
    }
    if next != current {
        net.seed(KEY, next.clone());
        net.send(SAVE, reqwest::Method::PUT, PATH, next);
    }
}

fn rules(ui: &mut egui::Ui, caption: &str, body: impl FnOnce(&mut egui::Ui)) {
    super::settings::group(ui, caption, |ui| {
        ui.spacing_mut().item_spacing.y = space::LG;
        ui.add_space(space::LG - space::SM);
        body(ui);
    });
}

fn flag(ui: &mut egui::Ui, next: &mut Value, field: &str, label: &str, detail: &str) {
    let mut on = next[field].as_bool().unwrap_or(false);
    w::switch(ui, label, detail, &mut on);
    next[field] = json!(on);
}

fn optional(ui: &mut egui::Ui, next: &mut Value, c: Choice) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::SM;
        let was = !next[c.field].is_null();
        let mut on = was;
        w::switch(ui, c.label, c.detail, &mut on);
        if on != was {
            next[c.field] = if on { c.default.clone() } else { Value::Null };
        }
        if on {
            let picked = pick(ui, &next[c.field], &c.options, INDENT);
            if let Some(v) = picked {
                next[c.field] = v;
            }
        }
    });
}

fn pick(ui: &mut egui::Ui, current: &Value, options: &[(Value, &str)], indent: f32) -> Option<Value> {
    let label = options.iter().find(|(v, _)| same(v, current)).map_or("Custom", |(_, l)| *l);
    let others: Vec<(String, String)> = options
        .iter()
        .filter(|(v, _)| !same(v, current))
        .map(|(v, l)| (v.to_string(), (*l).to_owned()))
        .collect();
    let mut slot = None;
    ui.horizontal(|ui| {
        ui.add_space(indent);
        viz::select(ui, label, &others, &mut slot);
    });
    slot.and_then(|id| options.iter().find(|(v, _)| v.to_string() == id).map(|(v, _)| v.clone()))
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-6,
        _ => a == b,
    }
}

fn plans(ui: &mut egui::Ui, next: &mut Value) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = space::XS;
        ui.label(egui::RichText::new("Plans that wait for your review").size(crate::desktop::design::text::BODY));
        w::muted(ui, "The rest are approved the moment the agent sends them.");
        let current = next["planReview"].as_str().unwrap_or("all").to_owned();
        let options: Vec<(Value, &str)> = PLANS.iter().map(|(v, l)| (json!(v), *l)).collect();
        if let Some(v) = pick(ui, &json!(current), &options, 0.0) {
            next["planReview"] = v;
        }
    });
}
