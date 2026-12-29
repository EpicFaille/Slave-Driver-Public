use crate::intake::{Item, Scan};
use eframe::egui::{Context, Event, ViewportCommand};

pub fn fixture() -> Scan {
    let mut items = Vec::new();
    for (folder, stem, ext, count) in [
        ("01  World building", "Basalt arch", "glb", 12),
        ("02  Materials", "Shale surface", "png", 42),
        ("03  Ambience", "Forest canopy", "wav", 8),
        ("04  Reference", "Lighting study", "pdf", 5),
        ("05  Prototypes", "Terrain generator", "rs", 3),
        ("06  Unsorted", "Survey", "bin", 6),
    ] {
        for i in 1..=count {
            items.push(Item {
                path: format!(r"{folder}\{stem} {i:02}.{ext}"),
                version: format!("demo-{}", items.len()),
                bytes: i * 98304,
            });
        }
    }
    for path in [
        r"07  Transfer\Draft notes.txt",
        r"07  Transfer\vendor\Notes copy.txt",
        r"07  Transfer\Reference.txt",
    ] {
        items.push(Item {
            path: path.into(),
            bytes: 11,
            version: format!("demo-{}", items.len()),
        });
    }
    for (i, (name, bytes)) in [
        ("Lumen_BaseModel.glb", 37_293_152),
        ("Lumen_Animations.fbx", 18_251_776),
        ("Lumen_Normal.png", 7_500_000),
        ("Lumen_Albedo.png", 8_129_304),
        ("Lumen_Rig.blend", 27_380_736),
        ("Lumen_Notes.txt", 3_711),
    ]
    .into_iter()
    .enumerate()
    {
        items.push(Item {
            path: format!(r"00  Characters\Lumen\{name}"),
            bytes,
            version: format!("concept-{i}"),
        });
    }
    items.sort();
    let mut folders = std::collections::BTreeSet::new();
    for item in &items {
        let mut path = item.path.as_str();
        while let Some((parent, _)) = path.rsplit_once('\\') {
            folders.insert(parent.to_string());
            path = parent;
        }
    }
    Scan {
        items,
        folders: folders.into_iter().collect(),
        ..Default::default()
    }
}

pub fn filter(scan: &mut Scan, settings: &crate::settings::Settings) {
    let mut excluded = |path: &str| {
        let parent = path.rsplit_once('\\').map_or("", |p| p.0);
        if settings.excludes(path) {
            if !settings.excludes(parent) {
                scan.gaps.push(crate::intake::Gap {
                    parent: parent.into(),
                    reason: "User exclusion",
                    error: false,
                });
            }
            false
        } else {
            true
        }
    };
    scan.items.retain(|i| excluded(&i.path));
    scan.folders.retain(|p| excluded(p));
    scan.excluded = scan.gaps.len();
}

pub fn digest(item: &Item) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    match item.name() {
        "Draft notes.txt" | "Notes copy.txt" => Sha256::digest(b"Study notes").into(),
        _ => Sha256::digest(item.path.as_bytes()).into(),
    }
}

pub fn preview(ctx: &Context) {
    let screenshot = ctx.input(|input| {
        input.events.iter().find_map(|event| match event {
            Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(image) = screenshot {
        let pixels = image
            .pixels
            .iter()
            .flat_map(|p| p.to_array())
            .collect::<Vec<_>>();
        let name = if std::env::args().any(|arg| arg == "--cleanup-view") {
            "Cleanup.png"
        } else if std::env::args().any(|arg| arg == "--compact") {
            "Compact.png"
        } else {
            "Preview.png"
        };
        let path = std::path::Path::new("docs").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).expect("Create preview directory");
        crate::emblem::write_ico(&path.with_file_name("Slave Driver.ico")).expect("Save icon");
        image::save_buffer(
            path,
            &pixels,
            image.width() as u32,
            image.height() as u32,
            image::ColorType::Rgba8,
        )
        .expect("Save sample preview");
        ctx.send_viewport_cmd(ViewportCommand::Close);
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        ctx.request_repaint();
    }
}
