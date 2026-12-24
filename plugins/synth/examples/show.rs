//! Prints what a preset sets apart from the defaults.

use padisah_synth::{serum, spec};

fn main() {
    for path in std::env::args().skip(1) {
        let i = serum::import(&std::fs::read(&path).unwrap()).unwrap();
        let p = i.patch;
        println!("== {} by {} {:?}", p.name, p.author, p.tags);
        let d = spec::defaults();
        for (k, s) in spec::specs().iter().enumerate() {
            if (p.values[k] - d[k]).abs() > 1e-5 {
                print!("{}={} ", s.id, s.format(p.values[k]));
            }
        }
        println!();
        for (w, s) in p.waves.iter().zip(&p.samples) {
            println!("wave {:?} sample {:?}", w.path, s.path);
        }
        println!("multi {:?} noise {:?}", p.multis.iter().map(|m| &m.path).collect::<Vec<_>>(), p.noise.path);
        for (n, m) in p.macros.iter().enumerate() {
            print!("m{}={m} ", n + 1);
        }
        println!();
        for s in p.slots.iter().filter(|s| s.used()) {
            println!("{} -> {} (aux {}) {}", s.src.name(), p.dest_name(s.dest), s.aux.name(), if s.bipolar { "bipolar" } else { "" });
        }
        for (r, rack) in p.racks.iter().enumerate() {
            for m in rack {
                print!("fx{r} {} on={}: ", m.kind.name(), m.on);
                for (q, v) in m.kind.params().iter().zip(&m.values) {
                    print!("{}={} ", q.spec.id, q.spec.format(*v));
                }
                println!();
            }
        }
    }
}
