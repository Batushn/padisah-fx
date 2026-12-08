use nih_plug::prelude::*;
use padisah_limiter::Limiter;

fn main() {
    nih_export_standalone::<Limiter>();
}
