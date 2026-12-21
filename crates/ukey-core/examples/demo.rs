//! Генерирует демо-персонажа: `cargo run -p ukey-core --example demo -- <папка>`.
//! Создаёт PNG частей, проект `demo.ukey` с состояниями idle/wave и экспортирует спрайтшиты.

use std::f32::consts::PI;
use std::path::PathBuf;

use glam::Vec2;
use image::{Rgba, RgbaImage};
use ukey_core::export::{export_state, ExportArea, ExportOptions, SpriteLib};
use ukey_core::project::Canvas;
use ukey_core::{Easing, Offset, Project, State};

fn rect_img(w: u32, h: u32, c: [u8; 3]) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        if edge {
            Rgba([20, 20, 20, 255])
        } else {
            Rgba([c[0], c[1], c[2], 255])
        }
    })
}

fn circle_img(d: u32, c: [u8; 3]) -> RgbaImage {
    let r = d as f32 / 2.0;
    RgbaImage::from_fn(d, d, |x, y| {
        let dist = Vec2::new(x as f32 + 0.5 - r, y as f32 + 0.5 - r).length();
        if dist > r {
            Rgba([0, 0, 0, 0])
        } else if dist > r - 1.5 {
            Rgba([20, 20, 20, 255])
        } else {
            Rgba([c[0], c[1], c[2], 255])
        }
    })
}

fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "demo".into()));
    std::fs::create_dir_all(dir.join("parts"))?;

    let sprites = [
        ("body", rect_img(60, 90, [70, 130, 200])),
        ("head", circle_img(56, [240, 200, 160])),
        ("head_angry", circle_img(56, [230, 110, 100])),
        ("arm", rect_img(18, 60, [60, 110, 180])),
        ("leg", rect_img(22, 70, [50, 50, 70])),
    ];
    let mut lib = SpriteLib::new();
    for (name, img) in &sprites {
        let key = format!("parts/{name}.png");
        img.save(dir.join(&key))?;
        lib.insert(key, img.clone());
    }

    let mut p = Project { canvas: Canvas { width: 200, height: 230, origin: Vec2::new(100.0, 175.0) }, ..Default::default() };
    let rig = &mut p.rig;
    let body = rig.add_part("Тело", Some("parts/body.png".into()), Vec2::new(30.0, 45.0), None);
    let head = rig.add_part("Голова", Some("parts/head.png".into()), Vec2::new(28.0, 50.0), Some(body));
    let arm_l = rig.add_part("Рука L", Some("parts/arm.png".into()), Vec2::new(9.0, 6.0), Some(body));
    let arm_r = rig.add_part("Рука R", Some("parts/arm.png".into()), Vec2::new(9.0, 6.0), Some(body));
    let leg_l = rig.add_part("Нога L", Some("parts/leg.png".into()), Vec2::new(11.0, 6.0), Some(body));
    let leg_r = rig.add_part("Нога R", Some("parts/leg.png".into()), Vec2::new(11.0, 6.0), Some(body));
    rig.parts[body].base.pos = Vec2::new(0.0, -60.0);
    rig.parts[head].base.pos = Vec2::new(30.0, 4.0);
    rig.parts[arm_l].base.pos = Vec2::new(2.0, 10.0);
    rig.parts[arm_r].base.pos = Vec2::new(58.0, 10.0);
    rig.parts[leg_l].base.pos = Vec2::new(16.0, 84.0);
    rig.parts[leg_r].base.pos = Vec2::new(44.0, 84.0);
    rig.parts[arm_l].z = -1;
    rig.parts[leg_l].z = -1;
    rig.parts[leg_r].z = -1;
    rig.parts[head].z = 1;

    let mut idle = State::new("idle", 16);
    idle.tracks_mut(body).set_key(0, Offset::default(), Easing::EaseInOut);
    idle.tracks_mut(body).set_key(8, Offset { pos: Vec2::new(0.0, 3.0), ..Default::default() }, Easing::EaseInOut);
    idle.tracks_mut(body).set_key(15, Offset::default(), Easing::EaseInOut);
    idle.tracks_mut(head).set_key(0, Offset::default(), Easing::EaseInOut);
    idle.tracks_mut(head).set_key(8, Offset { rot: 0.08, ..Default::default() }, Easing::EaseInOut);
    idle.tracks_mut(head).set_key(15, Offset::default(), Easing::EaseInOut);

    let mut wave = State::new("wave", 12);
    wave.override_mut(head).sprite = Some("parts/head_angry.png".into());
    for (f, a) in [(0, 0.0), (4, -0.9), (8, -0.5), (11, -0.9)] {
        wave.tracks_mut(arm_r).set_key(f, Offset { rot: a * PI, ..Default::default() }, Easing::EaseInOut);
    }
    rig.states.push(idle);
    rig.states.push(wave);

    let project_path = dir.join("demo.ukey");
    p.save(&project_path, None)?;
    let out = dir.join("export");
    let c = p.canvas;
    let opts = ExportOptions {
        area: ExportArea::Rect { min: c.world_min(), width: c.width, height: c.height },
        layout: Default::default(),
        grid: c.world_min(),
        background: None,
    };
    for si in 0..p.rig.states.len() {
        let meta = export_state(&p.rig, si, p.fps, &lib, &out, &opts)?;
        println!("{}: {} кадров {}x{} → {}", meta.state, meta.frame_count, meta.frame_width, meta.frame_height, meta.image);
    }
    println!("Проект: {}", project_path.display());
    Ok(())
}
