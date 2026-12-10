#![cfg(feature = "app")]

use std::cell::RefCell;

use acp_server::desktop::design::{theme, viz};
use egui_kittest::Harness;

#[test]
fn cards_in_a_row_come_out_the_same_height() {
    let rects = RefCell::new(Vec::new());
    let rects = &rects;
    let installed = std::cell::Cell::new(false);
    let mut harness = Harness::builder().with_size(egui::vec2(1000.0, 800.0)).build_ui(move |ui| {
        if !installed.replace(true) {
            theme::install(ui.ctx());
            return;
        }
        rects.borrow_mut().clear();
        let card = |body: f32| {
            move |ui: &mut egui::Ui, floor: f32| {
                let used = viz::card(ui, "Figure", "", floor, |ui| {
                    ui.add_space(body);
                });
                rects.borrow_mut().push(ui.min_rect());
                used
            }
        };
        let (mut short, mut tall) = (card(40.0), card(160.0));
        viz::row(ui, egui::Id::new("cards"), &mut [&mut short, &mut tall]);
    });
    harness.run_steps(6);
    let rects = rects.borrow();
    assert_eq!(rects.len(), 2);
    assert!((rects[0].height() - rects[1].height()).abs() < 0.5, "{} vs {}", rects[0].height(), rects[1].height());
}

#[test]
fn a_value_menu_opens_under_its_pill_with_the_current_value_in_place() {
    use acp_server::desktop::design::space;
    use egui::accesskit::Role;
    use egui_kittest::kittest::{by, NodeT, Queryable};

    let labels = ["Open", "In progress", "Shipped", "Blocked", "Dropped"];
    let installed = std::cell::Cell::new(false);
    let mut harness = Harness::builder().with_size(egui::vec2(420.0, 320.0)).build_ui(move |ui| {
        if !installed.replace(true) {
            theme::install(ui.ctx());
            return;
        }
        ui.add_space(24.0);
        let options: Vec<(String, String)> = labels.iter().map(|l| (l.to_lowercase(), (*l).to_owned())).collect();
        let mut slot = None;
        viz::dot_value_select(ui, egui::Color32::GREEN, "Shipped", &options, &mut slot);
    });
    harness.run_steps(2);
    let trigger = harness.get(by().role(Role::ComboBox).label("Shipped")).rect();
    harness.get(by().role(Role::ComboBox).label("Shipped")).click();
    harness.run_steps(12);

    let rows: Vec<egui::Rect> = labels
        .iter()
        .map(|l| {
            let mut hits = harness.query_all(by().label(*l)).filter(|n| n.accesskit_node().role() != Role::ComboBox);
            let row = hits.next().unwrap_or_else(|| panic!("no {l} row"));
            assert!(hits.next().is_none(), "{l} listed twice");
            row.rect()
        })
        .collect();
    assert!(rows.windows(2).all(|w| w[0].top() < w[1].top()), "rows out of order: {rows:?}");
    let inset = rows[0].left() - (trigger.left() - space::SM);
    assert!((0.0..=space::XS + 1.5).contains(&inset), "menu is {inset} from the pill's left edge");
}
