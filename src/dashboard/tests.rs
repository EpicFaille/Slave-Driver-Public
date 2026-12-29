use super::*;

fn fixture() -> (Context, Dashboard) {
    let ctx = Context::default();
    let mut app = Dashboard::new(&ctx).unwrap();
    assert!(app.demo && !app.tray.active() && app.settings_path.is_none());
    app.finish_scan(crate::demo::fixture());
    assert_eq!((app.visible.len(), app.pending), (85, 0));
    app.finish_scan(crate::demo::fixture());
    assert_eq!((app.pending, app.group_count), (85, 9));
    (ctx, app)
}

fn frame(ctx: &Context, app: &mut Dashboard, size: Vec2, events: Vec<Event>) -> Vec<String> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| app.draw(ctx));
    output
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        })
        .collect()
}

fn click(ctx: &Context, app: &mut Dashboard, size: Vec2, pos: Pos2) {
    frame(ctx, app, size, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            size,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }],
        );
    }
}

#[test]
fn both_window_sizes_navigate_the_actual_dashboard() {
    for size in [vec2(920., 650.), vec2(1160., 760.)] {
        let (ctx, mut app) = fixture();
        let mut labels = frame(&ctx, &mut app, size, vec![]);
        assert!(labels.iter().any(|s| s.contains("Lumen_Albedo")));
        assert!(labels.iter().any(|s| s.contains("Approve 6")));
        for (i, page) in [Page::Contents, Page::Storage, Page::Pending, Page::Groups]
            .into_iter()
            .enumerate()
        {
            click(
                &ctx,
                &mut app,
                size,
                pos2(size.x * (i as f32 + 0.5) / 4., 175.),
            );
            assert_eq!(app.page, page);
            labels = frame(&ctx, &mut app, size, vec![]);
            if page == Page::Storage {
                assert!(labels.iter().any(|s| s == "Compare contents"))
            }
            if page == Page::Pending {
                assert_eq!(app.groups.len(), 85)
            }
        }
        for (x, page) in [(228., Page::Ledger), (53., Page::Settings)] {
            click(&ctx, &mut app, size, pos2(size.x - x, 35.));
            assert_eq!(app.page, page);
        }
        click(&ctx, &mut app, size, pos2(size.x - 150., 35.));
        assert!(app.paused);
    }
}

#[test]
fn nested_inventory_and_exclusions_update_all_counts() {
    let (_, mut app) = fixture();
    app.scope.folder = "00  Characters".into();
    app.reset_view();
    assert_eq!(
        (app.visible_folders.len(), app.pending, app.group_count),
        (1, 6, 1)
    );
    app.scope.recursive = false;
    app.reset_view();
    assert_eq!(
        (app.visible_folders.len(), app.visible.len(), app.pending),
        (1, 0, 0)
    );
    app.scope.up();
    app.reset_view();
    assert_eq!((app.visible_folders.len(), app.pending), (8, 0));
    app.scope.recursive = true;
    app.reset_view();
    let mut scan = crate::demo::fixture();
    scan.items.retain(|i| review::extension(i) != "PNG");
    app.finish_scan(scan);
    assert_eq!(app.visible.len(), 41);
    assert_eq!(app.pending, 41);
}

#[test]
fn approvals_require_stability_and_pause_is_effective() {
    let (_, mut app) = fixture();
    app.category = "Characters".into();
    app.toggle();
    app.record();
    assert!(app.db.history().unwrap().is_empty());
    app.toggle();
    app.record();
    assert!(app.db.history().unwrap().is_empty());
    app.finish_scan(crate::demo::fixture());
    app.record();
    assert_eq!(app.history.len(), 6);
    assert_eq!(app.pending, 79);
    assert!(app.history.iter().all(|r| !r.trained));
    assert_eq!(app.db.review_stats().unwrap().manual, 6);
}

#[test]
fn grouping_preference_is_independent_of_training() {
    let (_, app) = fixture();
    app.db.save_grouping(Mode::Type).unwrap();
    assert_eq!(app.db.grouping(), Mode::Type);
    assert!(app.db.history().unwrap().is_empty());
}

#[cfg(feature = "classifier")]
#[test]
fn partial_approval_teaches_only_when_requested() {
    let (_, mut app) = fixture();
    app.checked = [0, 1].into();
    app.training = true;
    app.category = "Characters".into();
    app.record();
    assert_eq!(app.pending, 83);
    assert_eq!(app.groups[0].category, "Characters");
    assert!(!app.training);
    app.record();
    let stats = app.db.review_stats().unwrap();
    assert_eq!((stats.manual, stats.accepted, stats.overridden), (2, 4, 0));
    assert_eq!(app.history.iter().filter(|r| r.trained).count(), 2);
}

