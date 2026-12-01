//! Puff's poses as an HTML sheet of SVGs: `cargo run -p lab --bin puff`.
use padisah_fx_art::{rgb, to_svg};
use padisah_reverb::puff::{draw, Pose};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("quiet", Pose { t: 0.3, echo: 0.2, ..Pose::default() }),
        ("calling, long tail", Pose { t: 1.1, call: 1.0, echo: 1.0, ..Pose::default() }),
        ("half", Pose { t: 2.0, call: 0.4, echo: 0.5, look: [0.8, -0.3], ..Pose::default() }),
        ("frozen", Pose { t: 0.3, call: 0.3, echo: 0.8, frozen: true, ..Pose::default() }),
        ("1970s", Pose { t: 0.5, echo: 0.5, vintage: 1.0, happy: 1.0, ..Pose::default() }),
        ("jumping", Pose { t: 0.3, hop: -40.0, squash: 0.6, echo: 0.3, ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    for (name, p) in poses {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(62, 140, 228)));
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/puff.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
