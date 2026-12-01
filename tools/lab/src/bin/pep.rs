//! Pep's poses as an HTML sheet of SVGs: `cargo run -p lab --bin pep`.
use padisah_fx_art::{rgb, to_svg};
use padisah_saturator::pep::{draw, Pose};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("calm", Pose { t: 0.3, ..Pose::default() }),
        ("warm", Pose { t: 0.3, hot: 0.5, ..Pose::default() }),
        ("hot", Pose { t: 0.3, hot: 1.0, ..Pose::default() }),
        ("blink, looking left", Pose { t: 0.3, blink: 0.85, look: [-1.0, 0.2], ..Pose::default() }),
        ("hovered: waves", Pose { t: 0.12, happy: 1.0, ..Pose::default() }),
        ("jumping", Pose { t: 0.3, hop: -40.0, squash: 0.6, ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    for (name, p) in poses {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(232, 72, 47)));
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/pep.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
