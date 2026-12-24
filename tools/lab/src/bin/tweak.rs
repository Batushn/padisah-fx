//! Tweak's poses as an HTML sheet of SVGs: `cargo run -p lab --bin tweak`.
use padisah_fx_art::{rgb, to_svg};
use padisah_synth::tweak::{draw, Pose};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("resting", Pose { t: 0.3, ..Pose::default() }),
        ("a few macros up", Pose { t: 1.1, arms: [0.3, 0.0, 0.7, 0.0, 1.0, 0.15, 0.0, 0.5], look: [0.3, 0.2], ..Pose::default() }),
        ("turning the third", Pose { t: 2.0, arms: [0.2, 0.0, 0.6, 0.0, 0.0, 0.4, 0.0, 0.0], focus: 1.0, look: [-1.0, -0.4], ..Pose::default() }),
        ("singing", Pose { t: 0.6, arms: [0.5, 0.8, 0.4, 0.9, 0.7, 1.0, 0.6, 0.3], sing: 0.7, ..Pose::default() }),
        ("everything at full", Pose { t: 1.5, arms: [1.0; 8], sing: 1.0, look: [0.0, -0.5], ..Pose::default() }),
        ("jumping", Pose { t: 0.3, arms: [0.4; 8], hop: -24.0, squash: 0.35, happy: 1.0, look: [0.8, -0.3], ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    let dir = std::env::args().nth(2);
    for (i, (name, p)) in poses.into_iter().enumerate() {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(244, 182, 50)));
        if let Some(d) = &dir {
            std::fs::write(format!("{d}/tweak{i}.svg"), &svg).unwrap();
        }
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/tweak.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
