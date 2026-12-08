//! Squeeze's poses as an HTML sheet of SVGs: `cargo run -p lab --bin squeeze`.
use padisah_compressor::squeeze::{draw, Pose};
use padisah_fx_art::{rgb, to_svg};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("resting", Pose { t: 0.3, ..Pose::default() }),
        ("squeezing", Pose { t: 1.1, squeeze: 0.8, ..Pose::default() }),
        ("letting go", Pose { t: 2.0, squeeze: 0.2, puff: 1.0, look: [0.8, -0.3], ..Pose::default() }),
        ("Opto", Pose { t: 0.3, squeeze: 0.5, mode: 1, ..Pose::default() }),
        ("FET, smash", Pose { t: 0.5, squeeze: 0.9, smash: true, mode: 2, colour: 1.0, ..Pose::default() }),
        ("Glue, jumping", Pose { t: 0.3, hop: -40.0, squash: 0.6, mode: 3, happy: 1.0, ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    let dir = std::env::args().nth(2);
    for (i, (name, p)) in poses.into_iter().enumerate() {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(110, 62, 184)));
        if let Some(d) = &dir {
            std::fs::write(format!("{d}/squeeze{i}.svg"), &svg).unwrap();
        }
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/squeeze.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