#[test]
fn real_clicks_sort_select_and_record_only_one_row() {
    let (ctx, mut app) = fixture();
    let size = vec2(1160., 760.);
    frame(&ctx, &mut app, size, vec![]);
    click(&ctx, &mut app, size, pos2(1050., 369.));
    click(&ctx, &mut app, size, pos2(500., 398.));
    assert_eq!(app.checked.len(), 1);
    click(&ctx, &mut app, size, pos2(560., 632.));
    frame(&ctx, &mut app, size, vec![Event::Text("Reference".into())]);
    assert_eq!(app.category, "Reference");
    click(&ctx, &mut app, size, pos2(1055., 669.));
    assert_eq!(app.history.len(), 1);
    assert_eq!(app.history[0].item.name(), "Lumen_Notes.txt");
    assert_eq!(app.pending, 84);
}

#[test]
fn opening_a_demo_file_has_no_native_side_effects() {
    let (ctx, mut app) = fixture();
    let size = vec2(1160., 760.);
    frame(&ctx, &mut app, size, vec![]);
    for _ in 0..2 {
        click(&ctx, &mut app, size, pos2(480., 399.));
    }
    let labels = frame(&ctx, &mut app, size, vec![]);
    assert!(
        labels
            .iter()
            .any(|l| l.contains("Demo files are fictional"))
    );
    assert!(app.db.history().unwrap().is_empty());
}

#[test]
fn arrival_inside_group_requires_its_own_check() {
    let (_, mut app) = fixture();
    for _ in 0..2 {
        let mut next = crate::demo::fixture();
        next.items.push(Item {
            path: r"00  Characters\Lumen\Lumen_Sword.glb".into(),
            version: "new".into(),
            bytes: 127,
        });
        next.items.sort();
        app.finish_scan(next);
    }
    assert_eq!(app.groups[0].items.len(), 7);
    assert_eq!(app.checked.len(), 6);
    app.filter = 4;
    app.refresh();
    assert_eq!(app.groups.len(), 1);
    assert_eq!(app.checked.len(), 6);
    app.category = "Character".into();
    app.record();
    assert_eq!(app.history.len(), 6);
    assert!(
        app.history
            .iter()
            .all(|row| !row.item.name().contains("Sword"))
    );
}

#[test]
fn cleanup_is_separate_from_intake_and_demo_cannot_touch_real_batches() {
    let (ctx, mut app) = fixture();
    let size = vec2(920., 650.);
    frame(&ctx, &mut app, size, vec![]);
    click(&ctx, &mut app, size, pos2(550., 36.));
    assert_eq!(app.page, Page::Cleanup);
    let labels = frame(&ctx, &mut app, size, vec![]);
    assert!(labels.iter().any(|s| s.contains("Schedule on")));
    assert!(labels.iter().any(|s| s.contains("Sample batches")));
    assert!(!labels.iter().any(|s| s.contains("Needs review")));
    click(&ctx, &mut app, size, pos2(89., 84.));
    assert_eq!(app.page, Page::Groups);
    assert_eq!(app.pending, 85);
}

#[test]
fn cleanup_settings_require_apply_and_recycling_requires_review() {
    let (ctx, mut app) = fixture();
    let size = vec2(920., 650.);
    app.switch(Page::Cleanup);
    let labels = |app: &mut Dashboard| frame(&ctx, app, size, vec![]).join(" ");
    assert!(labels(&mut app).contains("Schedule on"));
    click(&ctx, &mut app, size, pos2(85., 214.));
    assert!(labels(&mut app).contains("Schedule off"));
    click(&ctx, &mut app, size, pos2(770., 214.));
    assert!(labels(&mut app).contains("Schedule on"));
    click(&ctx, &mut app, size, pos2(85., 214.));
    click(&ctx, &mut app, size, pos2(850., 214.));
    assert!(labels(&mut app).contains("Next check   Off"));
    click(&ctx, &mut app, size, pos2(81., 316.));
    assert!(labels(&mut app).contains("Review selected (1)"));
    click(&ctx, &mut app, size, pos2(316., 316.));
    assert!(labels(&mut app).contains("Simulate recycling?"));
    assert!(labels(&mut app).contains("Viewer test"));
    assert_eq!(app.db.history().unwrap().len(), 0);
}

#[test]
fn unreadable_entries_block_group_approval_even_if_the_scan_repeats() {
    let (_, mut app) = fixture();
    for _ in 0..2 {
        let mut scan = crate::demo::fixture();
        scan.errors = 1;
        app.finish_scan(scan);
    }
    app.category = "Characters".into();
    assert!(!app.settled);
    app.record();
    assert!(app.db.history().unwrap().is_empty());
}
