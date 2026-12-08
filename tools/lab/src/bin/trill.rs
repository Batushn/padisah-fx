//! Trill's poses as an HTML sheet of SVGs: `cargo run -p lab --bin trill`.
use padisah_eq::trill::{draw, Pose};
use padisah_fx_art::{rgb, to_svg};

fn main() {
    let poses: [(&str, Pose); 6] = [
        ("resting", Pose { t: 0.3, ..Pose::default() }),
        ("singing", Pose { t: 1.1, sing: 0.9, ..Pose::default() }),
        ("bass boost, highs up", Pose { t: 2.0, sing: 0.5, low: 1.0, high: 1.0, look: [0.8, -0.3], ..Pose::default() }),
        ("Console, mids up", Pose { t: 0.3, sing: 0.6, mid: 1.0, mode: 1, ..Pose::default() }),
        ("Vintage, thin, dull", Pose { t: 0.5, low: -1.0, high: -1.0, mid: -0.8, mode: 2, ..Pose::default() }),
        ("jumping", Pose { t: 0.3, hop: -40.0, squash: 0.6, happy: 1.0, ..Pose::default() }),
    ];
    let mut html = String::from(
        r#"<!doctype html><meta charset="utf-8"><style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}figure{margin:0}svg{display:block;width:100%;border-radius:8px}figcaption{font:13px var(--font-sans,sans-serif);color:var(--muted-foreground,#999);padding:4px 2px 0}</style><div class="g">"#,
    );
    let dir = std::env::args().nth(2);
    for (i, (name, p)) in poses.into_iter().enumerate() {
        let svg = to_svg(&draw(&p), 240.0, 240.0, Some(rgb(18, 140, 138)));
        if let Some(d) = &dir {
            std::fs::write(format!("{d}/trill{i}.svg"), &svg).unwrap();
        }
        html += &format!("<figure>{svg}<figcaption>{name}</figcaption></figure>");
    }
    html += "</div>";
    let out = std::env::args().nth(1).unwrap_or_else(|| "lab-out/trill.html".into());
    std::fs::create_dir_all("lab-out").ok();
    std::fs::write(&out, html).unwrap();
    println!("wrote {out}");
}
