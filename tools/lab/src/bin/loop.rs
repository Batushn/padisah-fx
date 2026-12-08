//! Loop's poses as an HTML sheet of SVGs: `cargo run -p lab --bin loop`.
use padisah_delay::snail::{draw, Pose};
use padisah_fx_art::{rgb, to_svg};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("quiet", Pose { t: 0.3, echo: 0.3, spacing: 0.4, ..Pose::default() }),
        ("loud echoes", Pose { t: 1.1, call: 1.0, echo: 1.0, spacing: 0.6, spin: 1.0, ..Pose::default() }),
        ("looking", Pose { t: 2.0, call: 0.4, echo: 0.5, look: [0.8, -0.4], ..Pose::default() }),
        ("hold", Pose { t: 0.3, echo: 0.8, hold: true, spin: 2.0, ..Pose::default() }),
        ("gritty", Pose { t: 0.5, echo: 0.5, grit: 1.0, happy: 1.0, ..Pose::default() }),
        ("jumping", Pose { t: 0.3, hop: -40.0, squash: 0.6, echo: 0.3, ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    let dir = std::env::args().nth(2);
    for (i, (name, p)) in poses.into_iter().enumerate() {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(40, 160, 118)));
        if let Some(d) = &dir {
            std::fs::write(format!("{d}/loop{i}.svg"), &svg).unwrap();
        }
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/loop.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
